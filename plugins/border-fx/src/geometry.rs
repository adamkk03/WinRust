//! Reading a window's true on-screen rectangle and testing whether it fills its monitor.
//!
//! Windows reports two rects for a top-level window: `GetWindowRect` includes the fat invisible
//! resize border, while DWM's `DWMWA_EXTENDED_FRAME_BOUNDS` is the visible frame the user sees.
//! The border overlay must hug the visible frame, so we prefer the DWM value and fall back to
//! `GetWindowRect` only when DWM has no answer (very old or non-composited windows).

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;

/// A screen rectangle in physical pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }
    fn from_win(r: RECT) -> Rect {
        Rect { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}

/// The visible frame of `hwnd`, preferring DWM's extended bounds over `GetWindowRect`.
///
/// Returns `None` if neither call yields a non-empty rectangle (the window is gone or not drawable).
pub fn visible_frame(hwnd: HWND) -> Option<Rect> {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut r as *mut RECT as *mut core::ffi::c_void,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if ok == 0 {
        let rect = Rect::from_win(r);
        if !rect.is_empty() {
            return Some(rect);
        }
    }
    let mut wr: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut wr) } != 0 {
        let rect = Rect::from_win(wr);
        if !rect.is_empty() {
            return Some(rect);
        }
    }
    None
}

/// Whether `hwnd` covers the whole work-independent area of its monitor (a game or full-screen video).
///
/// Compares the window's visible frame against the monitor's full bounds (`rcMonitor`), allowing a
/// one-pixel slack on each edge for rounding.
pub fn is_fullscreen(hwnd: HWND) -> bool {
    let Some(frame) = visible_frame(hwnd) else {
        return false;
    };
    is_fullscreen_rect(hwnd, frame)
}

/// Same check as [`is_fullscreen`] when the caller already read `frame` (avoids a second DWM query).
pub fn is_fullscreen_rect(hwnd: HWND, frame: Rect) -> bool {
    let mon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if mon.is_null() {
        return false;
    }
    let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(mon, &mut mi) } == 0 {
        return false;
    }
    let m = mi.rcMonitor;
    frame.left <= m.left + 1 && frame.top <= m.top + 1 && frame.right >= m.right - 1 && frame.bottom >= m.bottom - 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_dimensions_and_emptiness() {
        let r = Rect { left: 10, top: 20, right: 110, bottom: 220 };
        assert_eq!(r.width(), 100);
        assert_eq!(r.height(), 200);
        assert!(!r.is_empty());
        assert!(Rect { left: 5, top: 5, right: 5, bottom: 50 }.is_empty());
        assert!(Rect::default().is_empty());
    }
}
