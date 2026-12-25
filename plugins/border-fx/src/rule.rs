//! Which top-level windows get a border: real app windows AND owned standard dialogs (e.g. Delete File, Save As,
//! Properties), while skipping shell chrome, notification toasts, flyouts, tool windows, and borderless topmost
//! overlays. Pure logic, no Win32 calls, unit-tested.

use crate::config::Config;
use winrust_common::window_list;

const WS_CAPTION: u32 = 0x00C0_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

/// Shell and notification/toast/flyout window classes that never get a border.
const IGNORED_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "Shell_InputSwitchTopLevelWindow",
    "TaskListThumbnailWnd",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "Windows.UI.Core.CoreWindow",
    "NativeHWNDHost",
    "wintools-toast",
];

/// The raw per-window facts `winfacts` reads, then hands here.
#[derive(Clone, Copy, Debug)]
pub struct WindowFacts {
    pub has_title: bool,
    pub ex_style: u32,
    pub style: u32,
    pub owned: bool,
    pub visible: bool,
    pub maximized: bool,
    pub fullscreen: bool,
    /// Shell desktop/taskbar or notification/toast/flyout class (`is_ignored_class`).
    pub shell: bool,
    /// Real top-level window (its own root, not a `WS_CHILD`).
    pub top_level: bool,
}

/// Whether `class` is shell chrome or a notification/toast/flyout class that must never be bordered.
pub fn is_ignored_class(class: &str) -> bool {
    IGNORED_CLASSES.contains(&class)
}

/// Whether a decorated window also gets the border ring: not when maximized (its frame reaches the monitor edge; its
/// title bar and buttons are still replaced).
pub fn ring(f: &WindowFacts) -> bool {
    !f.maximized
}

/// The rule without exe filters: cheap, read from the window alone.
pub fn shell_window(f: &WindowFacts, cfg: &Config) -> bool {
    if !f.visible || f.shell || !f.top_level {
        return false;
    }
    if cfg.filters.skip_fullscreen && f.fullscreen {
        return false;
    }
    let has_caption = (f.style & WS_CAPTION) == WS_CAPTION;
    // Non-activating windows (notifications, flyouts, overlays) and borderless topmost windows are never bordered.
    if (f.ex_style & WS_EX_NOACTIVATE) != 0 || ((f.ex_style & WS_EX_TOPMOST) != 0 && !has_caption) {
        return false;
    }
    // Standard app window (taskbar/Alt+Tab rule), OR an owned standard dialog with a real title bar (Delete File,
    // MessageBox #32770, Save As, Properties) — still rejecting WS_EX_TOOLWINDOW and WS_EX_NOACTIVATE via app_style.
    window_list::listed(f.has_title, f.ex_style, f.style)
        && window_list::app_style(f.ex_style)
        && (window_list::owner_allows(f.owned, f.ex_style) || has_caption)
}

#[cfg(test)]
pub fn should_border(f: &WindowFacts, exe_lower: &str, cfg: &Config) -> bool {
    shell_window(f, cfg) && ring(f) && cfg.exe_allowed(exe_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS_EX_APPWINDOW: u32 = 0x0004_0000;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

    fn app_window() -> WindowFacts {
        WindowFacts {
            has_title: true,
            ex_style: 0,
            style: WS_CAPTION,
            owned: false,
            visible: true,
            maximized: false,
            fullscreen: false,
            shell: false,
            top_level: true,
        }
    }

    #[test]
    fn a_normal_titled_app_window_gets_a_border() {
        assert!(should_border(&app_window(), "notepad.exe", &Config::default()));
    }

    #[test]
    fn invisible_and_child_windows_get_nothing() {
        assert!(!should_border(&WindowFacts { visible: false, ..app_window() }, "notepad.exe", &Config::default()));
        let child = WindowFacts { top_level: false, ..app_window() };
        assert!(!shell_window(&child, &Config::default()));
    }

    #[test]
    fn maximized_windows_keep_their_title_bar_but_get_no_ring() {
        let f = WindowFacts { maximized: true, ..app_window() };
        assert!(shell_window(&f, &Config::default()), "still decorated: title bar & buttons replaced");
        assert!(!should_border(&f, "notepad.exe", &Config::default()));
    }

    #[test]
    fn shell_and_notification_classes_get_nothing() {
        for c in ["Progman", "Shell_TrayWnd", "WorkerW", "wintools-toast", "Windows.UI.Core.CoreWindow"] {
            assert!(is_ignored_class(c), "{c} should be ignored");
        }
        assert!(!is_ignored_class("CabinetWClass"));
        assert!(!should_border(&WindowFacts { shell: true, ..app_window() }, "explorer.exe", &Config::default()));
    }

    #[test]
    fn borderless_topmost_popups_and_tool_windows_are_skipped() {
        let toast = WindowFacts { style: 0, ex_style: WS_EX_TOPMOST, ..app_window() };
        assert!(!should_border(&toast, "wintools.exe", &Config::default()));
        let tool = WindowFacts { ex_style: WS_EX_TOOLWINDOW, ..app_window() };
        assert!(!should_border(&tool, "app.exe", &Config::default()));
        let noact = WindowFacts { ex_style: WS_EX_NOACTIVATE, ..app_window() };
        assert!(!should_border(&noact, "app.exe", &Config::default()));
    }

    #[test]
    fn owned_standard_dialogs_get_decorated_while_owned_borderless_popups_do_not() {
        // Delete File / MessageBox #32770: owned + WS_CAPTION => decorated!
        let dlg = WindowFacts { owned: true, style: WS_CAPTION, ex_style: 0, ..app_window() };
        assert!(should_border(&dlg, "explorer.exe", &Config::default()));
        // Owned borderless popup without WS_CAPTION or WS_EX_APPWINDOW => skipped!
        let popup = WindowFacts { owned: true, style: 0, ex_style: 0, ..app_window() };
        assert!(!should_border(&popup, "notepad.exe", &Config::default()));
        let app_popup = WindowFacts { owned: true, style: 0, ex_style: WS_EX_APPWINDOW, ..app_window() };
        assert!(should_border(&app_popup, "notepad.exe", &Config::default()));
    }

    #[test]
    fn fullscreen_and_denied_exes_are_skipped() {
        let f = WindowFacts { fullscreen: true, ..app_window() };
        assert!(!should_border(&f, "game.exe", &Config::default()));
        let mut cfg = Config::default();
        cfg.filters.skip_fullscreen = false;
        assert!(should_border(&f, "game.exe", &cfg));
        assert!(!should_border(&app_window(), "valorant.exe", &Config::default()));
    }
}
