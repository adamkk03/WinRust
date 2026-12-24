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
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVirtualSurface, IDCompositionVisual2};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn};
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
    /// One virtual surface for the border's whole life: `Resize` grows it in place without reallocating the backing
    /// store (the per-event `CreateSurface` + `SetContent` of M3.2 was the race that caused blank/stale frames).
    surface: IDCompositionVirtualSurface,
    /// How big the virtual surface has been grown to (grown, never shrunk).
    cap: (i32, i32),
    /// The look its surface was painted with, and the host rect it sits at; `None` until the first paint.
    look: Option<Look>,
    rect: Rect,
    /// The host-local (w, h) the click-through region was last cut for (so it is only recut on a size change).
    region: (i32, i32),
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
        type Built = (IDCompositionTarget, IDCompositionVisual2, IDCompositionVirtualSurface);
        let make = || -> windows::core::Result<Built> {
            let target = unsafe { dev.dcomp.CreateTargetForHwnd(host, true) }?;
            let border = unsafe { dev.dcomp.CreateVisual() }?;
            // One virtual surface for the visual's life; it is Resized and redrawn in place, never replaced.
            let surface: IDCompositionVirtualSurface =
                unsafe { dev.dcomp.CreateVirtualSurface(1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED) }?;
            unsafe { border.SetContent(&surface) }?;
            unsafe { target.SetRoot(&border) }?;
            Ok((target, border, surface))
        };
        match make() {
            Ok((_target, border, surface)) => {
                Some(Host { hwnd, _target, border, surface, cap: (0, 0), look: None, rect: Rect::default(), region: (0, 0), visible: false })
            }
            Err(_) => {
                unsafe { DestroyWindow(hwnd) };
                None
            }
        }
    }

    /// Puts the border around `frame` with `look`. The host spans the padded rect; the ring surface is re-rendered
    /// only when the pixel size or the look changes (a move or same-size resize re-renders nothing). Returns false if
    /// a needed GPU step failed (the engine then drops this host and may fall back).
    pub fn place(&mut self, frame: Rect, look: Look) -> bool {
        let p = look.pad;
        let r = Rect { left: frame.left - p, top: frame.top - p, right: frame.right + p, bottom: frame.bottom + p };
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 {
            return false;
        }
        let resized = w != self.rect.width() || h != self.rect.height();

        // GEOMETRY ALWAYS FOLLOWS THE WINDOW FIRST. Moving/sizing the host and cutting the click-through region are
        // cheap and never fail; the GPU surface render below may lose a race under a fast resize. Doing geometry first
        // means the ring stays glued to the window even on a render miss -- the earlier order returned before this and
        // left the border frozen off to the side.
        let flags = if self.visible { SWP_NOZORDER | SWP_NOACTIVATE } else { SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW };
        unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, flags) };
        if self.region != (w, h) {
            self.set_region(w, h, &look);
            self.region = (w, h);
        }
        // Clip the visual to the current size: the virtual surface is grown and never shrunk, so without this clip a
        // shrink would show the stale pixels in the extra capacity beyond the window.
        let clip = windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
        let _ = unsafe { self.border.SetClip2(&clip) };
        self.rect = r;
        self.visible = true;

        // Then the ring content, only when the size or look changed. A miss leaves `look` unchanged so the next event
        // re-renders at the current size; the geometry above already tracks the window regardless.
        if resized || self.look != Some(look) {
            if self.render(w, h, &look) {
                self.look = Some(look);
            } else {
                return false;
            }
        }
        true
    }

    /// Sets the host's window region to the ring (outer rounded rect minus the inner window hole), in host-local px,
    /// so the center is not part of the window and clicks fall through to the app.
    fn set_region(&self, w: i32, h: i32, look: &Look) {
        let e = look.pad + look.overlap;
        let orad = look.outer_radius.round() as i32;
        let irad = look.inner_radius.round() as i32;
        unsafe {
            let outer = if orad > 0 { CreateRoundRectRgn(0, 0, w + 1, h + 1, orad * 2, orad * 2) } else { CreateRectRgn(0, 0, w, h) };
            let inner = if irad > 0 {
                CreateRoundRectRgn(e, e, w - e + 1, h - e + 1, irad * 2, irad * 2)
            } else {
                CreateRectRgn(e, e, w - e, h - e)
            };
            CombineRgn(outer, outer, inner, RGN_DIFF);
            DeleteObject(inner);
            // SetWindowRgn takes ownership of `outer`; the system frees it. bRedraw = 0: do not force an immediate
            // (non-composited) repaint -- the DComp Commit that follows presents the frame atomically, no flicker.
            SetWindowRgn(self.hwnd, outer, 0);
        }
    }

    /// Redraws the ring into the persistent virtual surface, growing it first if the window outgrew it. The visual's
    /// content is set once (in `new`), so this never swaps content -- only its pixels change.
    fn render(&mut self, w: i32, h: i32, look: &Look) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
        // Grow the virtual surface if the window outgrew it (never shrink: a shrink keeps the allocation for the next
        // grow and avoids churn). The visual is clipped to the current w x h in `place`, so extra capacity is hidden.
        if w > self.cap.0 || h > self.cap.1 {
            let (nw, nh) = (w.max(self.cap.0), h.max(self.cap.1));
            if unsafe { self.surface.Resize(nw as u32, nh as u32) }.is_err() {
                return false;
            }
            self.cap = (nw, nh);
        }
        let draw = || -> windows::core::Result<()> {
            let update = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: w, bottom: h };
            let mut offset = POINT { x: 0, y: 0 };
            let dc: windows::Win32::Graphics::Direct2D::ID2D1DeviceContext =
                unsafe { self.surface.BeginDraw(Some(&update as *const _ as *const _), &mut offset as *mut _ as *mut _) }?;
            let ok = ring::draw(&dc, offset.x as f32, offset.y as f32, w as f32, h as f32, look);
            unsafe { self.surface.EndDraw() }?;
            if !ok {
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
            }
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
