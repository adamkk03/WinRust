//! border-fx-hook: the optional DLL border-fx injects into an app (M3.8) so it learns that app's window moves and
//! resizes IN THE SAME FRAME they happen, instead of a frame late through the system WinEvent hook.
//!
//! Injection uses `SetWindowsHookExW(WH_CALLWNDPROCRET, call_wnd_proc, this_dll, target_thread_id)` on the border-fx
//! side: Windows maps this DLL into the target process and calls [`subclass::call_wnd_proc`] on the window's own
//! thread AFTER each message it processes. That runs in the app's resize loop once the window has applied the move, so
//! the frame is read in step with the app's repaint and forwarded to border-fx by `WM_COPYDATA`. The DLL draws nothing
//! and is removed cleanly with `UnhookWindowsHookEx`.
//!
//! This crate is entirely separate from border-fx and only built when injection is wanted, so a PR can leave it out.

mod glass;
mod ipc;
mod subclass;

// Re-export the hook procedure border-fx resolves with GetProcAddress("call_wnd_proc").
pub use subclass::call_wnd_proc;

use windows_sys::Win32::Foundation::HINSTANCE;
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;

const DLL_PROCESS_ATTACH: u32 = 1;

/// Standard DLL entry point. Disables the per-thread attach/detach callbacks (unused, and they add overhead to every
/// thread the host creates). All real work happens in the hook procedure once border-fx installs the hook.
#[unsafe(no_mangle)]
pub extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut core::ffi::c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        unsafe { DisableThreadLibraryCalls(hinst) };
    }
    1 // TRUE
}
