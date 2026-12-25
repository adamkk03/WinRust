//! The `WH_CALLWNDPROC` hook that runs inside the hooked app's UI thread. Windows injects this DLL into the target and
//! calls [`call_wnd_proc`] for every message that thread's windows process -- SYNCHRONOUSLY, in the app's own message
//! loop, so a resize is seen in the same frame it happens (the whole point of injecting). On a move/resize message it
//! reads the window's visible frame and forwards it to border-fx by `WM_COPYDATA`. It draws nothing.
//!
//! Running in the hook proc (not a remote-thread subclass) is what makes this correct: `SetWindowSubclass` must run on
//! the window's own thread, which a `CreateRemoteThread` worker is not -- that failed. The hook proc IS on that thread.
//!
//! Panic safety: the whole body is wrapped in `catch_unwind` (the crate is `panic = "unwind"`), so a bug here can
//! never unwind into -- and abort -- the host app.

use crate::glass;
use crate::ipc::{self, FramePacket};
use std::cell::Cell;
use std::panic::catch_unwind;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, FindWindowW, GA_ROOT, GetAncestor, GetWindowLongW, GetWindowRect, SendMessageW, CWPRETSTRUCT,
    GWL_STYLE, HC_ACTION, WM_COPYDATA, WM_DESTROY, WM_SIZE, WM_WINDOWPOSCHANGED, WS_CHILD,
};

thread_local! {
    /// Last forwarded `(hwnd, [l, t, r, b])` on this UI thread so `WM_WINDOWPOSCHANGED` + `WM_SIZE` for the exact same
    /// frame don't send duplicate synchronous `WM_COPYDATA` packets.
    static LAST: Cell<(isize, [i32; 4])> = const { Cell::new((0, [0; 4])) };
}

/// Whether `hwnd` is a real top-level window (the app's frame), not a child control. The thread processes `WM_SIZE`
/// for its toolbar, status bar, editor control and so on; forwarding those made border-fx draw stray borders around
/// child controls. Only the frame -- its own root, and not a `WS_CHILD` -- should be forwarded.
fn is_top_level(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    root == hwnd && (style & WS_CHILD) == 0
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

/// Sends the current frame of `hwnd` to border-fx's receiver window, if it changed since the last forward.
fn forward(hwnd: HWND) {
    let class = ipc::receiver_class_w();
    let recv = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if recv.is_null() {
        return; // border-fx not running: nothing to do
    }
    let Some(r) = frame(hwnd) else { return };
    let key = (hwnd as isize, [r.left, r.top, r.right, r.bottom]);
    if LAST.with(|c| c.replace(key) == key) {
        return;
    }
    let packet = FramePacket { hwnd: hwnd as u64, left: r.left, top: r.top, right: r.right, bottom: r.bottom };
    let cds = COPYDATASTRUCT {
        dwData: ipc::FRAME_TAG,
        cbData: std::mem::size_of::<FramePacket>() as u32,
        lpData: &packet as *const FramePacket as *mut _,
    };
    // SendMessageW is synchronous: the packet is fully copied before this returns, so the stack `packet` is safe.
    unsafe { SendMessageW(recv, WM_COPYDATA, hwnd as WPARAM, &cds as *const COPYDATASTRUCT as LPARAM) };
}

/// The `WH_CALLWNDPROCRET` hook procedure. `lparam` is a `CWPRETSTRUCT` for a message a window on this thread has JUST
/// finished processing. We use the RET hook (not the pre-processing `WH_CALLWNDPROC`) deliberately: reading the frame
/// AFTER the window proc has handled the move/resize keeps our border in step with the app's own repaint. The
/// pre-processing hook read the rect before the window applied it, so the border visibly LED the window.
///
/// # Safety
/// Called by Windows as a hook proc; `lparam` points to a valid `CWPRETSTRUCT` when `code == HC_ACTION`.
#[unsafe(no_mangle)]
pub extern "system" fn call_wnd_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let _ = catch_unwind(|| {
            let cwp = unsafe { &*(lparam as *const CWPRETSTRUCT) };
            let gmsg = glass::msg_id();
            if gmsg != 0 && cwp.message == gmsg && is_top_level(cwp.hwnd) {
                glass::set(cwp.hwnd, cwp.wParam as i32);
            } else if cwp.message == WM_DESTROY {
                glass::on_destroy(cwp.hwnd);
            } else if (cwp.message == WM_WINDOWPOSCHANGED || cwp.message == WM_SIZE) && is_top_level(cwp.hwnd) {
                glass::on_resize(cwp.hwnd);
                forward(cwp.hwnd);
            }
        });
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}
