//! Reading another app's title bar from outside: where it is, its buttons, its text and icon, and whether we may
//! drive it. Nothing here sends a message that could wait on a hung app for long (SendMessageTimeout, 100 ms).

use crate::capgeo::Inputs;
use crate::geometry::Rect;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, POINT, RECT};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GCLP_HICON, GCLP_HICONSM, GWL_STYLE, GetClassLongPtrW, GetMenu, GetMenuBarInfo, GetWindowLongW, GetWindowThreadProcessId,
    HICON, ICON_BIG, ICON_SMALL, ICON_SMALL2, InternalGetWindowText, MENUBARINFO, OBJID_MENU, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SendMessageTimeoutW, TITLEBARINFOEX, WM_GETICON, WM_GETTITLEBARINFOEX,
};

const TIMEOUT_MS: u32 = 100;

fn rect(r: RECT) -> Rect {
    Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// Everything `capgeo::geo` needs, read from the live window. `None` if the app does not answer.
pub fn inputs(hwnd: HWND, frame: Rect, scale: f32) -> Option<Inputs> {
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let mut origin = POINT { x: 0, y: 0 };
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut origin);
        let menu_top = if GetMenu(hwnd).is_null() {
            None
        } else {
            let mut mbi: MENUBARINFO = std::mem::zeroed();
            mbi.cbSize = std::mem::size_of::<MENUBARINFO>() as u32;
            (GetMenuBarInfo(hwnd, OBJID_MENU, 0, &mut mbi) != 0 && mbi.rcBar.bottom > mbi.rcBar.top).then_some(mbi.rcBar.top)
        };
        let mut tb: TITLEBARINFOEX = std::mem::zeroed();
        tb.cbSize = std::mem::size_of::<TITLEBARINFOEX>() as u32;
        let mut res = 0usize;
        let ok = SendMessageTimeoutW(hwnd, WM_GETTITLEBARINFOEX, 0, &mut tb as *mut _ as isize, SMTO_ABORTIFHUNG | SMTO_BLOCK, TIMEOUT_MS, &mut res);
        if ok == 0 {
            return None;
        }
        // rgstate/rgrect: 0 title bar, 1 reserved, 2 minimize, 3 maximize, 4 help, 5 close; an invisible button is absent
        let button = |i: usize| if tb.rgstate[i] & STATE_INVISIBLE != 0 { Rect::default() } else { rect(tb.rgrect[i]) };
        Some(Inputs { style, frame, client_top: origin.y, menu_top, buttons: [button(2), button(3), button(5)], scale })
    }
}

const STATE_INVISIBLE: u32 = 0x8000;
const STATE_UNAVAILABLE: u32 = 0x0001;

/// Which of minimize, maximize, close are greyed out (STATE_SYSTEM_UNAVAILABLE).
pub fn disabled(hwnd: HWND) -> [bool; 3] {
    unsafe {
        let mut tb: TITLEBARINFOEX = std::mem::zeroed();
        tb.cbSize = std::mem::size_of::<TITLEBARINFOEX>() as u32;
        let mut res = 0usize;
        if SendMessageTimeoutW(hwnd, WM_GETTITLEBARINFOEX, 0, &mut tb as *mut _ as isize, SMTO_ABORTIFHUNG | SMTO_BLOCK, TIMEOUT_MS, &mut res) == 0 {
            return [false; 3];
        }
        [2, 3, 5].map(|i| tb.rgstate[i] & STATE_UNAVAILABLE != 0)
    }
}

/// The window's title, read without sending it a message (InternalGetWindowText).
pub fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { InternalGetWindowText(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// The window's small icon (shared USER object: drawable from our process), or null.
pub fn icon(hwnd: HWND) -> HICON {
    unsafe {
        for kind in [ICON_SMALL2, ICON_SMALL, ICON_BIG] {
            let mut res = 0usize;
            if SendMessageTimeoutW(hwnd, WM_GETICON, kind as usize, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, TIMEOUT_MS, &mut res) != 0 && res != 0 {
                return res as HICON;
            }
        }
        for idx in [GCLP_HICONSM, GCLP_HICON] {
            let h = GetClassLongPtrW(hwnd, idx);
            if h != 0 {
                return h as HICON;
            }
        }
        std::ptr::null_mut()
    }
}

fn token_elevated(process: HANDLE) -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut e = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(token, TokenElevation, &mut e as *mut _ as *mut core::ffi::c_void, std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len);
        CloseHandle(token);
        ok != 0 && e.TokenIsElevated != 0
    }
}

/// Whether we may click this window's buttons for it: Windows blocks messages from a normal process to an elevated
/// (administrator) one, so a title bar we could not drive is left to Windows. A process we cannot open counts as elevated.
pub fn drivable(hwnd: HWND) -> bool {
    static SELF_ELEVATED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *SELF_ELEVATED.get_or_init(|| token_elevated(unsafe { GetCurrentProcess() })) {
        return true;
    }
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return false;
        }
        let elevated = token_elevated(p);
        CloseHandle(p);
        !elevated
    }
}
