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
use crate::vsync::VsyncPacer;
use crate::{chrome, geometry, native, rule, sampler, theme, winfacts};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, HICON, IsWindow, IsZoomed};

struct Info {
    exe: String,
    drivable: bool,
}

#[derive(Default)]
struct Facts {
    /// Cached title-bar layout + disabled flags and the `(dpi, zoomed)` they were measured at.
    geo: Option<(u32, bool, Option<Geo>, [bool; 3])>,
    icon: Option<HICON>,
    title: Option<String>,
    /// Cached sampled top-bar colour for custom-chrome apps (Steam, Discord, etc.); `None` = not sampled yet.
    sampled_color: Option<Option<u32>>,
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
    /// Window currently inside `MOVESIZESTART..MOVESIZEEND`, polled at exact DWM vblank by `vsync`.
    dragging: Option<HWND>,
    vsync: VsyncPacer,
    #[cfg(feature = "inject")]
    inject: crate::inject::Manager,
}

impl Tracker {
    pub fn new(cfg: Config) -> Tracker {
        let foreground = unsafe { GetForegroundWindow() } as isize;
        let win11 = winrust_common::win11();
        Tracker {
            cfg, win11, engine: engine::pick(win11), foreground,
            facts: HashMap::new(), infos: HashMap::new(), dragging: None, vsync: VsyncPacer::new(),
            #[cfg(feature = "inject")]
            inject: crate::inject::Manager::new(),
        }
    }

    pub fn reload(&mut self) {
        self.cfg = Config::load();
        for f in self.facts.values_mut() { f.sampled_color = None; }
        if !self.cfg.vsync_pacer {
            self.dragging = None;
            self.vsync.stop();
        }
        #[cfg(feature = "inject")]
        self.inject.reconcile(|exe| self.cfg.should_inject(exe));
        self.update_all();
    }

    #[cfg(feature = "inject")]
    pub fn inject_snapshot(&self) -> (bool, usize, Vec<(String, bool, bool)>) {
        let mut exes: Vec<String> = self.infos.values().map(|i| i.exe.clone()).filter(|e| !e.is_empty()).collect();
        exes.sort();
        exes.dedup();
        let rows = exes.into_iter().map(|exe| {
            let blocked = crate::inject::protected::is_protected_exe(&exe) || self.cfg.filters.deny_exe.iter().any(|d| d == &exe);
            let hooked = self.inject.is_exe_hooked(&exe);
            (exe, hooked, blocked)
        }).collect();
        (crate::inject::injector::dll_available(), self.inject.hooked_count(), rows)
    }

    /// Full re-evaluation of one window (first sight, focus, style, show, restore, DPI/zoom change).
    pub fn update(&mut self, hwnd: HWND) {
        let key = hwnd as isize;
        if hwnd.is_null() || winfacts::is_own_overlay(hwnd) {
            return;
        }
        let facts = winfacts::read(hwnd);
        if !rule::shell_window(&facts, &self.cfg) {
            self.hide(hwnd);
            return;
        }
        let info = self.infos.entry(key).or_insert_with(|| Info { exe: winfacts::exe_name(hwnd), drivable: chrome::drivable(hwnd) });
        if !self.cfg.exe_allowed(&info.exe) {
            self.hide(hwnd);
            return;
        }
        #[cfg(feature = "inject")]
        if self.cfg.should_inject(&info.exe) {
            self.inject.ensure(hwnd, &info.exe);
        }
        let drivable = info.drivable;
        let Some(frame) = geometry::visible_frame(hwnd) else {
            self.hide(hwnd);
            return;
        };
        self.apply_frame(hwnd, key, frame, &facts, drivable);
    }

    pub fn on_location(&mut self, hwnd: HWND) {
        if hwnd.is_null() || winfacts::is_own_overlay(hwnd) { return; }
        match geometry::visible_frame(hwnd) {
            Some(frame) => self.fast_track(hwnd, frame),
            None => self.hide(hwnd),
        }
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

    pub fn drag_end(&mut self, hwnd: HWND) {
        self.stop_drag_if(hwnd);
        self.update(hwnd);
    }

    pub fn tick_drag(&mut self) {
        self.vsync.ack();
        let Some(hwnd) = self.dragging else { self.vsync.stop(); return; };
        if unsafe { IsWindow(hwnd) } == 0 {
            self.dragging = None;
            self.vsync.stop();
            return;
        }
        if let Some(frame) = geometry::visible_frame(hwnd) { self.fast_track(hwnd, frame); }
    }

    /// The injected fast path: the hook DLL delivered `frame` synchronously inside the app's resize loop.
    #[cfg(feature = "inject")]
    pub fn inject_frame(&mut self, hwnd: HWND, frame: Rect) {
        if !self.infos.contains_key(&(hwnd as isize)) || !self.cfg.enabled || !self.inject.is_hooked(hwnd) {
            return;
        }
        self.fast_track(hwnd, frame);
    }

    fn stop_drag_if(&mut self, hwnd: HWND) {
        if self.dragging == Some(hwnd) {
            self.dragging = None;
            self.vsync.stop();
        }
    }

    /// Zero-IPC move/resize fast path shared by `on_location`, `tick_drag`, and `inject_frame`.
    fn fast_track(&mut self, hwnd: HWND, frame: Rect) {
        let key = hwnd as isize;
        if !self.facts.get(&key).is_some_and(|f| f.active) {
            self.update(hwnd);
            return;
        }
        let f = self.facts.get_mut(&key).unwrap();
        if frame == f.frame {
            return;
        }
        let zoomed = unsafe { IsZoomed(hwnd) } != 0;
        let dpi = winfacts::dpi(hwnd);
        if zoomed != f.zoomed || dpi != f.dpi || (self.cfg.filters.skip_fullscreen && !zoomed && geometry::is_fullscreen_rect(hwnd, frame)) {
            self.update(hwnd);
            return;
        }
        let geo = match f.geo {
            Some((d, z, Some(g), dis)) => {
                let ng = g.for_frame(frame);
                f.geo = Some((d, z, Some(ng), dis));
                Some(ng)
            }
            _ => None,
        };
        f.frame = frame;
        if !self.engine.fast_move(hwnd, frame, geo.filter(|_| f.want_caption)) {
            self.update(hwnd);
        }
    }

    fn apply_frame(&mut self, hwnd: HWND, key: isize, frame: Rect, facts: &rule::WindowFacts, drivable: bool) {
        let dpi = winfacts::dpi(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let focused = key == self.foreground;
        let colors = theme::current();

        let mut border = self.cfg.border;
        if border.follow_style {
            (border.active, border.inactive) = (colors.bg, colors.bg);
        }
        let want_border = self.cfg.enabled && rule::ring(facts);

        let f = self.facts.entry(key).or_default();
        let (geo, disabled) = match f.geo {
            Some((d, z, g, dis)) if d == dpi && z == facts.maximized => (g.map(|g| g.for_frame(frame)), dis),
            _ => chrome::inputs(hwnd, frame, scale, facts.maximized).map_or((None, [false; 3]), |(i, dis)| (capgeo::geo(&i), dis)),
        };
        f.geo = Some((dpi, facts.maximized, geo, disabled));
        let icon = *f.icon.get_or_insert_with(|| chrome::icon(hwnd));
        let title = f.title.get_or_insert_with(|| chrome::title(hwnd)).clone();
        let want_caption = geo.is_some() && self.cfg.caption.enabled && !self.win11 && drivable;
        // For custom-chrome apps (!want_caption, e.g. Steam, Discord, Chrome, VS Code), sample the app's own top-bar
        // colour once while unobstructed in the foreground so the border matches the app automatically.
        if !want_caption && border.match_app_color && border.follow_style {
            let sampled = match f.sampled_color {
                Some(c) => c,
                None if focused => *f.sampled_color.insert(sampler::sample_top_color(frame, scale)),
                None => None,
            };
            if let Some(rgb) = sampled { (border.active, border.inactive) = (rgb, rgb); }
        }
        (f.frame, f.dpi, f.zoomed, f.want_border, f.want_caption, f.active) = (frame, dpi, facts.maximized, want_border, want_caption, want_border || want_caption);

        self.engine.apply(&DecorInput {
            hwnd, frame, scale, dpi, focused, zoomed: facts.maximized, win11: self.win11, border, want_border,
            caption: self.cfg.caption, geo, disabled, want_caption, title: &title, icon, colors,
        });

        let f = self.facts.get_mut(&key).unwrap();
        if geo.is_some() && self.cfg.caption.dark_native {
            f.native = native::apply(hwnd, self.win11, colors.dark, theme::colorref_of(colors.bg), theme::colorref_of(colors.text), f.native);
        } else if let Some(c) = f.native.take() {
            native::restore(hwnd, c);
        }
    }

    pub fn focus(&mut self, hwnd: HWND) {
        self.foreground = hwnd as isize;
        self.update_all();
        self.update(hwnd);
    }

    pub fn update_all(&mut self) {
        for k in self.facts.keys().copied().collect::<Vec<_>>() {
            if let Some(f) = self.facts.get_mut(&k) { f.title = Some(chrome::title(k as HWND)); }
            self.update(k as HWND);
        }
    }

    pub fn restack_all(&mut self) {
        for k in self.facts.keys().copied().collect::<Vec<_>>() {
            self.engine.restack(k as HWND);
        }
    }

    pub fn hide(&mut self, hwnd: HWND) {
        self.stop_drag_if(hwnd);
        if let Some(f) = self.facts.get_mut(&(hwnd as isize)) { f.active = false; }
        self.engine.remove(hwnd);
    }

    pub fn remove(&mut self, hwnd: HWND) {
        self.stop_drag_if(hwnd);
        self.engine.forget(hwnd);
        self.facts.remove(&(hwnd as isize));
        self.infos.remove(&(hwnd as isize));
        #[cfg(feature = "inject")]
        self.inject.forget_dead();
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.vsync.stop();
        for (&k, f) in &self.facts {
            if let Some(c) = f.native {
                native::restore(k as HWND, c);
            }
        }
    }
}
