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
