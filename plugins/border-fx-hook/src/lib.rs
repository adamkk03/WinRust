//! border-fx-hook: the optional DLL that border-fx injects into an app (M3.8) so it learns that app's window moves
//! and resizes IN THE SAME FRAME they happen, instead of a frame late through the system WinEvent hook. The DLL
//! subclasses the window and forwards its frame rect to border-fx by `WM_COPYDATA` (see `subclass`). It draws nothing.
//!
//! This crate is entirely separate from border-fx and is only built when the injection feature is wanted, so a PR can
//! leave it out completely. Loading it changes the host app only by adding a window subclass that is removed again on
//! uninstall or when the window is destroyed -- fully reversible, like the rest of WinRust.

mod ipc;
mod subclass;

use std::panic::catch_unwind;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::System::LibraryLoader::DisableThreadLibraryCalls;

const DLL_PROCESS_ATTACH: u32 = 1;

/// Standard DLL entry point. We disable the per-thread attach/detach callbacks (we do not need them and they add
/// overhead to every thread the host creates) and do nothing else here -- the actual work starts when the injector
/// calls [`BorderFxHookInstall`] with the window to hook.
#[unsafe(no_mangle)]
pub extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut core::ffi::c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        unsafe { DisableThreadLibraryCalls(hinst) };
    }
    1 // TRUE
}

/// Installs the border-fx subclass on the window whose handle is passed as the thread parameter. This signature is a
/// `LPTHREAD_START_ROUTINE`, so the injector starts it with `CreateRemoteThread(..., BorderFxHookInstall, hwnd)` after
/// `LoadLibraryW`. Returns 1 on success, 0 otherwise. Panic-guarded so a bug can never abort the host.
#[unsafe(no_mangle)]
pub extern "system" fn BorderFxHookInstall(param: *mut core::ffi::c_void) -> u32 {
    catch_unwind(|| {
        let hwnd = param as HWND;
        if hwnd.is_null() { 0 } else { subclass::install(hwnd) as u32 }
    })
    .unwrap_or(0)
}

/// Removes the subclass from the window passed as the thread parameter (same `LPTHREAD_START_ROUTINE` shape), so the
/// host returns to exactly how it was. The injector then unloads the DLL with `FreeLibrary`.
#[unsafe(no_mangle)]
pub extern "system" fn BorderFxHookUninstall(param: *mut core::ffi::c_void) -> u32 {
    let _ = catch_unwind(|| {
        let hwnd = param as HWND;
        if !hwnd.is_null() {
            subclass::uninstall(hwnd);
        }
    });
    0
}
