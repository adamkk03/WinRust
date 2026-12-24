//! A light settings window, opened from the tray icon. Deliberately small: a title, a row of toggle switches and a
//! border-width slider, drawn in the WinRust style. The full theme editor (effects, per-exe rules) is left for the
//! base WinRust to grow; this is only what a user flips day to day.
//!
//! Only one window exists at a time. A change writes the file and broadcasts WinRust's style message, which the tray
//! window turns into `tracker.update_all()`, so the borders change at once.

use crate::rowgeo::{self, Row};
use crate::settings::{RADIUS_RANGE, Settings, TOGGLES, WIDTH_RANGE};
use crate::{paint, store, theme};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, UpdateWindow};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IDC_ARROW, LoadCursorW, RegisterClassW,
    SetForegroundWindow, SetWindowPos, ShowWindow, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, WM_DESTROY, WM_LBUTTONUP, WM_PAINT,
    WNDCLASSW, WS_CAPTION, WS_EX_TOOLWINDOW, WS_SYSMENU, WS_VISIBLE,
};

thread_local! {
    static OPEN: RefCell<Option<HWND>> = const { RefCell::new(None) };
    static STATE: RefCell<Settings> = RefCell::new(Settings::default());
}

const W: i32 = 320;
const H: i32 = 400;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn class() -> Vec<u16> {
    let name = wide("WinRustBorderFXSettings");
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc_),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }
    name
}

/// Opens the settings window, or brings the open one to the front.
pub fn open() {
    if let Some(h) = OPEN.with(|o| *o.borrow()) {
        unsafe { SetForegroundWindow(h) };
        return;
    }
    STATE.with(|s| *s.borrow_mut() = store::load());
    let class = class();
    let title = wide("WinRust BorderFX");
    let scale = winrust_common::win11() as i32; // placeholder; the window is small and fixed
    let _ = scale;
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            title.as_ptr(),
            WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            200,
            200,
            W,
            H,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return;
        }
        OPEN.with(|o| *o.borrow_mut() = Some(hwnd));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

fn client(hwnd: HWND) -> (i32, i32) {
    let mut r: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut r) };
    (r.right, r.bottom)
}

fn redraw(hwnd: HWND) {
    unsafe {
        InvalidateRect(hwnd, null(), 0);
        UpdateWindow(hwnd);
    }
}

/// Applies the change: save, repaint the window, and tell the tracker (via WinRust's style broadcast).
fn commit(hwnd: HWND) {
    STATE.with(|s| store::save(&s.borrow()));
    redraw(hwnd);
    winrust_common::style::broadcast();
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let (w, h) = client(hwnd);
            let s = STATE.with(|s| *s.borrow());
            crate::layer::paint_window(hwnd, w, h, |dc, _px, w, h| draw(dc, w, h, &s));
            return 0;
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = (lparam >> 16 & 0xFFFF) as i16 as i32;
            let (w, _) = client(hwnd);
            if let Some(hit) = rowgeo::hit(w, x, y) {
                STATE.with(|s| apply_hit(&mut s.borrow_mut(), hit));
                commit(hwnd);
            }
            return 0;
        }
        WM_DESTROY => {
            OPEN.with(|o| *o.borrow_mut() = None);
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn apply_hit(s: &mut Settings, hit: Row) {
    match hit {
        Row::Toggle(i) => {
            let v = !TOGGLES[i].read(s);
            TOGGLES[i].write(s, v);
        }
        Row::WidthMinus => s.width = s.width.saturating_sub(1).max(WIDTH_RANGE.0),
        Row::WidthPlus => s.width = (s.width + 1).min(WIDTH_RANGE.1),
        Row::RadiusMinus => s.radius = s.radius.saturating_sub(1).max(RADIUS_RANGE.0),
        Row::RadiusPlus => s.radius = (s.radius + 1).min(RADIUS_RANGE.1),
    }
}

fn draw(dc: windows_sys::Win32::Graphics::Gdi::HDC, w: i32, h: i32, s: &Settings) -> bool {
    let c = theme::current();
    // Shapes first, in one Direct2D pass. The DirectWrite text (common::dwrite) runs its OWN BindDC/BeginDraw/EndDraw
    // on the same DC, so it must come AFTER this pass ends -- nesting it inside loses the text.
    let ok = paint::draw(dc as _, w, h, |cv| {
        cv.clear(0xFF00_0000 | c.bg);
        rowgeo::draw_shapes(cv, w, s, &c);
        Some(())
    });
    if ok {
        rowgeo::draw_text(dc, w, s, &c);
    }
    ok
}

/// Closes the settings window if it is open (called on exit).
pub fn close() {
    if let Some(h) = OPEN.with(|o| o.borrow_mut().take()) {
        unsafe {
            SetWindowPos(h, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            DestroyWindow(h);
        }
    }
}
