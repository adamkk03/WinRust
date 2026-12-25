//! border-fx: a universal, themeable window border for every top-level window on the desktop.
//!
//! It draws a modern border on an invisible, click-through layered overlay that rides right above each app window,
//! so WinRust controls the frame on Windows 10 and 11 alike without touching any app's code. A system win-event hook
//! drives it (no polling), Direct2D paints the ring, and a tray icon ends it. See `project/planning/IMPLEMENTATION.md`.
#![windows_subsystem = "windows"]

#[macro_use]
extern crate winrust_common;

mod btngeo;
mod buttons;
mod buttons_paint;
mod capgeo;
mod caption;
mod chrome;
mod config;
mod effects;
mod engine;
mod geometry;
mod hook;
#[cfg(feature = "inject")]
mod inject;
mod layer;
mod look;
mod mica;
mod native;
mod overlay;
mod paint;
mod presets;
mod rule;
mod sampler;
mod settings;
mod settings_ui;
mod store;
mod theme;
mod tracker;
mod tray;
mod vsync;
mod winfacts;

use windows_sys::Win32::Foundation::{GetLastError, HWND, LPARAM};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, EnumWindows, MSG, TranslateMessage};

const ERROR_ALREADY_EXISTS: u32 = 183;

/// Returns `false` if another border-fx is already running (so this process should exit quietly).
fn claim_single_instance() -> bool {
    let name: Vec<u16> = "Local\\WinRust.BorderFX.singleton".encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
        h.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// The exe name after `--inject-test` on the command line, if present (dev/testing of the inject feature).
#[cfg(feature = "inject")]
fn inject_test_exe() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--inject-test").and_then(|i| args.get(i + 1)).cloned()
}

/// `EnumWindows` callback: hand every top-level window to the tracker once at startup, so windows already open when
/// border-fx launches get a border at once (not only on their next event).
extern "system" fn seed(hwnd: HWND, _lparam: LPARAM) -> i32 {
    hook::seed_window(hwnd);
    1 // keep enumerating
}

fn main() {
    if !claim_single_instance() {
        return;
    }
    // Physical-pixel geometry across mixed-DPI monitors: match the owner window's monitor exactly.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let _tray = tray::Tray::create();
    if std::env::args().any(|a| a == "--settings") {
        settings_ui::open(); // open the settings window at startup (handy for a quick look)
    }
    // Load the look + filters; the TOML file arrives in M4, until then the Win11 preset. `--no-caption` keeps the apps'
    // own title bars (only switched to the WinRust look by Windows itself).
    let mut cfg = config::Config::load();
    if std::env::args().any(|a| a == "--no-caption") {
        cfg.caption.enabled = false;
    }
    // Dev/testing: `--inject-test <exe>` turns on injection for exactly one app (the "test on one app" mode). Only
    // honoured when built with the optional `inject` feature; otherwise the flag is ignored.
    #[cfg(feature = "inject")]
    if let Some(exe) = inject_test_exe() {
        cfg.inject.enabled = true;
        cfg.inject.test_exe = Some(exe.to_ascii_lowercase());
    }
    // The hidden receiver window the injected hook posts frames to; kept alive for the session.
    #[cfg(feature = "inject")]
    let _recv = inject::recv::Receiver::create();

    let _hooks = hook::Hooks::install(tracker::Tracker::new(cfg));
    unsafe { EnumWindows(Some(seed), 0) };

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while winrust_common::msg::next(&mut msg) {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    settings_ui::close();
}
