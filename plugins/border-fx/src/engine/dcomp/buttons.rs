//! Interactive caption buttons hosted on a DirectComposition window (M3.3b).
//!
//! A DComp visual alone cannot receive clicks, so caption buttons keep a real non-activating window covering
//! `geo.buttons` (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, no `WS_EX_TRANSPARENT`). Hover,
//! press and `WM_SYSCOMMAND` dispatch reuse `crate::buttons::{sync_state, handle_msg, remove_state}` verbatim; only
//! the painting backend switches from `UpdateLayeredWindow` to a persistent `IDCompositionVirtualSurface`.
//!
//! Because a standard window's button strip keeps constant `(w, h)` across resizes, dragging an edge only moves this
//! window — zero CPU repaint until focus, zoom state, theme or hover/press changes.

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
    IDCompositionDesktopDevice, IDCompositionTarget, IDCompositionVirtualSurface, IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOP, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_POPUP,
};

struct Surface {
    dcomp: IDCompositionDesktopDevice,
    dw: IDWriteFactory,
    visual: IDCompositionVisual2,
    surface: IDCompositionVirtualSurface,
    cap: (i32, i32),
}

thread_local! {
    /// Per-HWND DComp surface so the window procedure can repaint and commit on mouse hover/press.
    static SURFACES: RefCell<HashMap<isize, Surface>> = RefCell::new(HashMap::new());
}

fn class() -> *const u16 {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXDCompButtons".encode_utf16().chain([0]).collect();
        crate::layer::register(&n, Some(proc_));
        n
    })
    .as_ptr()
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    buttons::handle_msg(hwnd, msg, wparam, lparam, |s| {
        repaint(hwnd, s, true);
    })
}

/// Renders `s` into `hwnd`'s persistent DComp button surface. `commit` is true when called from `WndProc` (hover/press)
/// and false when called from `DCompEngine::apply` (which batches one commit at the end).
fn repaint(hwnd: HWND, s: &State, commit: bool) -> bool {
    let (w, h) = (s.geo.buttons.width(), s.geo.buttons.height());
    if w <= 0 || h <= 0 {
        return false;
    }
    let key = hwnd as isize;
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

/// Interactive DComp caption-button host for one window.
pub struct DCompButtons {
    hwnd: HWND,
    _target: IDCompositionTarget,
    rect: Rect,
    painted: bool,
    visible: bool,
}

impl DCompButtons {
    pub fn new(dev: &Devices) -> Option<DCompButtons> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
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
            let visual = unsafe { dev.dcomp.CreateVisual() }?;
            let surface = unsafe {
                dev.dcomp.CreateVirtualSurface(1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
            }?;
            unsafe {
                visual.SetContent(&surface)?;
                target.SetRoot(&visual)?;
            }
            Ok((target, visual, surface))
        };
        match make() {
            Ok((_target, visual, surface)) => {
                SURFACES.with_borrow_mut(|m| {
                    m.insert(
                        hwnd as isize,
                        Surface { dcomp: dev.dcomp.clone(), dw: dev.dw.clone(), visual, surface, cap: (0, 0) },
                    );
                });
                Some(DCompButtons { hwnd, _target, rect: Rect::default(), painted: false, visible: false })
            }
            Err(_) => {
                unsafe { DestroyWindow(hwnd) };
                None
            }
        }
    }

    pub fn place(&mut self, owner: HWND, geo: Geo, focused: bool, colors: Colors, scale: f32, cap: crate::config::Caption) {
        let r = geo.buttons;
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 {
            return;
        }
        // Geometry always follows the window first (stay hidden until stack_above shows it in the right z slot).
        if r != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            self.rect = r;
        }
        let (s, changed) = buttons::sync_state(self.hwnd, owner, geo, focused, colors, scale, cap);
        if changed || !self.painted {
            self.painted = repaint(self.hwnd, &s, false);
        }
    }

    /// Stacks the buttons right above `below`, showing them in the same call so they never flash at the top.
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

impl Drop for DCompButtons {
    fn drop(&mut self) {
        buttons::remove_state(self.hwnd);
        SURFACES.with_borrow_mut(|m| m.remove(&(self.hwnd as isize)));
        unsafe { DestroyWindow(self.hwnd) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dcomp_buttons_build_and_paint_hidden() {
        let Some(dev) = Devices::create() else { return };
        let mut b = DCompButtons::new(&dev).expect("DCompButtons::new");
        let geo = Geo {
            bar: Rect { left: 100, top: 100, right: 600, bottom: 138 },
            buttons: Rect { left: 423, top: 100, right: 600, bottom: 138 },
            slots: [Some((0, 60)), Some((60, 119)), Some((118, 177))],
        };
        // place() keeps the window hidden until stack_above(), so nothing flashes on screen.
        b.place(null_mut(), geo, true, crate::theme::current(), 1.25, crate::config::Caption::default());
        assert!(b.painted);
        assert!(dev.commit());
        drop(b);
    }
}
