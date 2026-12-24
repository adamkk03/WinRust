//! BorderFX's hidden receiver window. The injected hook DLL finds it by class name and `WM_COPYDATA`s each hooked
//! window's new frame to it, IN THE FRAME the window actually moved -- the whole reason to inject. The receiver runs on
//! border-fx's UI thread (same as the tracker and the WinEvent hook), so it hands the frame straight to the tracker.

use crate::geometry::Rect;
use crate::inject::{FRAME_TAG, FramePacket, RECEIVER_CLASS};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WM_COPYDATA, WNDCLASSW, WS_POPUP,
};

/// The receiver window; destroyed on drop so the class name is free and the hook stops finding it.
pub struct Receiver {
    hwnd: HWND,
}

impl Receiver {
    /// Creates the message-only receiver window. Returns `None` if it could not be created.
    pub fn create() -> Option<Receiver> {
        let class: Vec<u16> = RECEIVER_CLASS.encode_utf16().chain([0]).collect();
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            // A normal hidden top-level window (NOT message-only): `FindWindowW` -- which the injected hook uses to
            // locate us -- cannot find HWND_MESSAGE windows, so this is a plain WS_POPUP window, created hidden (no
            // WS_VISIBLE) and never shown, so it does not appear on screen or in the taskbar but is findable by class.
            let hwnd = CreateWindowExW(0, class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            (!hwnd.is_null()).then_some(Receiver { hwnd })
        }
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA {
        unsafe { handle(lparam) };
        return 1; // TRUE: handled
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Reads a frame packet from a `WM_COPYDATA` and routes it to the tracker. Rejects anything without our tag or the
/// right size, so a stray `WM_COPYDATA` from another app is ignored.
unsafe fn handle(lparam: LPARAM) {
    let cds = lparam as *const COPYDATASTRUCT;
    if cds.is_null() {
        return;
    }
    let cds = unsafe { &*cds };
    if cds.dwData != FRAME_TAG || cds.cbData as usize != std::mem::size_of::<FramePacket>() || cds.lpData.is_null() {
        return;
    }
    let p = unsafe { std::ptr::read_unaligned(cds.lpData as *const FramePacket) };
    let hwnd = p.hwnd as HWND;
    let rect = Rect { left: p.left, top: p.top, right: p.right, bottom: p.bottom };
    crate::hook::with_tracker(|t| t.inject_frame(hwnd, rect));
}
