//! border-fx: a universal, themeable window border for every top-level window on the desktop.
//!
//! It draws a modern border (rounded corners, glow, gradient, glass) on an invisible, click-through
//! layered overlay that rides on top of each app window, so WinRust controls the frame on Windows 10
//! and 11 alike without touching any app's code.
//!
//! M1 (this commit) wires the live pipeline: a per-monitor-DPI-aware process installs a system
//! win-event hook, seeds the tracker from the windows already open, and keeps one click-through
//! overlay on each qualifying window's visible frame. The overlay is a flat debug fill for now;
//! M2 replaces it with the Direct2D themed border. See `project/planning/IMPLEMENTATION.md`.

#![allow(clippy::missing_safety_doc)]

mod config;
mod geometry;
mod hook;
mod overlay;
mod tracker;
mod winfacts;

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetMessageW, TranslateMessage, MSG,
};

const ERROR_ALREADY_EXISTS: u32 = 183;

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns `false` if another border-fx is already running (so this process should exit quietly).
fn claim_single_instance() -> bool {
    let name = utf16("Local\\WinRust.BorderFX.singleton");
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        h.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// `EnumWindows` callback: hand every top-level window to the tracker once at startup, so windows
/// already open when border-fx launches get a border immediately (not only on their next event).
extern "system" fn seed(hwnd: HWND, _lparam: LPARAM) -> i32 {
    hook::seed_window(hwnd);
    1 // TRUE: keep enumerating
}

fn main() {
    if !claim_single_instance() {
        return;
    }
    // Physical-pixel geometry across mixed-DPI monitors: match the owner window's monitor exactly.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Load the look + filters; a missing/broken file falls back to the Win11 preset.
    let cfg = config::Config::default();
    let tracker = tracker::Tracker::new(cfg);

    // Install the hooks (they own the tracker for the thread), then seed from the open windows.
    let _hooks = hook::Hooks::install(tracker);
    unsafe { EnumWindows(Some(seed), 0) };

    run_message_loop();
}

fn run_message_loop() {
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
