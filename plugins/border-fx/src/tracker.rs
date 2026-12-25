//! Owns what BorderFX puts on each window and keeps it in sync as windows move, resize, focus, or change title.
//!
//! Hot-path discipline: during a drag or resize (`on_location`, `tick_drag`, `inject_frame`), we NEVER send a blocking
//! cross-process message (`WM_GETTITLEBARINFOEX`), NEVER allocate a title string, and NEVER re-read window class/exe.
//! Title-bar layout and disabled flags are queried ONCE per `(hwnd, dpi, zoomed)` and updated arithmetically
//! (`Geo::for_frame`) on every move/resize, handing straight off to `DecorEngine::fast_move`.

use crate::capgeo::{self, Geo};
use crate::config::Config;
use crate::engine::{self, DecorEngine, DecorInput};
use crate::geometry::Rect;
use crate::mica::MicaWorker;
use crate::sampler::{self, SampleCache};
use crate::vsync::{VsyncPacer, WM_MICA_READY};
use crate::{chrome, geometry, native, rule, theme, winfacts};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, HICON, IsWindow, IsZoomed};

struct Info {
    exe: String,
    drivable: bool,
}

#[derive(Default)]
struct Facts {
    geo: Option<(u32, bool, Option<Geo>, [bool; 3])>,
    icon: Option<HICON>,
    title: Option<String>,
    native: Option<native::Changed>,
    frame: Rect,
    dpi: u32,
    zoomed: bool,
    want_border: bool,
    want_caption: bool,
    active: bool,
}

pub struct Tracker {
    cfg: Config,
    win11: bool,
    engine: Box<dyn DecorEngine>,
    foreground: isize,
    facts: HashMap<isize, Facts>,
    infos: HashMap<isize, Info>,
    samples: SampleCache,
    dragging: Option<HWND>,
    vsync: VsyncPacer,
    mica: MicaWorker,
    anim_phase: f32,
    #[cfg(feature = "inject")]
    inject: crate::inject::Manager,
}

impl Tracker {
    pub fn new(cfg: Config) -> Tracker {
        let foreground = unsafe { GetForegroundWindow() } as isize;
        let win11 = winrust_common::win11();
        let vsync = VsyncPacer::new();
        let mica = MicaWorker::new(vsync.hwnd(), WM_MICA_READY);
        vsync.set_anim(cfg.enabled && cfg.border.effect.animated());
        mica.set_active(cfg.enabled && cfg.caption.enabled && cfg.caption.mica_titlebar && !win11, true);
        Tracker {
            cfg, win11, engine: engine::pick(win11), foreground,
            facts: HashMap::new(), infos: HashMap::new(), samples: SampleCache::default(),
            dragging: None, vsync, mica, anim_phase: 0.0,
            #[cfg(feature = "inject")]
            inject: crate::inject::Manager::new(),
        }
    }

    pub fn reload(&mut self) {
        self.cfg = Config::load();
        self.samples.clear_all();
        if !self.cfg.vsync_pacer { (self.dragging, ()) = (None, self.vsync.stop()); }
        self.vsync.set_anim(self.cfg.enabled && self.cfg.border.effect.animated());
        self.mica.set_active(self.cfg.enabled && self.cfg.caption.enabled && self.cfg.caption.mica_titlebar && !self.win11, true);
        #[cfg(feature = "inject")]
        {
            self.inject.reconcile(|exe| self.cfg.should_inject(exe));
            if !self.cfg.enabled || !self.cfg.inject.enabled || !self.cfg.inject.true_glass { self.inject.clear_all_glass(); }
        }
        self.update_all();
    }

    /// Uploads a freshly blurred live/static wallpaper frame to the shared GPU Mica surface (all windows update at once).
    pub fn tick_mica(&mut self) {
        if let Some(frame) = self.mica.take_latest() {
            if self.engine.update_mica(&frame) { self.update_all(); }
        }
    }

    /// Advances `Pulse` / `Rainbow` animation (~30 fps) on the focused window only; timer stops completely when static.
    pub fn tick_anim(&mut self) {
        if !self.cfg.enabled || !self.cfg.border.effect.animated() { self.vsync.set_anim(false); return; }
        let step = if self.cfg.border.effect == crate::config::Effect::Pulse { 1.0 / 90.0 } else { 1.0 / 150.0 };
        self.anim_phase = (self.anim_phase + step) % 1.0;
        if self.foreground != 0 && self.facts.get(&self.foreground).is_some_and(|f| f.want_border || (f.want_caption && self.cfg.caption.style_titlebar)) {
            self.update(self.foreground as HWND);
        }
    }

    /// Runs when the one-shot settle timer fires: samples any foreground custom-chrome window whose delay elapsed.
    pub fn tick_samples(&mut self) {
        let (due, next_ms) = self.samples.poll_due(self.foreground);
        for hwnd in due {
            if let Some(frame) = geometry::visible_frame(hwnd) {
                let dpi = winfacts::dpi(hwnd);
                let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
                self.samples.store(hwnd as isize, sampler::sample_top_color(frame, scale));
                self.update(hwnd);
            }
        }
        if let Some(ms) = next_ms {
            self.vsync.arm_sample(ms);
        }
    }

    #[cfg(feature = "inject")]
    pub fn inject_snapshot(&self) -> (bool, usize, Vec<(String, bool, bool)>) {
        let mut exes: Vec<String> = self.infos.values().map(|i| i.exe.clone()).filter(|e| !e.is_empty()).collect();
        exes.sort();
        exes.dedup();
        let rows = exes.into_iter().map(|exe| {
            let blocked = crate::inject::protected::is_protected_exe(&exe) || self.cfg.filters.deny_exe.iter().any(|d| d == &exe);
            (exe.clone(), self.inject.is_exe_hooked(&exe), blocked)
        }).collect();
        (crate::inject::injector::dll_available(), self.inject.hooked_count(), rows)
    }

    /// Full re-evaluation of one window (first sight, focus, style, show, restore, DPI/zoom change).
    pub fn update(&mut self, hwnd: HWND) {
        let key = hwnd as isize;
        if hwnd.is_null() || winfacts::is_own_overlay(hwnd) { return; }
        let facts = winfacts::read(hwnd);
        if !rule::shell_window(&facts, &self.cfg) { self.hide(hwnd); return; }
        let info = self.infos.entry(key).or_insert_with(|| Info { exe: winfacts::exe_name(hwnd), drivable: chrome::drivable(hwnd) });
        if !self.cfg.exe_allowed(&info.exe) { self.hide(hwnd); return; }
        #[cfg(feature = "inject")]
        if self.cfg.should_inject(&info.exe) { self.inject.ensure(hwnd, &info.exe); }
        let drivable = info.drivable;
        let Some(frame) = geometry::visible_frame(hwnd) else { self.hide(hwnd); return; };
        self.apply_frame(hwnd, key, frame, &facts, drivable);
    }

    pub fn on_location(&mut self, hwnd: HWND) {
        if hwnd.is_null() || winfacts::is_own_overlay(hwnd) { return; }
        match geometry::visible_frame(hwnd) { Some(frame) => self.fast_track(hwnd, frame), None => self.hide(hwnd) }
    }

    pub fn on_name_change(&mut self, hwnd: HWND) {
        if let Some(f) = self.facts.get_mut(&(hwnd as isize)) { f.title = Some(chrome::title(hwnd)); }
        self.update(hwnd);
    }

    pub fn drag_start(&mut self, hwnd: HWND) {
        if self.cfg.vsync_pacer && !hwnd.is_null() && !winfacts::is_own_overlay(hwnd) {
            self.dragging = Some(hwnd);
            self.vsync.start();
        }
    }

    pub fn drag_end(&mut self, hwnd: HWND) { self.stop_drag_if(hwnd); self.update(hwnd); }

    pub fn tick_drag(&mut self) {
        self.vsync.ack();
        let Some(hwnd) = self.dragging else { self.vsync.stop(); return; };
        if unsafe { IsWindow(hwnd) } == 0 { self.dragging = None; self.vsync.stop(); return; }
        if let Some(frame) = geometry::visible_frame(hwnd) { self.fast_track(hwnd, frame); }
    }

    #[cfg(feature = "inject")]
    pub fn inject_frame(&mut self, hwnd: HWND, frame: Rect) {
        if !self.infos.contains_key(&(hwnd as isize)) || !self.cfg.enabled || !self.inject.is_hooked(hwnd) { return; }
        self.fast_track(hwnd, frame);
    }

    fn stop_drag_if(&mut self, hwnd: HWND) {
        if self.dragging == Some(hwnd) { self.dragging = None; self.vsync.stop(); }
    }

    fn fast_track(&mut self, hwnd: HWND, frame: Rect) {
        let key = hwnd as isize;
        if !self.facts.get(&key).is_some_and(|f| f.active) {
            self.update(hwnd);
            return;
        }
        let f = self.facts.get_mut(&key).unwrap();
        if frame == f.frame { return; }
        let (zoomed, dpi) = (unsafe { IsZoomed(hwnd) } != 0, winfacts::dpi(hwnd));
        if zoomed != f.zoomed || dpi != f.dpi || (self.cfg.filters.skip_fullscreen && !zoomed && geometry::is_fullscreen_rect(hwnd, frame)) {
            self.update(hwnd);
            return;
        }
        let geo = match f.geo {
            Some((d, z, Some(g), dis)) => { let ng = g.for_frame(frame); f.geo = Some((d, z, Some(ng), dis)); Some(ng) }
            _ => None,
        };
        f.frame = frame;
        if !self.engine.fast_move(hwnd, frame, geo.filter(|_| f.want_caption)) { self.update(hwnd); }
    }

    fn apply_frame(&mut self, hwnd: HWND, key: isize, frame: Rect, facts: &rule::WindowFacts, drivable: bool) {
        let dpi = winfacts::dpi(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let focused = key == self.foreground;
        let colors = theme::current();

        let mut border = self.cfg.border;
        if border.follow_style {
            if border.effect == crate::config::Effect::Solid { (border.active, border.inactive) = (colors.bg, colors.bg); }
            else { (border.active, border.inactive) = (colors.accent, colors.line); }
        }
        let want_border = self.cfg.enabled && rule::ring(facts);

        let f = self.facts.entry(key).or_default();
        let was_active = f.active;
        let (geo, disabled) = match f.geo {
            Some((d, z, g, dis)) if d == dpi && z == facts.maximized => (g.map(|g| g.for_frame(frame)), dis),
            _ => chrome::inputs(hwnd, frame, scale, facts.maximized).map_or((None, [false; 3]), |(i, dis)| (capgeo::geo(&i), dis)),
        };
        f.geo = Some((dpi, facts.maximized, geo, disabled));
        let icon = *f.icon.get_or_insert_with(|| chrome::icon(hwnd));
        let title = f.title.get_or_insert_with(|| chrome::title(hwnd)).clone();
        let want_caption = geo.is_some() && self.cfg.caption.enabled && !self.win11 && drivable;
        (f.frame, f.dpi, f.zoomed, f.want_border, f.want_caption, f.active) = (frame, dpi, facts.maximized, want_border, want_caption, want_border || want_caption);

        if !want_caption && border.match_app_color && border.follow_style {
            let vsync = &self.vsync;
            if let Some(rgb) = self.samples.resolve(key, focused, was_active, |ms| vsync.arm_sample(ms)) {
                (border.active, border.inactive) = (rgb, rgb);
            }
        }

        let true_glass = {
            #[cfg(feature = "inject")]
            {
                let want_tg = want_caption && self.cfg.inject.enabled && self.cfg.inject.true_glass
                    && (self.cfg.border.effect == crate::config::Effect::Glass || self.cfg.caption.mica_titlebar);
                self.inject.sync_glass(hwnd, want_tg, geo.map(|g| g.bar.bottom))
            }
            #[cfg(not(feature = "inject"))]
            { false }
        };

        self.engine.apply(&DecorInput {
            hwnd, frame, scale, dpi, focused, zoomed: facts.maximized, win11: self.win11, border, want_border,
            caption: self.cfg.caption, geo, disabled, want_caption, title: &title, icon, colors,
            anim_phase: self.anim_phase, true_glass,
        });

        let f = self.facts.get_mut(&key).unwrap();
        if geo.is_some() && self.cfg.caption.dark_native {
            f.native = native::apply(hwnd, self.win11, colors.dark, theme::colorref_of(colors.bg), theme::colorref_of(colors.text), f.native);
        } else if let Some(c) = f.native.take() {
            native::restore(hwnd, c);
        }
    }

    pub fn focus(&mut self, hwnd: HWND) { self.foreground = hwnd as isize; self.update_all(); self.update(hwnd); }

    pub fn update_all(&mut self) {
        for k in self.facts.keys().copied().collect::<Vec<_>>() {
            if let Some(f) = self.facts.get_mut(&k) { f.title = Some(chrome::title(k as HWND)); }
            self.update(k as HWND);
        }
    }

    pub fn restack_all(&mut self) {
        for k in self.facts.keys().copied().collect::<Vec<_>>() { self.engine.restack(k as HWND); }
    }

    pub fn hide(&mut self, hwnd: HWND) {
        self.stop_drag_if(hwnd);
        let key = hwnd as isize;
        if let Some(f) = self.facts.get_mut(&key) { f.active = false; }
        #[cfg(feature = "inject")]
        self.inject.set_glass(hwnd, None);
        self.samples.on_hide(key);
        self.engine.remove(hwnd);
    }

    pub fn remove(&mut self, hwnd: HWND) {
        self.stop_drag_if(hwnd);
        let key = hwnd as isize;
        self.engine.forget(hwnd);
        self.facts.remove(&key); self.infos.remove(&key); self.samples.remove(key);
        #[cfg(feature = "inject")]
        self.inject.forget_dead();
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.vsync.stop();
        for (&k, f) in &self.facts { if let Some(c) = f.native { native::restore(k as HWND, c); } }
    }
}
