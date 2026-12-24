//! Windows' own title bar of an app, changed from outside through DWM (no injection), and changed back on exit.
//!
//! Windows 10: dark mode (DWMWA_USE_IMMERSIVE_DARK_MODE) turns the system-drawn title bar dark grey; it shows only
//! where BorderFX's own title bar is not (while a window is dragged, or for an administrator app). The new colour is
//! painted on the next WM_NCACTIVATE, so one is sent with the window's real active state.
//! Windows 11: the title bar takes the WinRust colours (DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR) and Windows' own 1 px
//! border is turned off (DWMWA_BORDER_COLOR = none), because BorderFX draws the border.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW, WM_NCACTIVATE};

const DARK_MODE: u32 = 20; // DWMWA_USE_IMMERSIVE_DARK_MODE (Windows 10 2004 and later)
const BORDER_COLOR: u32 = 34;
const CAPTION_COLOR: u32 = 35;
const TEXT_COLOR: u32 = 36;
const COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
const COLOR_NONE: u32 = 0xFFFF_FFFE;

fn set(hwnd: HWND, attr: u32, v: u32) -> bool {
    unsafe { DwmSetWindowAttribute(hwnd, attr, &v as *const u32 as *const core::ffi::c_void, 4) == 0 }
}

fn get(hwnd: HWND, attr: u32) -> Option<u32> {
    let mut v = 0u32;
    let hr = unsafe { DwmGetWindowAttribute(hwnd, attr, &mut v as *mut u32 as *mut core::ffi::c_void, 4) };
    (hr == 0).then_some(v)
}

/// Repaints the title bar in its current state.
fn refresh(hwnd: HWND) {
    let active = unsafe { GetForegroundWindow() } == hwnd;
    let mut res = 0usize;
    unsafe { SendMessageTimeoutW(hwnd, WM_NCACTIVATE, active as usize, 0, SMTO_ABORTIFHUNG | SMTO_BLOCK, 100, &mut res) };
}

/// What was changed on one window, to change it back.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Changed {
    /// Windows 10: dark mode was `was` before.
    Dark { was: u32, now: bool },
    /// Windows 11: caption, text and border colours were set.
    Colors { caption: u32, text: u32 },
}

/// Applies the look; `prev` is what was applied before (None the first time). Returns what is applied now.
pub fn apply(hwnd: HWND, win11: bool, dark: bool, caption: u32, text: u32, prev: Option<Changed>) -> Option<Changed> {
    if win11 {
        let now = Changed::Colors { caption, text };
        if prev != Some(now) && set(hwnd, CAPTION_COLOR, caption) {
            set(hwnd, TEXT_COLOR, text);
            set(hwnd, BORDER_COLOR, COLOR_NONE);
        }
        return Some(now);
    }
    let was = match prev {
        Some(Changed::Dark { now, .. }) if now == dark => return prev,
        Some(Changed::Dark { was, .. }) => was,
        _ => get(hwnd, DARK_MODE).unwrap_or(0),
    };
    if prev.is_none() && (was != 0) == dark {
        return Some(Changed::Dark { was, now: dark }); // already so (the app did it itself): nothing to change back
    }
    if set(hwnd, DARK_MODE, dark as u32) {
        refresh(hwnd);
    }
    Some(Changed::Dark { was, now: dark })
}

/// Puts back what [`apply`] changed.
pub fn restore(hwnd: HWND, c: Changed) {
    match c {
        Changed::Dark { was, now } => {
            if (was != 0) != now && set(hwnd, DARK_MODE, was) {
                refresh(hwnd);
            }
        }
        Changed::Colors { .. } => {
            for a in [CAPTION_COLOR, TEXT_COLOR, BORDER_COLOR] {
                set(hwnd, a, COLOR_DEFAULT);
            }
        }
    }
}
