//! Owns what BorderFX puts on each window (its decor: border ring, title bar, Windows' own title bar switched to the
//! WinRust look) and keeps it on the window as it moves, resizes, gains or loses focus, and changes its title.
//!
//! All methods run on the single UI thread (the win-event hook and the message loop share it), so no locking is needed.
//! Slow facts (the owning exe, whether it runs as administrator, the title bar's layout and icon) are read once per
//! window, or again only when the window's size changes: a dragged window fires many location events.

use crate::capgeo::{self, Geo};
use crate::caption::Caption;
use crate::config::Config;
use crate::geometry::Rect;
use crate::overlay::Overlay;
use crate::{chrome, geometry, look, native, rule, theme, winfacts};
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, HICON};

/// Per-window facts that do not change while the window lives.
struct Info {
    exe: String,
    drivable: bool,
}

#[derive(Default)]
struct Decor {
    border: Option<Overlay>,
    caption: Option<Caption>,
    /// The title bar layout and the frame it was read at.
    geo: Option<(Rect, Option<Geo>)>,
    icon: Option<HICON>,
    native: Option<native::Changed>,
}

pub struct Tracker {
    cfg: Config,
    win11: bool,
    /// The foreground window: its decor has the focused colours.
    foreground: isize,
    decors: HashMap<isize, Decor>,
    infos: HashMap<isize, Info>,
}

impl Tracker {
    pub fn new(cfg: Config) -> Tracker {
        let foreground = unsafe { GetForegroundWindow() } as isize;
        Tracker { cfg, win11: winrust_common::win11(), foreground, decors: HashMap::new(), infos: HashMap::new() }
    }

    /// Re-reads the settings file into `self.cfg`, then re-evaluates every window, so a change in the settings window
    /// (or a WinRust style change) takes effect at once without a restart.
    pub fn reload(&mut self) {
        self.cfg = Config::load();
        self.update_all();
    }

    /// Re-evaluates one window: paints, moves and stacks its decor, or takes it off if the window no longer qualifies.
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
        let drivable = info.drivable;
        let Some(frame) = geometry::visible_frame(hwnd) else {
            self.hide(hwnd);
            return;
        };
        let dpi = winfacts::dpi(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        let focused = key == self.foreground;
        let colors = theme::current();
        let (cfg, win11) = (&self.cfg, self.win11);
        let d = self.decors.entry(key).or_default();

        // the ring, in the style's background colour (exactly the title-bar background), focused or not.
        // "Show borders" (cfg.enabled) gates it; a maximized window never rings (rule::ring).
        let mut border = cfg.border;
        if border.follow_style {
            (border.active, border.inactive) = (colors.bg, colors.bg);
        }
        if cfg.enabled && rule::ring(&facts) {
            if d.border.is_none() {
                d.border = Overlay::new();
            }
            let placed = d.border.as_mut().map(|ov| ov.place(frame, look::look(&border, dpi, win11, focused)));
            if placed == Some(false) {
                d.border = None;
            }
        } else {
            d.border = None;
        }

        // The title bar, only over a standard one. To stay responsive during a resize we avoid the blocking
        // WM_GETTITLEBARINFOEX query: if the layout is already known and the HEIGHT is unchanged (the usual case while
        // dragging an edge or corner), recompute it arithmetically from the new frame. We re-query only on first
        // sight or when the title-bar height could have changed (a height change).
        let geo = match d.geo {
            Some((at, g)) if at.width() == frame.width() && at.height() == frame.height() => {
                g.map(|g| g.shifted(frame.left - at.left, frame.top - at.top))
            }
            Some((at, Some(g))) if at.height() == frame.height() => Some(g.for_frame(frame)),
            _ => chrome::inputs(hwnd, frame, scale).and_then(|i| capgeo::geo(&i)),
        };
        d.geo = Some((frame, geo));
        match geo {
            Some(g) if cfg.caption.enabled && !win11 && drivable => {
                let icon = *d.icon.get_or_insert_with(|| chrome::icon(hwnd));
                if d.caption.is_none() {
                    d.caption = Caption::new(hwnd);
                }
                if let Some(c) = d.caption.as_mut() {
                    c.place(hwnd, g, focused, colors, scale, cfg.caption, &chrome::title(hwnd), icon);
                }
            }
            _ => d.caption = None,
        }
        if geo.is_some() && cfg.caption.dark_native {
            let (bg, text) = (theme::colorref_of(colors.bg), theme::colorref_of(colors.text));
            d.native = native::apply(hwnd, win11, colors.dark, bg, text, d.native);
        } else if let Some(c) = d.native.take() {
            native::restore(hwnd, c); // the toggle was turned off: put Windows' own title bar back
        }
        stack(hwnd, d);
    }

    /// A new foreground window: it and the one before it repaint in their new colours, every other decor keeps its
    /// pixels and is only re-stacked.
    pub fn focus(&mut self, hwnd: HWND) {
        self.foreground = hwnd as isize;
        self.update_all();
        self.update(hwnd);
    }

    /// Every decor again (the WinRust style changed, or the focus moved).
    pub fn update_all(&mut self) {
        let keys: Vec<isize> = self.decors.keys().copied().collect();
        for k in keys {
            self.update(k as HWND);
        }
    }

    /// The z-order changed somewhere: put every decor back right above its window.
    pub fn restack_all(&mut self) {
        for (&k, d) in self.decors.iter_mut() {
            stack(k as HWND, d);
        }
    }

    /// Takes the decor off a window that was hidden, minimized or cloaked; it comes back on the next event. Windows'
    /// own title bar keeps the WinRust look (it is put back on exit).
    pub fn hide(&mut self, hwnd: HWND) {
        if let Some(d) = self.decors.get_mut(&(hwnd as isize)) {
            d.border = None;
            d.caption = None;
        }
    }

    /// Forgets a destroyed window (its handle may be reused by a new one).
    pub fn remove(&mut self, hwnd: HWND) {
        self.decors.remove(&(hwnd as isize));
        self.infos.remove(&(hwnd as isize));
    }

    /// How many borders are currently shown (diagnostics; surfaced in a tray/log in a later milestone).
    #[allow(dead_code)]
    pub fn tracked_count(&self) -> usize {
        self.decors.values().filter(|d| d.border.as_ref().is_some_and(|b| b.is_visible())).count()
    }
}

/// Border right above the window, then the title bar above the border.
fn stack(hwnd: HWND, d: &mut Decor) {
    let mut below = hwnd;
    if let Some(b) = d.border.as_mut() {
        below = b.stack_above(below);
    }
    if let Some(c) = d.caption.as_mut() {
        c.stack_above(below);
    }
}

impl Drop for Tracker {
    /// On exit, Windows' own title bars go back to how the apps had them.
    fn drop(&mut self) {
        for (&k, d) in &self.decors {
            if let Some(c) = d.native {
                native::restore(k as HWND, c);
            }
        }
    }
}
