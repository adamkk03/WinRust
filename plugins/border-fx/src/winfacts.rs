//! Reading the raw Win32 facts of a live window into the pure [`WindowFacts`] the rule uses, the owning process
//! image name for the exe allow/deny filters, and the window's DPI.

use crate::geometry::is_fullscreen;
use crate::rule::{WindowFacts, is_ignored_class};
use windows_sys::Win32::Foundation::{CloseHandle, HWND};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW, GetWindow, GetWindowLongW,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, WS_CAPTION, WS_CHILD,
};

/// Reads the window-list facts of `hwnd` straight from Win32.
pub fn read(hwnd: HWND) -> WindowFacts {
    unsafe {
        let visible = IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && !cloaked(hwnd);
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let maximized = IsZoomed(hwnd) != 0;
        let has_caption = (style & WS_CAPTION) == WS_CAPTION;
        // A maximized standard window on a hidden-taskbar (topbar) desktop covers rcMonitor — it is NOT a fullscreen
        // game/video and still needs its title bar & caption buttons replaced.
        let fullscreen = visible && !(maximized && has_caption) && is_fullscreen(hwnd);
        WindowFacts {
            has_title: GetWindowTextLengthW(hwnd) > 0,
            ex_style: GetWindowLongW(hwnd, GWL_EXSTYLE) as u32,
            style,
            owned: !GetWindow(hwnd, GW_OWNER).is_null(),
            visible,
            maximized,
            fullscreen,
            shell: is_ignored_class(&class(hwnd)),
            top_level: GetAncestor(hwnd, GA_ROOT) == hwnd && (style & WS_CHILD) == 0,
        }
    }
}

fn cloaked(hwnd: HWND) -> bool {
    let mut v: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, &mut v as *mut u32 as *mut core::ffi::c_void, 4)
    };
    hr == 0 && v != 0
}

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The DPI of the monitor the window is on (0 if Windows will not say; the look takes that as 96).
pub fn dpi(hwnd: HWND) -> u32 {
    unsafe { GetDpiForWindow(hwnd) }
}

/// The lower-cased exe file name (e.g. `chrome.exe`) of the process that owns `hwnd`, or `""`.
pub fn exe_name(hwnd: HWND) -> String {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 {
            return String::new();
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(proc);
        if ok == 0 || len == 0 {
            return String::new();
        }
        let full = String::from_utf16_lossy(&buf[..len as usize]);
        full.rsplit(['\\', '/']).next().unwrap_or(&full).to_ascii_lowercase()
    }
}

/// Whether `hwnd` is one of our own overlay/helper windows (never bordered). BorderFX's own Settings window is allowed
/// so it gets the exact same sleek border and title bar as every other app.
pub fn is_own_overlay(hwnd: HWND) -> bool {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid != GetCurrentProcessId() {
            return false;
        }
    }
    class(hwnd) != "WinRustBorderFXSettings"
}
