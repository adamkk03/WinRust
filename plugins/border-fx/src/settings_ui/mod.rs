//! The WinRust-styled BorderFX settings window (opened from the tray icon or `--settings`).
//!
//! DPI-scaled, scrollable, grouped into clean cards (Appearance, Title Bars, Performance & Filters, and opt-in DLL
//! Injection with live per-app hook status) so the same schema and sections fold cleanly into WinRust's future
//! extension system. Changes save immediately to `%ProgramData%\WinRust\border-fx.txt` and broadcast live reload.

mod actions;
mod layout;
mod paint;

use crate::settings::Settings;
use crate::{paint as d2d, store, theme};
use actions::{apply_hit, open_config_file, snapshot_live, wide};
use layout::{Hit, LiveInfo};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, UpdateWindow};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IDC_ARROW, LoadCursorW, RegisterClassW, SWP_NOMOVE,
    SWP_NOSIZE, SW_SHOW, SetForegroundWindow, SetWindowPos, ShowWindow, WM_ACTIVATE, WM_DESTROY, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE, WM_WINDOWPOSCHANGED, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const LOGICAL_W: f32 = 430.0;
const LOGICAL_H: f32 = 680.0;

#[derive(Default)]
struct WinState {
    settings: Settings,
    live: LiveInfo,
    scroll: i32,
    hot: Option<Hit>,
    tracking: bool,
}

thread_local! {
    static OPEN: RefCell<Option<HWND>> = const { RefCell::new(None) };
    static STATE: RefCell<WinState> = RefCell::new(WinState::default());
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

fn scale_of(hwnd: HWND) -> f32 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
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

/// Opens the settings window, or refreshes and focuses the open one.
pub fn open() {
    if let Some(h) = OPEN.with(|o| *o.borrow()) {
        refresh_live();
        redraw(h);
        unsafe { SetForegroundWindow(h) };
        return;
    }
    let loaded = store::load();
    let live = snapshot_live(&loaded);
    STATE.with(|st| *st.borrow_mut() = WinState { settings: loaded, live, scroll: 0, hot: None, tracking: false });
    let cls = class();
    let title = wide("WinRust BorderFX");
    unsafe {
        let hwnd = CreateWindowExW(
            0, cls.as_ptr(), title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_THICKFRAME | WS_VISIBLE,
            200, 120, LOGICAL_W as i32, LOGICAL_H as i32,
            null_mut(), null_mut(), GetModuleHandleW(null()), null(),
        );
        if hwnd.is_null() {
            return;
        }
        let sc = scale_of(hwnd);
        SetWindowPos(hwnd, null_mut(), 0, 0, (LOGICAL_W * sc).round() as i32, (LOGICAL_H * sc).round() as i32, SWP_NOMOVE);
        let c = theme::current();
        let _ = crate::native::apply(hwnd, winrust_common::win11(), c.dark, theme::colorref_of(c.bg), theme::colorref_of(c.text), None);
        OPEN.with(|o| *o.borrow_mut() = Some(hwnd));
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        // WINEVENT_SKIPOWNPROCESS ignores our own settings window; feed it straight to the tracker so it gets the
        // exact same BorderFX border + replaced title bar as every other window.
        crate::hook::with_tracker(|t| t.update(hwnd));
    }
}

fn refresh_live() {
    let snap = STATE.with(|st| snapshot_live(&st.borrow().settings));
    STATE.with(|st| st.borrow_mut().live = snap);
}

fn commit(hwnd: HWND) {
    STATE.with(|st| store::save(&st.borrow().settings));
    crate::hook::with_tracker(|t| t.reload());
    refresh_live();
    redraw(hwnd);
    winrust_common::style::broadcast();
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let ((w, h), sc) = (client(hwnd), scale_of(hwnd));
            let (s, live, scroll, hot) = STATE.with(|st| {
                let st = st.borrow();
                (st.settings.clone(), st.live.clone(), st.scroll, st.hot.clone())
            });
            let lay = layout::build(w, sc, &s, &live);
            let scroll = layout::clamp_scroll(scroll, lay.content_h, h);
            crate::layer::paint_window(hwnd, w, h, |dc, _px, w, h| draw(dc, w, h, scroll, &lay, &s, hot.as_ref()));
            return 0;
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam & 0xFFFF) as i16 as i32, (lparam >> 16 & 0xFFFF) as i16 as i32);
            let ((w, _), sc) = (client(hwnd), scale_of(hwnd));
            let changed = STATE.with(|st| {
                let mut st = st.borrow_mut();
                if !st.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    unsafe { TrackMouseEvent(&mut t) };
                    st.tracking = true;
                }
                let lay = layout::build(w, sc, &st.settings, &st.live);
                let next = layout::hit(&lay, x, y + st.scroll);
                let diff = next != st.hot;
                st.hot = next;
                diff
            });
            if changed { redraw(hwnd); }
            return 0;
        }
        WM_MOUSELEAVE => {
            let changed = STATE.with(|st| {
                let mut st = st.borrow_mut();
                st.tracking = false;
                st.hot.take().is_some()
            });
            if changed { redraw(hwnd); }
            return 0;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16 as i32;
            let ((w, h), sc) = (client(hwnd), scale_of(hwnd));
            let changed = STATE.with(|st| {
                let mut st = st.borrow_mut();
                let lay = layout::build(w, sc, &st.settings, &st.live);
                let next = layout::clamp_scroll(st.scroll - (delta / 120) * (48.0 * sc).round() as i32, lay.content_h, h);
                let diff = next != st.scroll;
                st.scroll = next;
                diff
            });
            if changed { redraw(hwnd); }
            return 0;
        }
        WM_SIZE => {
            let ((w, h), sc) = (client(hwnd), scale_of(hwnd));
            STATE.with(|st| {
                let mut st = st.borrow_mut();
                let lay = layout::build(w, sc, &st.settings, &st.live);
                st.scroll = layout::clamp_scroll(st.scroll, lay.content_h, h);
            });
            redraw(hwnd);
            return 0;
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lparam & 0xFFFF) as i16 as i32, (lparam >> 16 & 0xFFFF) as i16 as i32);
            let ((w, _), sc) = (client(hwnd), scale_of(hwnd));
            let hit = STATE.with(|st| {
                let st = st.borrow();
                layout::hit(&layout::build(w, sc, &st.settings, &st.live), x, y + st.scroll)
            });
            if let Some(hit) = hit {
                match hit {
                    Hit::OpenFile => STATE.with(|st| open_config_file(hwnd, &st.borrow().settings)),
                    other => {
                        STATE.with(|st| apply_hit(&mut st.borrow_mut().settings, other));
                        commit(hwnd);
                    }
                }
            }
            return 0;
        }
        WM_WINDOWPOSCHANGED => {
            let res = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            crate::hook::with_tracker(|t| t.on_location(hwnd));
            return res;
        }
        WM_ACTIVATE => {
            let res = unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            if (wparam & 0xFFFF) != 0 {
                crate::hook::with_tracker(|t| t.focus(hwnd));
            } else {
                crate::hook::with_tracker(|t| t.update(hwnd));
            }
            return res;
        }
        WM_DESTROY => {
            OPEN.with(|o| *o.borrow_mut() = None);
            crate::hook::with_tracker(|t| t.remove(hwnd));
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn draw(dc: windows_sys::Win32::Graphics::Gdi::HDC, w: i32, h: i32, scroll: i32, lay: &layout::Layout, s: &Settings, hot: Option<&Hit>) -> bool {
    let c = theme::current();
    let ok = d2d::draw(dc as _, w, h, |cv| {
        cv.clear(0xFF00_0000 | c.bg);
        paint::draw_shapes(cv, w, h, scroll, lay, s, hot, &c);
        Some(())
    });
    if ok {
        paint::draw_text(dc, w, h, scroll, lay, s, &c);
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
