//! One unified DirectComposition host per decorated window: border ring (9-slice), title bar (full-width bg + icon/text),
//! and caption buttons ALL live inside a single `IDCompositionTarget` on a single click-through HWND.
//!
//! Because every visible pixel is part of ONE visual tree committed in ONE `Commit()`, the border, title bar and buttons
//! can NEVER tear, separate, or leave a black gap during aggressive resizing. Every resize is pure GPU transforms +
//! offsets with zero `BeginDraw`.

use super::buttons::ButtonsVisual;
use super::device::Devices;
use super::ring::RingVisual;
use super::title::{TitleSpec, TitleVisual};
use crate::capgeo::Geo;
use crate::engine::DecorInput;
use crate::geometry::Rect;
use crate::look::Look;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows::Win32::Graphics::DirectComposition::{IDCompositionRectangleClip, IDCompositionTarget, IDCompositionVisual2};
use windows_sys::Win32::Foundation::HWND;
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
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: n.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
        }
        n
    })
    .as_ptr()
}

extern "system" fn proc_(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// The single unified DComp host for one window: full-width title bar + caption buttons + 9-slice border on top.
pub struct Host {
    hwnd: HWND,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    outer_clip: IDCompositionRectangleClip,
    ring: RingVisual,
    title: Option<TitleVisual>,
    buttons: Option<ButtonsVisual>,
    pad: i32,
    top_pad: i32,
    outer_radius: f32,
    has_border: bool,
    rect: Rect,
    visible: bool,
}

impl Host {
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
        type Built = (IDCompositionTarget, IDCompositionVisual2, IDCompositionRectangleClip, RingVisual);
        let make = || -> windows::core::Result<Built> {
            let target = unsafe { dev.dcomp.CreateTargetForHwnd(host, true) }?;
            let root = unsafe { dev.dcomp.CreateVisual() }?;
            let outer_clip = unsafe { dev.dcomp.CreateRectangleClip() }?;
            let ring = RingVisual::new(dev).ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            unsafe {
                root.SetClip(&outer_clip)?;
                root.AddVisual(ring.visual(), false, None)?;
                target.SetRoot(&root)?;
            }
            Ok((target, root, outer_clip, ring))
        };
        match make() {
            Ok((_target, root, outer_clip, ring)) => Some(Host {
                hwnd, _target, root, outer_clip, ring, title: None, buttons: None,
                pad: 0, top_pad: 0, outer_radius: 0.0, has_border: false, rect: Rect::default(), visible: false,
            }),
            Err(_) => {
                unsafe { DestroyWindow(hwnd) };
                None
            }
        }
    }

    fn set_outer_clip(&self, w: i32, h: i32, radius: f32) {
        unsafe {
            let c = &self.outer_clip;
            let _ = (c.SetLeft2(0.0), c.SetTop2(0.0), c.SetRight2(w as f32), c.SetBottom2(h as f32));
            let _ = (c.SetTopLeftRadiusX2(radius), c.SetTopLeftRadiusY2(radius), c.SetTopRightRadiusX2(radius), c.SetTopRightRadiusY2(radius));
            let _ = (c.SetBottomLeftRadiusX2(radius), c.SetBottomLeftRadiusY2(radius), c.SetBottomRightRadiusX2(radius), c.SetBottomRightRadiusY2(radius));
        }
    }

    /// Full update: positions the single host window and updates the 9-slice ring, title bar, and caption buttons.
    /// When BorderFX replaces the title bar, `top_pad` is 0 so no extra slab is added above the window's title bar.
    pub fn place(&mut self, dev: &mut Devices, input: &DecorInput, border: Option<Look>, cap_geo: Option<Geo>) -> bool {
        let pad = border.map_or(0, |l| l.pad);
        let top_pad = if cap_geo.is_some() { 0 } else { pad };
        let r = Rect {
            left: input.frame.left - pad,
            top: input.frame.top - top_pad,
            right: input.frame.right + pad,
            bottom: input.frame.bottom + pad,
        };
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 {
            return false;
        }

        if r != self.rect {
            let flags = SWP_NOZORDER | SWP_NOACTIVATE;
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, flags) };
            self.rect = r;
        }
        self.pad = pad;
        self.top_pad = top_pad;

        let mut ok = true;
        match border {
            Some(look) => {
                self.has_border = true;
                self.outer_radius = look.outer_radius;
                if !self.ring.update(dev, w, h, look) {
                    ok = false;
                }
            }
            None => {
                self.has_border = false;
                self.outer_radius = 0.0;
                self.ring.hide();
            }
        }
        self.set_outer_clip(w, h, self.outer_radius);

        match cap_geo {
            Some(g) => {
                if self.title.is_none() {
                    if let Some(t) = TitleVisual::new(dev) {
                        // Insert title BELOW ring so custom-coloured borders wrap cleanly around the title bar.
                        if unsafe { self.root.AddVisual(t.visual(), false, self.ring.visual()) }.is_ok() {
                            self.title = Some(t);
                        }
                    }
                }
                if self.buttons.is_none() {
                    if let Some(b) = ButtonsVisual::new(dev) {
                        // Insert buttons ABOVE title and BELOW ring.
                        let anchor = self.title.as_ref().map_or(self.ring.visual(), |t| t.visual());
                        let above = self.title.is_some();
                        if unsafe { self.root.AddVisual(b.visual(), above, anchor) }.is_ok() {
                            self.buttons = Some(b);
                        }
                    }
                }
                if let Some(t) = self.title.as_mut() {
                    let spec = TitleSpec {
                        bar: g.bar,
                        title_w: g.title().width(),
                        text: input.title,
                        icon: input.icon,
                        focused: input.focused,
                        colors: input.colors,
                        scale: input.scale,
                    };
                    let lx = (g.bar.left - r.left) as f32;
                    let ly = (g.bar.top - r.top) as f32;
                    if !t.update(dev, lx, ly, &spec) {
                        ok = false;
                    }
                } else {
                    ok = false;
                }
                if let Some(b) = self.buttons.as_mut() {
                    b.update(input.hwnd, r.left, r.top, g, input.focused, input.colors, input.scale, input.zoomed, input.disabled, input.caption);
                } else {
                    ok = false;
                }
            }
            None => {
                if let Some(b) = self.buttons.take() {
                    let _ = unsafe { self.root.RemoveVisual(b.visual()) };
                }
                if let Some(t) = self.title.take() {
                    let _ = unsafe { self.root.RemoveVisual(t.visual()) };
                }
            }
        }
        ok
    }

    /// Zero-paint resize fast path: moves the single host window and updates 9-slice + title + button GPU transforms
    /// atomically. Returns `false` only if caption truncation changed or caption presence toggled.
    pub fn fast_move(&mut self, frame: Rect, cap_geo: Option<Geo>) -> bool {
        if cap_geo.is_some() != self.title.is_some() {
            return false;
        }
        let r = Rect {
            left: frame.left - self.pad,
            top: frame.top - self.top_pad,
            right: frame.right + self.pad,
            bottom: frame.bottom + self.pad,
        };
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 {
            return false;
        }
        if let Some(g) = cap_geo {
            let (Some(t), Some(b)) = (self.title.as_mut(), self.buttons.as_mut()) else { return false };
            let lx = (g.bar.left - r.left) as f32;
            let ly = (g.bar.top - r.top) as f32;
            if !t.fast_layout(lx, ly, g.bar.width(), g.title().width(), g.bar.height()) {
                return false;
            }
            if !b.fast_move(r.left, r.top, g) {
                return false;
            }
        }
        if r != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            self.rect = r;
        }
        self.set_outer_clip(w, h, self.outer_radius);
        if self.has_border {
            self.ring.layout(w, h);
        }
        true
    }

    /// Stacks this host right above `below`, and the invisible button catcher (if any) right above the host.
    pub fn stack_above(&mut self, below: HWND) {
        unsafe {
            let prev = GetWindow(below, GW_HWNDPREV);
            if prev != self.hwnd || !self.visible {
                let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                if prev == self.hwnd {
                    flags |= SWP_NOZORDER;
                }
                SetWindowPos(self.hwnd, if prev.is_null() { HWND_TOP } else { prev }, 0, 0, 0, 0, flags);
                self.visible = true;
            }
        }
        if let Some(b) = self.buttons.as_mut() {
            b.stack_above(self.hwnd);
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}
