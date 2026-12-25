//! Injected true-glass support inside a hooked app's UI thread: clips the app's native Win32 title bar strip
//! (`0 .. cut_y`) with `SetWindowRgn` in lockstep with `WM_SIZE` / `WM_WINDOWPOSCHANGED` so border-fx's real-time DWM
//! blur strip + Liquid Glass overlay shines over REAL live windows & wallpaper with zero native title-bar ghosting.
//!
//! 100% reversible: sending `WM_BORDERFX_GLASS` with `wParam = 0` restores `SetWindowRgn(hwnd, null, TRUE)`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::null_mut;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, RegisterWindowMessageW};

thread_local! {
    /// Active `cut_y` (px from `GetWindowRect.top` to `bar.bottom`) per hooked top-level HWND on this UI thread.
    static GLASS_CUTS: RefCell<HashMap<isize, i32>> = RefCell::new(HashMap::new());
}

/// Registered window message border-fx sends to enable (`wParam = cut_y > 0`) or restore (`wParam = 0`) true glass.
pub fn msg_id() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| {
        let name: Vec<u16> = "WinRustBorderFXGlass".encode_utf16().chain([0]).collect();
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    })
}

/// Applies or updates the top-strip clip region (`0 .. cut_y`) on `hwnd`, or restores full region when `cut_y == 0`.
pub fn set(hwnd: HWND, cut_y: i32) {
    let key = hwnd as isize;
    if cut_y <= 0 {
        let had = GLASS_CUTS.with_borrow_mut(|m| m.remove(&key).is_some());
        if had {
            unsafe { SetWindowRgn(hwnd, null_mut(), 1) };
        }
        return;
    }
    GLASS_CUTS.with_borrow_mut(|m| m.insert(key, cut_y));
    apply_rgn(hwnd, cut_y);
}

/// Re-applies the clip region after `hwnd` resizes so the bottom/right bounds stay exact.
pub fn on_resize(hwnd: HWND) {
    let cut = GLASS_CUTS.with_borrow(|m| m.get(&(hwnd as isize)).copied());
    if let Some(cut_y) = cut {
        apply_rgn(hwnd, cut_y);
    }
}

/// Cleans up tracking entry when a window is destroyed.
pub fn on_destroy(hwnd: HWND) {
    GLASS_CUTS.with_borrow_mut(|m| m.remove(&(hwnd as isize)));
}

fn apply_rgn(hwnd: HWND, cut_y: i32) {
    unsafe {
        let mut wr: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut wr) == 0 {
            return;
        }
        let (w, h) = (wr.right - wr.left, wr.bottom - wr.top);
        if w <= 0 || h <= cut_y {
            return;
        }
        // Keep 100% of the menu bar, client area, and side/bottom resize borders; clip ONLY the native caption strip.
        let rgn = CreateRectRgn(0, cut_y, w, h);
        if !rgn.is_null() && SetWindowRgn(hwnd, rgn, 1) == 0 {
            DeleteObject(rgn as _);
        }
    }
}
