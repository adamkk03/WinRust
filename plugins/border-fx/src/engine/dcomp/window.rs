//! One decorated window's DirectComposition host: a transparent, click-through host window the compositor targets,
//! with a root visual holding the border ring visual and (when the window has a standard title bar) the title visual.
//!
//! `WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT` makes the whole host click-through across processes
//! without a `SetWindowRgn` cutout (which would clip the title visual inside the ring hole), so dragging,
//! double-clicking and the right-click system menu pass straight through to the app while the GPU composites both ring
//! and title in a single `Commit()`.

use super::device::Devices;
use super::ring;
use super::title::{TitleSpec, TitleVisual};
use crate::geometry::Rect;
use crate::look::Look;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::{IDCompositionTarget, IDCompositionVirtualSurface, IDCompositionVisual2};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOP, RegisterClassW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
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

/// The DComp host for one window: border ring + optional click-through title bar visual.
pub struct Host {
    hwnd: HWND,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    border: IDCompositionVisual2,
    /// One virtual surface for the border's whole life: `Resize` grows it in place without reallocating the backing
    /// store (the per-event `CreateSurface` + `SetContent` of M3.2 was the race that caused blank/stale frames).
    surface: IDCompositionVirtualSurface,
    /// Whether `surface` is currently bound to `border` (detached when maximized or borders are toggled off).
    border_bound: bool,
    /// How big the virtual surface has been grown to (grown, never shrunk).
    cap: (i32, i32),
    /// The look its surface was painted with, and the host rect it sits at; `None` until the first paint.
    look: Option<Look>,
    /// The click-through title bar visual, attached above `border` when this window has a replaced standard caption.
    title: Option<TitleVisual>,
    rect: Rect,
    visible: bool,
}

impl Host {
    /// A hidden click-through host window targeted by the compositor, with an empty root + border visual.
    pub fn new(dev: &Devices) -> Option<Host> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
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
        type Built = (IDCompositionTarget, IDCompositionVisual2, IDCompositionVisual2, IDCompositionVirtualSurface);
        let make = || -> windows::core::Result<Built> {
            let target = unsafe { dev.dcomp.CreateTargetForHwnd(host, true) }?;
            let root = unsafe { dev.dcomp.CreateVisual() }?;
            let border = unsafe { dev.dcomp.CreateVisual() }?;
            // One virtual surface for the visual's life; it is Resized and redrawn in place, never replaced.
            let surface: IDCompositionVirtualSurface =
                unsafe { dev.dcomp.CreateVirtualSurface(1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED) }?;
            unsafe {
                root.AddVisual(&border, false, None)?;
                target.SetRoot(&root)?;
            }
            Ok((target, root, border, surface))
        };
        match make() {
            Ok((_target, root, border, surface)) => Some(Host {
                hwnd,
                _target,
                root,
                border,
                surface,
                border_bound: false,
                cap: (0, 0),
                look: None,
                title: None,
                rect: Rect::default(),
                visible: false,
            }),
            Err(_) => {
                unsafe { DestroyWindow(hwnd) };
                None
            }
        }
    }

    /// Updates the host around `frame` with optional `border` ring and optional `title` bar. Geometry always tracks the
    /// window first so a transient GPU render miss never leaves the overlay frozen off to the side.
    pub fn place(&mut self, dev: &Devices, frame: Rect, border: Option<Look>, title: Option<TitleSpec>) -> bool {
        let pad = border.map_or(0, |l| l.pad);
        let r = Rect { left: frame.left - pad, top: frame.top - pad, right: frame.right + pad, bottom: frame.bottom + pad };
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 {
            return false;
        }
        let resized = w != self.rect.width() || h != self.rect.height();

        let flags = if self.visible { SWP_NOZORDER | SWP_NOACTIVATE } else { SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW };
        unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, flags) };
        self.rect = r;
        self.visible = true;

        let mut ok = true;
        match border {
            Some(look) => {
                if !self.border_bound {
                    if unsafe { self.border.SetContent(&self.surface) }.is_ok() {
                        self.border_bound = true;
                    } else {
                        ok = false;
                    }
                }
                let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
                let _ = unsafe { self.border.SetClip2(&clip) };
                if resized || self.look != Some(look) {
                    if self.render_border(w, h, &look) {
                        self.look = Some(look);
                    } else {
                        ok = false;
                    }
                }
            }
            None => {
                if self.border_bound {
                    let _ = unsafe { self.border.SetContent(None::<&windows::core::IUnknown>) };
                    self.border_bound = false;
                }
                self.look = None;
            }
        }

        match title {
            Some(spec) => {
                if self.title.is_none() {
                    if let Some(t) = TitleVisual::new(dev) {
                        if unsafe { self.root.AddVisual(t.visual(), true, &self.border) }.is_ok() {
                            self.title = Some(t);
                        }
                    }
                }
                if let Some(t) = self.title.as_mut() {
                    let lx = (spec.rect.left - r.left) as f32;
                    let ly = (spec.rect.top - r.top) as f32;
                    if !t.update(dev, lx, ly, &spec) {
                        ok = false;
                    }
                } else {
                    ok = false;
                }
            }
            None => {
                if let Some(t) = self.title.take() {
                    let _ = unsafe { self.root.RemoveVisual(t.visual()) };
                }
            }
        }
        ok
    }

    /// Redraws the ring into the persistent virtual surface, growing it first if the window outgrew it.
    fn render_border(&mut self, w: i32, h: i32, look: &Look) -> bool {
        if w <= 0 || h <= 0 {
            return false;
        }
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

    /// The host window, so the caption buttons can stack above it.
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
