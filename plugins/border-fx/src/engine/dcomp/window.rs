//! One decorated window's DirectComposition host: a transparent, click-through host window the compositor targets, a
//! root visual, and a border surface drawn once per size with Direct2D. On a resize we move/size the host and, only
//! when the pixel size changes, re-render the ring; then the engine commits. No per-event CPU repaint of unchanged
//! content, and the DWM composites the move itself.

use super::device::Devices;
use super::ring;
use crate::geometry::Rect;
use crate::look::Look;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows::Win32::Graphics::DirectComposition::{IDCompositionSurface, IDCompositionTarget, IDCompositionVisual2};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOP, RegisterClassW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

fn class() -> *const u16 {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXDComp".encode_utf16().chain([0]).collect();
        unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: GetModuleHandleW(null()), lpszClassName: n.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc);
        }
        n
    })
    .as_ptr()
}

extern "system" fn proc_(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// The DComp host and border visual for one window.
pub struct Host {
    hwnd: HWND,
    _target: IDCompositionTarget,
    border: IDCompositionVisual2,
    /// The look its surface was painted with, and the host rect it sits at; `None` until the first paint.
    look: Option<Look>,
    rect: Rect,
    visible: bool,
}

impl Host {
    /// A hidden host window targeted by the compositor, with an empty border visual as its root.
    pub fn new(dev: &Devices) -> Option<Host> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class(),
                null(),
                WS_POPUP,
                0, 0, 0, 0,
                null_mut(), null_mut(), GetModuleHandleW(null()), null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let host = windows::Win32::Foundation::HWND(hwnd as _);
        let make = || -> windows::core::Result<(IDCompositionTarget, IDCompositionVisual2)> {
            let target = unsafe { dev.dcomp.CreateTargetForHwnd(host, true) }?;
            let border = unsafe { dev.dcomp.CreateVisual() }?;
            unsafe { target.SetRoot(&border) }?;
            Ok((target, border))
        };
        match make() {
            Ok((_target, border)) => Some(Host { hwnd, _target, border, look: None, rect: Rect::default(), visible: false }),
            Err(_) => {
                unsafe { DestroyWindow(hwnd) };
                None
            }
        }
    }

    /// Puts the border around `frame` with `look`. The host spans the padded rect; the ring surface is re-rendered
    /// only when the pixel size or the look changes (a move or same-size resize re-renders nothing). Returns false if
    /// a needed GPU step failed (the engine then drops this host and may fall back).
    pub fn place(&mut self, dev: &Devices, frame: Rect, look: Look) -> bool {
        let p = look.pad;
        let r = Rect { left: frame.left - p, top: frame.top - p, right: frame.right + p, bottom: frame.bottom + p };
        let resized = r.width() != self.rect.width() || r.height() != self.rect.height();
        if resized || self.look != Some(look) {
            if !self.render(dev, r.width(), r.height(), &look) {
                return false;
            }
            self.look = Some(look);
        }
        // Move/size the host window; the compositor keeps the visual glued to it.
        let flags = if self.visible { SWP_NOZORDER | SWP_NOACTIVATE } else { SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW };
        unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, r.width(), r.height(), flags) };
        self.rect = r;
        self.visible = true;
        true
    }

    /// Renders the ring into a fresh DComp surface sized `w` x `h` and sets it as the border visual's content.
    fn render(&mut self, dev: &Devices, w: i32, h: i32, look: &Look) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        let draw = || -> windows::core::Result<()> {
            let surface: IDCompositionSurface =
                unsafe { dev.dcomp.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED) }?;
            let mut offset = POINT { x: 0, y: 0 };
            let dc: windows::Win32::Graphics::Direct2D::ID2D1DeviceContext =
                unsafe { surface.BeginDraw(None, &mut offset as *mut _ as *mut _) }?;
            let ok = ring::draw(&dc, offset.x as f32, offset.y as f32, w as f32, h as f32, look);
            unsafe { surface.EndDraw() }?;
            if !ok {
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
            }
            unsafe { self.border.SetContent(&surface) }?;
            Ok(())
        };
        draw().is_ok()
    }

    /// The host window, so the caption layers can stack above it.
    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Stacks the host right above `below` (showing it in the same call so a hidden window is not lifted to the top).
    pub fn stack_above(&mut self, below: HWND) {
        unsafe {
            let prev = GetWindow(below, GW_HWNDPREV);
            if prev == self.hwnd && self.visible {
                return;
            }
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            if prev == self.hwnd {
                flags |= SWP_NOZORDER;
            }
            SetWindowPos(self.hwnd, if prev.is_null() { HWND_TOP } else { prev }, 0, 0, 0, 0, flags);
        }
        self.visible = true;
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}
