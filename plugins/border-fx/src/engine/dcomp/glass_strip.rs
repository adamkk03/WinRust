//! Real-time DWM behind-window blur strip for injected True Glass (`--features inject`): sits over the clipped native
//! title-bar band (`geo.bar`), runs DWM's native `ACCENT_ENABLE_BLURBEHIND` over REAL live windows & wallpaper behind
//! the app, and forwards drag / double-click / system-menu / top-edge resize cleanly back to the owner window.

use crate::geometry::Rect;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows_sys::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, FillRect, GetStockObject, RGN_OR, SetWindowRgn,
    ValidateRect, BLACK_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GetCursorPos, GetWindow, HWND_TOP,
    HTCAPTION, HTTOP, IDC_ARROW, IDC_SIZENS, IsZoomed, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW,
    SC_MAXIMIZE, SC_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetCursor,
    SetForegroundWindow, SetWindowPos, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SYSCOMMAND, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

const WM_POPUPSYSTEMMENU: u32 = 0x0313;

#[derive(Clone, Copy)]
struct StripInfo {
    owner: HWND,
    scale: f32,
    zoomed: bool,
    top_y: i32,
}

thread_local! {
    static OWNERS: RefCell<HashMap<isize, StripInfo>> = RefCell::new(HashMap::new());
}

fn class() -> *const u16 {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXGlassStrip".encode_utf16().chain([0]).collect();
        unsafe {
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(proc_),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: n.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
        }
        n
    })
    .as_ptr()
}

fn enable_dwm_blur(hwnd: HWND) {
    #[repr(C)]
    struct Accent { state: u32, flags: u32, color: u32, anim: u32 }
    #[repr(C)]
    struct Data { attr: u32, data: *mut Accent, size: usize }
    type Swca = unsafe extern "system" fn(HWND, *mut Data) -> i32;
    let u: Vec<u16> = "user32.dll\0".encode_utf16().collect();
    unsafe {
        let m = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &m);
        let Some(f) = GetProcAddress(GetModuleHandleW(u.as_ptr()), c"SetWindowCompositionAttribute".as_ptr() as *const u8) else { return };
        let f: Swca = std::mem::transmute(f);
        // ACCENT_ENABLE_BLURBEHIND (3): real-time DWM Gaussian blur of live windows + wallpaper with zero Win10 resize lag.
        let mut a = Accent { state: 3, flags: 0, color: 0, anim: 0 };
        let mut d = Data { attr: 19, data: &mut a, size: std::mem::size_of::<Accent>() };
        f(hwnd, &mut d);
    }
}

fn screen_xy_lparam() -> isize {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) };
    ((pt.y as u16 as usize) << 16 | (pt.x as u16 as usize)) as isize
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let info = OWNERS.with_borrow(|m| m.get(&(hwnd as isize)).copied());
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            unsafe {
                let mut ps: windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT = std::mem::zeroed();
                let dc = windows_sys::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
                let mut rc: RECT = std::mem::zeroed();
                windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                // Solid black with DwmExtendFrameIntoClientArea(-1) = alpha 0 in DWM -> crystal-clear blur surface.
                FillRect(dc, &rc, GetStockObject(BLACK_BRUSH) as _);
                windows_sys::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
                ValidateRect(hwnd, null());
            }
            return 0;
        }
        WM_SETCURSOR => {
            if let Some(i) = info {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut pt) };
                let top_band = !i.zoomed && (pt.y - i.top_y) < (4.0 * i.scale).round() as i32;
                unsafe { SetCursor(LoadCursorW(null_mut(), if top_band { IDC_SIZENS } else { IDC_ARROW })) };
                return 1;
            }
        }
        WM_LBUTTONDOWN => {
            if let Some(i) = info {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe { GetCursorPos(&mut pt) };
                let top_band = !i.zoomed && (pt.y - i.top_y) < (4.0 * i.scale).round() as i32;
                let ht = if top_band { HTTOP } else { HTCAPTION } as usize;
                unsafe {
                    ReleaseCapture();
                    SetForegroundWindow(i.owner);
                    PostMessageW(i.owner, WM_NCLBUTTONDOWN, ht, screen_xy_lparam());
                }
            }
            return 0;
        }
        WM_LBUTTONDBLCLK => {
            if let Some(i) = info {
                let sc = if unsafe { IsZoomed(i.owner) } != 0 { SC_RESTORE } else { SC_MAXIMIZE } as usize;
                unsafe { PostMessageW(i.owner, WM_SYSCOMMAND, sc, 0) };
            }
            return 0;
        }
        WM_RBUTTONUP => {
            if let Some(i) = info {
                unsafe {
                    SetForegroundWindow(i.owner);
                    PostMessageW(i.owner, WM_POPUPSYSTEMMENU, 0, screen_xy_lparam());
                }
            }
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Real-time DWM behind-window blur strip paired with one `Host` on an injected True Glass window.
pub struct GlassStrip {
    hwnd: HWND,
    rect: Rect,
    rgn_key: (i32, i32, i32),
    visible: bool,
}

impl GlassStrip {
    pub fn new() -> Option<GlassStrip> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class(),
                null(),
                WS_POPUP,
                0, 0, 0, 0,
                null_mut(), null_mut(), GetModuleHandleW(null()), null(),
            )
        };
        if hwnd.is_null() { return None; }
        enable_dwm_blur(hwnd);
        Some(GlassStrip { hwnd, rect: Rect::default(), rgn_key: (0, 0, -1), visible: false })
    }

    pub fn place(&mut self, owner: HWND, bar: Rect, radius: i32, scale: f32, zoomed: bool) {
        let (w, h) = (bar.width(), bar.height());
        if w <= 0 || h <= 0 { return; }
        OWNERS.with_borrow_mut(|m| m.insert(self.hwnd as isize, StripInfo { owner, scale, zoomed, top_y: bar.top }));
        if bar != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), bar.left, bar.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            self.rect = bar;
        }
        let r = if zoomed { 0 } else { radius.max(0) };
        let key = (w, h, r);
        if key != self.rgn_key {
            self.rgn_key = key;
            unsafe {
                if r <= 0 {
                    SetWindowRgn(self.hwnd, null_mut(), 1);
                } else {
                    // Round ONLY the top two corners so the bottom meets the app's menu/client bar squarely.
                    let top = CreateRoundRectRgn(0, 0, w + 1, h + 1, r * 2, r * 2);
                    let bot = CreateRectRgn(0, r.min(h), w, h);
                    if !top.is_null() && !bot.is_null() {
                        CombineRgn(top, top, bot, RGN_OR);
                        DeleteObject(bot as _);
                        if SetWindowRgn(self.hwnd, top, 1) == 0 { DeleteObject(top as _); }
                    } else {
                        if !top.is_null() { DeleteObject(top as _); }
                        if !bot.is_null() { DeleteObject(bot as _); }
                    }
                }
            }
        }
    }

    pub fn fast_move(&mut self, bar: Rect) {
        if bar != self.rect {
            let (w, h) = (bar.width(), bar.height());
            if w > 0 && h > 0 {
                unsafe { SetWindowPos(self.hwnd, null_mut(), bar.left, bar.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
                self.rect = bar;
                OWNERS.with_borrow_mut(|m| if let Some(i) = m.get_mut(&(self.hwnd as isize)) { i.top_y = bar.top; });
            }
        }
    }

    pub fn stack_above(&mut self, below: HWND) -> HWND {
        unsafe {
            let prev = GetWindow(below, GW_HWNDPREV);
            if prev != self.hwnd || !self.visible {
                let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                if prev == self.hwnd { flags |= SWP_NOZORDER; }
                SetWindowPos(self.hwnd, if prev.is_null() { HWND_TOP } else { prev }, 0, 0, 0, 0, flags);
                self.visible = true;
            }
        }
        self.hwnd
    }
}

impl Drop for GlassStrip {
    fn drop(&mut self) {
        OWNERS.with_borrow_mut(|m| m.remove(&(self.hwnd as isize)));
        unsafe { DestroyWindow(self.hwnd) };
    }
}
