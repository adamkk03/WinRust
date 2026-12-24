//! Owns what BorderFX puts on each window (its decor: border ring, title bar, Windows' own title bar switched to the
//! WinRust look) and keeps it on the window as it moves, resizes, gains or loses focus, and changes its title.
//!
//! The tracker reads the Win32 facts (the window rule, the DPI and frame, the title-bar geometry, the icon) and the
//! config, then hands a plain [`DecorInput`] to a [`DecorEngine`] that does the actual rendering and stacking. It still
//! owns the DWM native-title-bar tweak (`native`), which is not rendering. Swapping the engine (layered today,
//! DirectComposition in M3.2) does not touch this file.
//!
//! All methods run on the single UI thread (the win-event hook and the message loop share it), so no locking is needed.
//! Slow facts (the owning exe, whether it runs as administrator, the title bar's layout and icon) are read once per
//! window, or again only when the window's size changes: a dragged window fires many location events.

use crate::capgeo::{self, Geo};
use crate::config::Config;
use crate::engine::{self, DecorEngine, DecorInput};
use crate::geometry::Rect;
use crate::{chrome, geometry, native, rule, theme, winfacts};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, HICON};

/// Per-window facts that do not change while the window lives.
struct Info {
    exe: String,
    drivable: bool,
}

/// Per-window state the tracker reads from Win32 (not the engine's render state).
#[derive(Default)]
struct Facts {
    /// The title bar layout and the frame it was read at.
    geo: Option<(Rect, Option<Geo>)>,
    icon: Option<HICON>,
    native: Option<native::Changed>,
}

pub struct Tracker {
    cfg: Config,
    win11: bool,
    engine: Box<dyn DecorEngine>,
    /// The foreground window: its decor has the focused colours.
    foreground: isize,
    facts: HashMap<isize, Facts>,
    infos: HashMap<isize, Info>,
    /// The DLL-injection manager (optional `inject` feature): loads the hook into opted-in apps for in-frame resize.
    #[cfg(feature = "inject")]
    inject: crate::inject::Manager,
}

impl Tracker {
    pub fn new(cfg: Config) -> Tracker {
        let foreground = unsafe { GetForegroundWindow() } as isize;
        let win11 = winrust_common::win11();
        Tracker {
            cfg,
            win11,
            engine: engine::pick(win11),
            foreground,
            facts: HashMap::new(),
            infos: HashMap::new(),
            #[cfg(feature = "inject")]
            inject: crate::inject::Manager::new(),
        }
    }

    /// Re-reads the settings file into `self.cfg`, then re-evaluates every window, so a change in the settings window
    /// (or a WinRust style change) takes effect at once without a restart.
    pub fn reload(&mut self) {
        self.cfg = Config::load();
        self.update_all();
    }

    /// Re-evaluates one window: paints, moves and stacks its decor, or takes it off if the window no longer qualifies.
    /// The frame comes from `visible_frame` (the WinEvent path). The injected fast path reuses `apply_frame` with the
    /// rect the hook delivered in-frame.
    pub fn update(&mut self, hwnd: HWND) {
        let key = hwnd as isize;
        if hwnd.is_null() || winfacts::is_own_process(hwnd) {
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
        // If this exe is opted into injection, make sure the hook is loaded and subclassing the window. Once hooked,
        // the window's resizes arrive in-frame through `inject_frame`; this WinEvent path still runs for moves,
        // focus, z-order, etc. Injection failure is silent -- the window just keeps the WinEvent/overlay path.
        #[cfg(feature = "inject")]
        if self.cfg.should_inject(&info.exe) {
            self.inject.ensure(hwnd);
        }
        let drivable = info.drivable;
        let Some(frame) = geometry::visible_frame(hwnd) else {
            self.hide(hwnd);
            return;
        };
        self.apply_frame(hwnd, key, frame, drivable);
    }

    /// Applies the decor for `hwnd` at a known `frame`. Shared by the WinEvent path (`update`) and the injected
    /// fast path (`inject_frame`): everything from the DPI/colours down that depends only on the frame.
    fn apply_frame(&mut self, hwnd: HWND, key: isize, frame: Rect, drivable: bool) {
        let facts = winfacts::read(hwnd);
        let dpi = winfacts::dpi(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let focused = key == self.foreground;
        let colors = theme::current();

        // The ring uses the style's background colour (exactly the title-bar background), focused or not, when
        // `follow_style`. "Show borders" (cfg.enabled) gates it; a maximized window never rings (rule::ring).
        let mut border = self.cfg.border;
        if border.follow_style {
            (border.active, border.inactive) = (colors.bg, colors.bg);
        }
        let want_border = self.cfg.enabled && rule::ring(&facts);

        // The title-bar geometry. To stay responsive during a resize we avoid the blocking WM_GETTITLEBARINFOEX query:
        // if the layout is already known and the HEIGHT is unchanged (the usual case while dragging an edge or corner),
        // recompute it arithmetically from the new frame. We re-query only on first sight or a height change.
        let f = self.facts.entry(key).or_default();
        let geo = match f.geo {
            Some((at, g)) if at.width() == frame.width() && at.height() == frame.height() => {
                g.map(|g| g.shifted(frame.left - at.left, frame.top - at.top))
            }
            Some((at, Some(g))) if at.height() == frame.height() => Some(g.for_frame(frame)),
            _ => chrome::inputs(hwnd, frame, scale).and_then(|i| capgeo::geo(&i)),
        };
        f.geo = Some((frame, geo));
        let icon = *f.icon.get_or_insert_with(|| chrome::icon(hwnd));
        let want_caption = geo.is_some() && self.cfg.caption.enabled && !self.win11 && drivable;

        self.engine.apply(&DecorInput {
            hwnd,
            frame,
            scale,
            dpi,
            focused,
            win11: self.win11,
            border,
            want_border,
            caption: self.cfg.caption,
            geo,
            want_caption,
            title: &chrome::title(hwnd),
            icon,
            colors,
        });

        // Windows' own title bar underneath (dark mode on Win 10, caption colours on Win 11). Not rendering, so the
        // tracker keeps it rather than the engine.
        let f = self.facts.get_mut(&key).unwrap();
        if geo.is_some() && self.cfg.caption.dark_native {
            let (bg, text) = (theme::colorref_of(colors.bg), theme::colorref_of(colors.text));
            f.native = native::apply(hwnd, self.win11, colors.dark, bg, text, f.native);
        } else if let Some(c) = f.native.take() {
            native::restore(hwnd, c); // the toggle was turned off: put Windows' own title bar back
        }
    }

    /// The injected fast path: the hook in the app delivered `frame` in the same frame the window resized. Apply the
    /// decor straight from it, skipping the laggy WinEvent round-trip. Only runs for a window we have already seen
    /// (so its facts are cached) and only while injection is on.
    #[cfg(feature = "inject")]
    pub fn inject_frame(&mut self, hwnd: HWND, frame: Rect) {
        let key = hwnd as isize;
        let Some(info) = self.infos.get(&key) else { return }; // not yet tracked by the WinEvent path
        if !self.cfg.enabled || !self.inject.is_hooked(hwnd) {
            return;
        }
        let drivable = info.drivable;
        self.apply_frame(hwnd, key, frame, drivable);
    }

    /// A new foreground window: it and the one before it repaint in their new colours, every other decor keeps its
    /// pixels and is only re-stacked.
    pub fn focus(&mut self, hwnd: HWND) {
        self.foreground = hwnd as isize;
        self.update_all();
        self.update(hwnd);
    }

    /// Every tracked window again (the WinRust style changed, or the focus moved).
    pub fn update_all(&mut self) {
        let keys: Vec<isize> = self.facts.keys().copied().collect();
        for k in keys {
            self.update(k as HWND);
        }
    }

    /// The z-order changed somewhere: put every decor back right above its window.
    pub fn restack_all(&mut self) {
        let keys: Vec<isize> = self.facts.keys().copied().collect();
        for k in keys {
            self.engine.restack(k as HWND);
        }
    }

    /// Takes the decor off a window that was hidden, minimized or cloaked; it comes back on the next event. Windows'
    /// own title bar keeps the WinRust look (it is put back on exit).
    pub fn hide(&mut self, hwnd: HWND) {
        self.engine.remove(hwnd);
    }

    /// Forgets a destroyed window (its handle may be reused by a new one).
    pub fn remove(&mut self, hwnd: HWND) {
        self.engine.forget(hwnd);
        self.facts.remove(&(hwnd as isize));
        self.infos.remove(&(hwnd as isize));
        // A destroyed window may have been the last one of an injected process; reap any process that has since
        // exited so its handle is closed and it is not re-used stale.
        #[cfg(feature = "inject")]
        self.inject.forget_dead();
    }
}

impl Drop for Tracker {
    /// On exit, Windows' own title bars go back to how the apps had them.
    fn drop(&mut self) {
        for (&k, f) in &self.facts {
            if let Some(c) = f.native {
                native::restore(k as HWND, c);
            }
        }
    }
}
