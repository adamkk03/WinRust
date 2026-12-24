//! The window subclass that runs inside the hooked app. On every move/resize message -- which arrive SYNCHRONOUSLY in
//! the app's own resize loop, the whole point of injecting -- it reads the window's visible frame and posts it to
//! border-fx by `WM_COPYDATA`. It draws nothing and loads no graphics; it only measures and forwards.
//!
//! Panic safety: the workspace builds with `panic = "abort"`, so an unguarded panic here would abort the HOST app.
//! Every entry point wraps its body in `catch_unwind` and swallows the result, so the host can never be taken down by
//! a bug in this code.

use crate::ipc::{self, FramePacket};
use std::panic::catch_unwind;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowRect, SendMessageW, WM_COPYDATA, WM_DESTROY, WM_EXITSIZEMOVE, WM_SIZE, WM_WINDOWPOSCHANGED,
};

/// A fixed id for our subclass, so install/remove refer to the same one.
const SUBCLASS_ID: usize = 0xB0_4DE4;

/// Installs the subclass on `hwnd` (idempotent: a second install on the same window replaces the first). Returns
/// whether it took. Called by `lib.rs` from the injected thread.
pub fn install(hwnd: HWND) -> bool {
    catch_unwind(|| unsafe { SetWindowSubclass(hwnd, Some(proc_), SUBCLASS_ID, 0) != 0 }).unwrap_or(false)
}

/// Removes the subclass from `hwnd`, so the window is exactly as it was before.
pub fn uninstall(hwnd: HWND) {
    let _ = catch_unwind(|| unsafe { RemoveWindowSubclass(hwnd, Some(proc_), SUBCLASS_ID) });
}

/// The window's visible frame (DWM extended bounds, falling back to `GetWindowRect`), screen px.
fn frame(hwnd: HWND) -> Option<RECT> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, &mut r as *mut RECT as *mut _, std::mem::size_of::<RECT>() as u32)
    };
    if ok == 0 && r.right > r.left && r.bottom > r.top {
        return Some(r);
    }
    let mut wr: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut wr) } != 0 && wr.right > wr.left && wr.bottom > wr.top {
        return Some(wr);
    }
    None
}

/// Sends the current frame of `hwnd` to border-fx's receiver window, if it is running.
fn forward(hwnd: HWND) {
    let class = ipc::receiver_class_w();
    let recv = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if recv.is_null() {
        return; // border-fx not running (or no receiver yet): nothing to do
    }
    let Some(r) = frame(hwnd) else { return };
    let packet = FramePacket { hwnd: hwnd as u64, left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    let cds = COPYDATASTRUCT {
        dwData: ipc::FRAME_TAG,
        cbData: std::mem::size_of::<FramePacket>() as u32,
        lpData: &packet as *const FramePacket as *mut _,
    };
    // SendMessageW is synchronous: the packet is fully copied before this returns, so the stack `packet` is safe.
    unsafe { SendMessageW(recv, WM_COPYDATA, hwnd as WPARAM, &cds as *const COPYDATASTRUCT as LPARAM) };
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _ref: usize) -> LRESULT {
    // Guard the whole body: a panic must never unwind into the host app (which would abort it under panic=abort).
    let _ = catch_unwind(|| match msg {
        WM_WINDOWPOSCHANGED | WM_SIZE | WM_EXITSIZEMOVE => forward(hwnd),
        WM_DESTROY => uninstall(hwnd),
        _ => {}
    });
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}
