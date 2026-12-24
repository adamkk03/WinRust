//! border-fx: a universal, themeable window border for every top-level window on the desktop.
//!
//! It draws a modern border (rounded corners, glow, gradient, glass) on an invisible, click-through
//! layered overlay that rides on top of each app window, so WinRust controls the frame on Windows 10
//! and 11 alike without touching any app's code.
//!
//! M0 (this commit) is the crate skeleton: the config model, the pure "which windows get a border"
//! rule, and a single-instance message loop that no-ops. M1 adds the win-event hook, the overlay
//! pool and the tracker; M2+ add the Direct2D paint and effects (see `winrust-borderfx-plan.md`).

#![allow(clippy::missing_safety_doc)]

mod config;
mod tracker;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentThreadId};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostQuitMessage, TranslateMessage, MSG, WM_QUIT,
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

fn main() {
    if !claim_single_instance() {
        return;
    }

    // Load the look + filters; a missing/broken file falls back to the Win11 preset.
    let _cfg = config::Config::default();

    // M1 installs the SetWinEventHook here and builds the overlay pool.
    // For now, run the standard message loop so the process has a live thread and can be ended cleanly.
    let _tid = unsafe { GetCurrentThreadId() };
    run_message_loop();
}

fn run_message_loop() {
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe {
        // No window yet in M0, so GetMessageW will block; a WM_QUIT (posted on shutdown) ends it.
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_QUIT {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        PostQuitMessage(0);
    }
}
