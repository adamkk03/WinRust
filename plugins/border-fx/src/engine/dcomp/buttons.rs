//! Unified caption buttons: the **pixels** live as a child `IDCompositionVisual2` inside the window's single `Host`
//! visual tree (committed atomically with the border ring and title bar — mathematically impossible to separate or lag
//! behind on resize), while mouse hover/press/clicks are caught by a tiny 100% **invisible** input-only window
//! (`WS_EX_NOREDIRECTIONBITMAP`, NO DComp target, 0 bytes VRAM, 0 pixels drawn).

use super::buttons_paint;
use super::device::Devices;
use crate::buttons::{self, State};
use crate::capgeo::Geo;
use crate::geometry::Rect;
use crate::theme::Colors;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectComposition::{
    IDCompositionDesktopDevice, IDCompositionVirtualSurface, IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ValidateRect;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WM_ERASEBKGND, WM_PAINT, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

struct Surface {
    dcomp: IDCompositionDesktopDevice,
    dw: IDWriteFactory,
    visual: IDCompositionVisual2,
    surface: IDCompositionVirtualSurface,
    cap: (i32, i32),
}

thread_local! {
    /// Keyed by the invisible catcher HWND so mouse hover/press repaints the `Host`'s button visual + commits.
    static SURFACES: RefCell<HashMap<isize, Surface>> = RefCell::new(HashMap::new());
}

fn class() -> *const u16 {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXDCompBtnCatch".encode_utf16().chain([0]).collect();
        crate::layer::register(&n, Some(proc_));
        n
    })
    .as_ptr()
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_ERASEBKGND {
        return 1; // invisible input-only window: never erase
    }
    if msg == WM_PAINT {
        unsafe { ValidateRect(hwnd, null()) };
        return 0;
    }
    buttons::handle_msg(hwnd, msg, wparam, lparam, |s| {
        repaint(hwnd, s, true);
    })
}

fn repaint(catcher: HWND, s: &State, commit: bool) -> bool {
    let (w, h) = (s.geo.buttons.width(), s.geo.buttons.height());
    if w <= 0 || h <= 0 {
        return false;
    }
    let key = catcher as isize;
    let dcomp = SURFACES.with_borrow_mut(|m| {
        let surf = m.get_mut(&key)?;
        if w > surf.cap.0 || h > surf.cap.1 {
            let (nw, nh) = (w.max(surf.cap.0), h.max(surf.cap.1));
            if unsafe { surf.surface.Resize(nw as u32, nh as u32) }.is_err() {
                return None;
            }
            surf.cap = (nw, nh);
        }
        let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
        let _ = unsafe { surf.visual.SetClip2(&clip) };

        let update = RECT { left: 0, top: 0, right: w, bottom: h };
        let mut off = POINT { x: 0, y: 0 };
        let dc: ID2D1DeviceContext =
            unsafe { surf.surface.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }.ok()?;
        let ok = buttons_paint::draw(&dc, &surf.dw, off.x as f32, off.y as f32, w as f32, h as f32, s);
        if unsafe { surf.surface.EndDraw() }.is_err() || !ok {
            return None;
        }
        Some(surf.dcomp.clone())
    });
    match dcomp {
        Some(dc) => {
            if commit {
                let _ = unsafe { dc.Commit() };
            }
            true
        }
        None => false,
    }
}

/// Caption-button visual (child of `Host`'s root) paired with an invisible input-only catcher HWND.
pub struct ButtonsVisual {
    visual: IDCompositionVisual2,
    catcher: HWND,
    rect: Rect,
    catcher_rect: Rect,
    catcher_dx: i32,
    painted: bool,
    visible: bool,
}

impl ButtonsVisual {
    pub fn new(dev: &Devices) -> Option<ButtonsVisual> {
        let catcher = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class(),
                null(),
                WS_POPUP,
                0, 0, 0, 0,
                null_mut(), null_mut(), GetModuleHandleW(null()), null(),
            )
        };
        if catcher.is_null() {
            return None;
        }
        let make = || -> windows::core::Result<(IDCompositionVisual2, IDCompositionVirtualSurface)> {
            let visual = unsafe { dev.dcomp.CreateVisual() }?;
            let surface = unsafe {
                dev.dcomp.CreateVirtualSurface(1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
            }?;
            unsafe { visual.SetContent(&surface)? };
            Ok((visual, surface))
        };
        match make() {
            Ok((visual, surface)) => {
                SURFACES.with_borrow_mut(|m| {
                    m.insert(
                        catcher as isize,
                        Surface { dcomp: dev.dcomp.clone(), dw: dev.dw.clone(), visual: visual.clone(), surface, cap: (0, 0) },
                    );
                });
                Some(ButtonsVisual { visual, catcher, rect: Rect::default(), catcher_rect: Rect::default(), catcher_dx: 0, painted: false, visible: false })
            }
            Err(_) => {
                unsafe { DestroyWindow(catcher) };
                None
            }
        }
    }

    pub fn visual(&self) -> &IDCompositionVisual2 {
        &self.visual
    }

    /// Full update: positions the visual inside `Host` + moves the invisible catcher, repainting only on look change.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        owner: HWND,
        host_left: i32,
        host_top: i32,
        geo: Geo,
        focused: bool,
        colors: Colors,
        scale: f32,
        zoomed: bool,
        disabled: [bool; 3],
        cap: crate::config::Caption,
    ) {
        let r = geo.buttons;
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 {
            return;
        }
        let bl = crate::btngeo::compute(geo.slots, w as f32, h as f32, scale, zoomed, cap.button_layout, cap.button_metrics);
        let dx = bl.catcher_dx.clamp(0, (w - 1).max(0));
        let cr = Rect { left: r.left + dx, ..r };
        unsafe {
            let _ = self.visual.SetOffsetX2((r.left - host_left) as f32);
            let _ = self.visual.SetOffsetY2((r.top - host_top) as f32);
        }
        if cr != self.catcher_rect {
            unsafe { SetWindowPos(self.catcher, null_mut(), cr.left, cr.top, cr.width(), cr.height(), SWP_NOZORDER | SWP_NOACTIVATE) };
            self.catcher_rect = cr;
        }
        self.rect = r;
        self.catcher_dx = dx;
        let (s, changed) = buttons::sync_state(self.catcher, owner, geo, focused, colors, scale, zoomed, disabled, cap, dx);
        if changed || !self.painted {
            self.painted = repaint(self.catcher, &s, false);
        }
    }

    /// Zero-paint resize fast path: shifts the button visual inside `Host` (atomic!) and repositions the invisible catcher.
    pub fn fast_move(&mut self, host_left: i32, host_top: i32, geo: Geo) -> bool {
        let r = geo.buttons;
        if !self.painted || r.width() != self.rect.width() || r.height() != self.rect.height() {
            return false;
        }
        let cr = Rect { left: r.left + self.catcher_dx, ..r };
        unsafe {
            let _ = self.visual.SetOffsetX2((r.left - host_left) as f32);
            let _ = self.visual.SetOffsetY2((r.top - host_top) as f32);
        }
        if cr != self.catcher_rect {
            unsafe { SetWindowPos(self.catcher, null_mut(), cr.left, cr.top, cr.width(), cr.height(), SWP_NOZORDER | SWP_NOACTIVATE) };
            self.catcher_rect = cr;
        }
        self.rect = r;
        buttons::update_geo(self.catcher, geo);
        true
    }

    /// Stacks the invisible catcher right above `below` (shows it atomically on first stack).
    pub fn stack_above(&mut self, below: HWND) {
        unsafe {
            let prev = GetWindow(below, GW_HWNDPREV);
            if prev == self.catcher && self.visible {
                return;
            }
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            if prev == self.catcher {
                flags |= SWP_NOZORDER;
            }
            SetWindowPos(self.catcher, if prev.is_null() { HWND_TOP } else { prev }, 0, 0, 0, 0, flags);
        }
        self.visible = true;
    }
}

impl Drop for ButtonsVisual {
    fn drop(&mut self) {
        buttons::remove_state(self.catcher);
        SURFACES.with_borrow_mut(|m| m.remove(&(self.catcher as isize)));
        unsafe { DestroyWindow(self.catcher) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unified_buttons_visual_builds_and_paints_hidden() {
        let Some(dev) = Devices::create() else { return };
        let mut b = ButtonsVisual::new(&dev).expect("ButtonsVisual::new");
        let geo = Geo {
            bar: Rect { left: 100, top: 100, right: 600, bottom: 138 },
            buttons: Rect { left: 423, top: 100, right: 600, bottom: 138 },
            slots: [Some((0, 60)), Some((60, 119)), Some((118, 177))],
            side_inset: 1,
            group_w: 177,
        };
        b.update(null_mut(), 98, 98, geo, true, crate::theme::current(), 1.25, false, [false; 3], crate::config::Caption::default());
        assert!(b.painted);
        let wider = geo.for_frame(Rect { left: 99, top: 99, right: 750, bottom: 500 });
        assert!(b.fast_move(97, 97, wider));
        assert!(dev.commit());
        drop(b);
    }
}
