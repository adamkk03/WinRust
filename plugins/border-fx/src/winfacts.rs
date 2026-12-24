//! Reading the raw Win32 facts of a live window into the pure [`WindowFacts`] the tracker rule uses,
//! and resolving the owning process image name for the exe allow/deny filters.

use crate::geometry::is_fullscreen;
use crate::tracker::WindowFacts;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GWL_STYLE,
    GW_OWNER,
};

/// Reads the window-list facts of `hwnd` straight from Win32.
pub fn read(hwnd: HWND) -> WindowFacts {
    unsafe {
        let has_title = GetWindowTextLengthW(hwnd) > 0;
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let owned = !GetWindow(hwnd, GW_OWNER).is_null();
        let visible = IsWindowVisible(hwnd) != 0;
        WindowFacts { has_title, ex_style, style, owned, visible, fullscreen: is_fullscreen(hwnd) }
    }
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

/// Whether `hwnd` belongs to our own process (so we never border our own overlays).
pub fn is_own_process(hwnd: HWND) -> bool {
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        pid != 0 && pid == GetCurrentProcessId()
    }
}
