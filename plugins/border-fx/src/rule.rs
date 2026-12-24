//! Which top-level windows get a border: the shell's own window-list rule (`winrust_common::window_list`) plus
//! BorderFX's filters. Pure logic, no Win32 calls, so it is unit-tested; `winfacts` reads the raw attributes.

use crate::config::Config;
use winrust_common::window_list;

/// Window classes of the shell itself (the desktop, the taskbars): never bordered.
const SHELL_CLASSES: [&str; 4] = ["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// The raw per-window facts `winfacts` reads, then hands here.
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
    /// On screen: `IsWindowVisible`, not minimized, not cloaked (another virtual desktop, a suspended Store app).
    pub visible: bool,
    /// Maximized: its frame is off the screen edges, a border would only show on a neighbouring monitor.
    pub maximized: bool,
    /// Covers its whole monitor (a game or full-screen video).
    pub fullscreen: bool,
    /// A window class of the shell itself (see [`is_shell_class`]).
    pub shell: bool,
    /// A real top-level window (its own root, not a `WS_CHILD`): only these get decorated. A child control (a
    /// toolbar, a status bar, an editor pane, a docked panel) is never bordered, even if it is momentarily visible
    /// and titled. This is what stops stray borders around sub-windows.
    pub top_level: bool,
}

/// Whether `class` is one of the shell's own windows (the desktop, the taskbars).
pub fn is_shell_class(class: &str) -> bool {
    SHELL_CLASSES.contains(&class)
}

/// Whether a decorated window also gets the border ring: not when maximized (its frame is off the screen edges, a ring
/// would only show on a neighbouring monitor). Its title bar is still replaced.
pub fn ring(f: &WindowFacts) -> bool {
    !f.maximized
}

/// The rule without the exe filters: cheap, read from the window alone. Checked before the owning exe is looked up.
pub fn shell_window(f: &WindowFacts, cfg: &Config) -> bool {
    if !f.visible || f.shell || !f.top_level {
        return false;
    }
    if cfg.filters.skip_fullscreen && f.fullscreen {
        return false;
    }
    // Same rule the taskbar / Alt+Tab / Win+D use, so we border exactly the real app windows.
    window_list::listed(f.has_title, f.ex_style, f.style)
        && window_list::app_style(f.ex_style)
        && window_list::owner_allows(f.owned, f.ex_style)
}

/// Whether this window should get a BorderFX overlay. `exe_lower` is the owning process image name, lower-cased.
/// The tracker runs the two halves apart (the exe is looked up only for windows that pass `shell_window`).
#[cfg(test)]
pub fn should_border(f: &WindowFacts, exe_lower: &str, cfg: &Config) -> bool {
    shell_window(f, cfg) && ring(f) && cfg.exe_allowed(exe_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WS_EX_APPWINDOW: u32 = 0x0004_0000;

    fn app_window() -> WindowFacts {
        WindowFacts {
            has_title: true,
            ex_style: 0,
            style: 0,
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
    fn invisible_windows_get_nothing() {
        let f = WindowFacts { visible: false, ..app_window() };
        assert!(!should_border(&f, "notepad.exe", &Config::default()));
    }

    #[test]
    fn child_and_sub_windows_never_get_a_border() {
        // a titled, visible child control (a docked panel, a toolbar) must not be bordered
        let f = WindowFacts { top_level: false, ..app_window() };
        assert!(!shell_window(&f, &Config::default()));
        assert!(!should_border(&f, "notepad++.exe", &Config::default()));
    }

    #[test]
    fn maximized_windows_keep_their_title_bar_but_get_no_ring() {
        let f = WindowFacts { maximized: true, ..app_window() };
        assert!(shell_window(&f, &Config::default()), "still decorated: the title bar is replaced");
        assert!(!should_border(&f, "notepad.exe", &Config::default()));
    }

    #[test]
    fn the_desktop_and_taskbars_get_nothing() {
        assert!(is_shell_class("Progman") && is_shell_class("Shell_TrayWnd") && is_shell_class("WorkerW"));
        assert!(!is_shell_class("CabinetWClass"));
        let f = WindowFacts { shell: true, ..app_window() };
        assert!(!should_border(&f, "explorer.exe", &Config::default()));
    }

    #[test]
    fn fullscreen_is_skipped_by_default_but_can_be_allowed() {
        let f = WindowFacts { fullscreen: true, ..app_window() };
        assert!(!should_border(&f, "game.exe", &Config::default()));
        let mut cfg = Config::default();
        cfg.filters.skip_fullscreen = false;
        assert!(should_border(&f, "game.exe", &cfg));
    }

    #[test]
    fn denied_exe_never_gets_a_border() {
        assert!(shell_window(&app_window(), &Config::default()), "the window itself qualifies");
        assert!(!should_border(&app_window(), "valorant.exe", &Config::default()));
    }

    #[test]
    fn owned_dialog_without_appwindow_is_skipped() {
        let mut f = WindowFacts { owned: true, ..app_window() }; // a dialog owned by its parent
        assert!(!should_border(&f, "notepad.exe", &Config::default()));
        f.ex_style = WS_EX_APPWINDOW; // unless it explicitly asks for a taskbar button
        assert!(should_border(&f, "notepad.exe", &Config::default()));
    }
}
