//! Decides which top-level windows get a border, using the shell's own window-list rule
//! (`winrust_common::window_list`) plus BorderFX's filters. Pure logic, no Win32 calls, so it
//! is unit-tested; `main`/`hook` feed it the raw window attributes.

use crate::config::Config;
use winrust_common::window_list;

/// The raw per-window facts the hook reads once, then hands here.
#[derive(Clone, Copy, Debug)]
pub struct WindowFacts {
    /// `GetWindowTextLengthW(h) > 0`.
    pub has_title: bool,
    /// `GWL_EXSTYLE`.
    pub ex_style: u32,
    /// `GWL_STYLE`.
    pub style: u32,
    /// Owned by another window (`GetWindow(h, GW_OWNER) != 0`).
    pub owned: bool,
    /// Visible (`IsWindowVisible`) and not minimized/cloaked.
    pub visible: bool,
    /// Covers its whole monitor (a game or full-screen video).
    pub fullscreen: bool,
}

/// Whether this window should get a BorderFX overlay.
///
/// `exe_lower` is the owning process image name, already lower-cased, for the exe allow/deny filters.
pub fn should_border(f: &WindowFacts, exe_lower: &str, cfg: &Config) -> bool {
    if !f.visible {
        return false;
    }
    if cfg.filters.skip_fullscreen && f.fullscreen {
        return false;
    }
    if !cfg.exe_allowed(exe_lower) {
        return false;
    }
    // Same rule the taskbar / Alt+Tab / Win+D use, so we border exactly the real app windows.
    window_list::listed(f.has_title, f.ex_style, f.style)
        && window_list::app_style(f.ex_style)
        && window_list::owner_allows(f.owned, f.ex_style)
}

/// Owns the live HWND -> overlay map and keeps each overlay on its window's visible frame.
///
/// All methods run on the single UI thread (the win-event hook and the message loop share it),
/// so no locking is needed. The map doubles as a simple pool: overlays are dropped only when
/// their window goes away.
pub struct Tracker {
    cfg: crate::config::Config,
    overlays: std::collections::HashMap<isize, crate::overlay::Overlay>,
}

impl Tracker {
    pub fn new(cfg: crate::config::Config) -> Tracker {
        Tracker { cfg, overlays: std::collections::HashMap::new() }
    }

    /// Re-evaluates one window: create/move/show its overlay, or hide/drop it if it no longer qualifies.
    pub fn update(&mut self, hwnd: windows_sys::Win32::Foundation::HWND) {
        let key = hwnd as isize;
        if hwnd.is_null() || crate::winfacts::is_own_process(hwnd) {
            self.overlays.remove(&key);
            return;
        }
        let facts = crate::winfacts::read(hwnd);
        let exe = crate::winfacts::exe_name(hwnd);
        if !should_border(&facts, &exe, &self.cfg) {
            self.overlays.remove(&key);
            return;
        }
        let Some(frame) = crate::geometry::visible_frame(hwnd) else {
            self.overlays.remove(&key);
            return;
        };
        let entry = self.overlays.entry(key);
        match entry {
            std::collections::hash_map::Entry::Occupied(mut o) => o.get_mut().place(frame),
            std::collections::hash_map::Entry::Vacant(v) => {
                if let Some(mut ov) = crate::overlay::Overlay::new() {
                    ov.place(frame);
                    v.insert(ov);
                }
            }
        }
    }

    /// Drops the overlay for a window that was destroyed.
    pub fn remove(&mut self, hwnd: windows_sys::Win32::Foundation::HWND) {
        self.overlays.remove(&(hwnd as isize));
    }

    /// How many overlays are currently shown (diagnostics; surfaced in a tray/log in a later milestone).
    #[allow(dead_code)]
    pub fn tracked_count(&self) -> usize {
        self.overlays.values().filter(|o| o.is_visible()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS_EX_APPWINDOW: u32 = 0x0004_0000;

    fn app_window() -> WindowFacts {
        WindowFacts { has_title: true, ex_style: 0, style: 0, owned: false, visible: true, fullscreen: false }
    }

    #[test]
    fn a_normal_titled_app_window_gets_a_border() {
        assert!(should_border(&app_window(), "notepad.exe", &Config::default()));
    }

    #[test]
    fn invisible_windows_get_nothing() {
        let mut f = app_window();
        f.visible = false;
        assert!(!should_border(&f, "notepad.exe", &Config::default()));
    }

    #[test]
    fn fullscreen_is_skipped_by_default_but_can_be_allowed() {
        let mut f = app_window();
        f.fullscreen = true;
        assert!(!should_border(&f, "game.exe", &Config::default()));

        let mut cfg = Config::default();
        cfg.filters.skip_fullscreen = false;
        assert!(should_border(&f, "game.exe", &cfg));
    }

    #[test]
    fn denied_exe_never_gets_a_border() {
        assert!(!should_border(&app_window(), "valorant.exe", &Config::default()));
    }

    #[test]
    fn owned_dialog_without_appwindow_is_skipped() {
        let mut f = app_window();
        f.owned = true; // a dialog owned by its parent, no WS_EX_APPWINDOW
        assert!(!should_border(&f, "notepad.exe", &Config::default()));

        f.ex_style = WS_EX_APPWINDOW; // unless it explicitly asks for a taskbar button
        assert!(should_border(&f, "notepad.exe", &Config::default()));
    }
}
