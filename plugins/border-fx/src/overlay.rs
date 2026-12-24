//! One borderless, click-through, layered overlay window per tracked app window.
//!
//! The overlay is `WS_POPUP` with `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE |
//! WS_EX_TOOLWINDOW`: it never takes focus, never appears in Alt+Tab, and all mouse input falls
//! through to the app underneath. M1 positions it on the owner's visible frame and fills it with a
//! debug colour; M2 replaces the fill with the Direct2D themed border.

use crate::geometry::Rect;
use std::sync::OnceLock;
use windows_sys::core::PCWSTR;
use windows_sys::Win32::Foundation::{COLORREF, HWND};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetLayeredWindowAttributes, SetWindowPos,
    ShowWindow, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNA, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLASS_NAME: &[u16] = &[
    b'W' as u16, b'i' as u16, b'n' as u16, b'R' as u16, b'u' as u16, b's' as u16, b't' as u16, b'B' as u16,
    b'o' as u16, b'r' as u16, b'd' as u16, b'e' as u16, b'r' as u16, b'F' as u16, b'X' as u16, 0,
];

static CLASS_REGISTERED: OnceLock<bool> = OnceLock::new();

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    // M1: no painting of our own; the layered-attributes fill shows the debug colour.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_class() {
    CLASS_REGISTERED.get_or_init(|| unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: std::ptr::null_mut(),
            hCursor: std::ptr::null_mut(),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: CLASS_NAME.as_ptr() as PCWSTR,
        };
        RegisterClassW(&wc);
        true
    });
}

/// A live overlay bound to one app window.
pub struct Overlay {
    hwnd: HWND,
    bounds: Rect,
    visible: bool,
}

impl Overlay {
    /// Creates a hidden overlay. It is shown and positioned by [`Overlay::place`].
    pub fn new() -> Option<Overlay> {
        ensure_class();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS_NAME.as_ptr() as PCWSTR,
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        // M1 debug: a flat magenta fill at 40% so the overlay is visible over any window.
        // M2 swaps SetLayeredWindowAttributes for per-pixel Direct2D via UpdateLayeredWindow.
        unsafe {
            let magenta: COLORREF = 0x00FF_00FF;
            SetLayeredWindowAttributes(hwnd, magenta, (0.40 * 255.0) as u8, LWA_ALPHA);
        }
        Some(Overlay { hwnd, bounds: Rect::default(), visible: false })
    }

    /// Moves and sizes the overlay to `frame` (physical px) and shows it without stealing focus.
    pub fn place(&mut self, frame: Rect) {
        if frame.is_empty() {
            self.hide();
            return;
        }
        if frame != self.bounds || !self.visible {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    frame.left,
                    frame.top,
                    frame.width(),
                    frame.height(),
                    SWP_NOACTIVATE,
                );
                if !self.visible {
                    ShowWindow(self.hwnd, SW_SHOWNA);
                }
            }
            self.bounds = frame;
            self.visible = true;
        }
    }

    /// Hides the overlay without destroying it, so the pool can reuse it.
    pub fn hide(&mut self) {
        if self.visible {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            unsafe { DestroyWindow(self.hwnd) };
        }
    }
}
