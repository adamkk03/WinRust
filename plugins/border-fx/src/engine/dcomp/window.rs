//! One unified DirectComposition host per decorated window: 9-slice border ring, full-width title bar, and caption
//! buttons ALL live inside a single `IDCompositionTarget` on a single click-through HWND.
//!
//! Visual stacking inside `root`:
//! 1. `ring` (9-slice border with uniform `pad` on all 4 sides, clipped by `outer_clip` at `outer_radius`)
//! 2. `caption_root` ABOVE `ring` (clipped by `inner_clip` to the inner hole `[e, e, w - e, h - e]` with
//!    `inner_radius`, holding `title` + `buttons`), so buttons are NEVER occluded by thick borders (even at 6 px) and
//!    the title bar's top corners smoothly match the ring's inner rounding.

use super::bar_paint::BarBgKey;
use super::buttons::ButtonsVisual;
use super::device::Devices;
use super::glass_strip::GlassStrip;
use super::ring::RingVisual;
use super::title::{TitleSpec, TitleVisual};
use crate::capgeo::Geo;
use crate::config::ButtonLayout;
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

fn apply_clip(c: &IDCompositionRectangleClip, l: f32, t: f32, r: f32, b: f32, rad: f32) {
    unsafe {
        let _ = (c.SetLeft2(l), c.SetTop2(t), c.SetRight2(r), c.SetBottom2(b));
        let _ = (c.SetTopLeftRadiusX2(rad), c.SetTopLeftRadiusY2(rad), c.SetTopRightRadiusX2(rad), c.SetTopRightRadiusY2(rad));
        let _ = (c.SetBottomLeftRadiusX2(rad), c.SetBottomLeftRadiusY2(rad), c.SetBottomRightRadiusX2(rad), c.SetBottomRightRadiusY2(rad));
    }
}

/// The single unified DComp host for one window: 9-slice border + inner-clipped caption container (title + buttons).
pub struct Host {
    hwnd: HWND,
    _target: IDCompositionTarget,
    root: IDCompositionVisual2,
    outer_clip: IDCompositionRectangleClip,
    ring: RingVisual,
    caption_root: IDCompositionVisual2,
    inner_clip: IDCompositionRectangleClip,
    title: Option<TitleVisual>,
    buttons: Option<ButtonsVisual>,
    glass_strip: Option<GlassStrip>,
    pad: i32,
    halo: i32,
    edge: i32,
    outer_radius: f32,
    inner_radius: f32,
    /// True in `ButtonLayout::Centered` when border matches title bg: title & buttons expand into top pad so they sit
    /// optically dead-center between the outer top edge and the menu/client area below.
    center_top: bool,
    /// True in `ButtonLayout::Native`: stacks `ring` ABOVE `caption_root` so the border cleanly frames the basic
    /// rectangle close button with a crisp rounded top-right corner.
    border_on_top: bool,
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
        type Built = (IDCompositionTarget, IDCompositionVisual2, IDCompositionRectangleClip, RingVisual, IDCompositionVisual2, IDCompositionRectangleClip);
        let make = || -> windows::core::Result<Built> {
            let target = unsafe { dev.dcomp.CreateTargetForHwnd(host, true) }?;
            let (root, outer_clip) = (unsafe { dev.dcomp.CreateVisual() }?, unsafe { dev.dcomp.CreateRectangleClip() }?);
            let ring = RingVisual::new(dev).ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            let (caption_root, inner_clip) = (unsafe { dev.dcomp.CreateVisual() }?, unsafe { dev.dcomp.CreateRectangleClip() }?);
            unsafe {
                root.SetClip(&outer_clip)?;
                root.AddVisual(ring.visual(), false, None)?;
                caption_root.SetClip(&inner_clip)?;
                root.AddVisual(&caption_root, true, ring.visual())?;
                target.SetRoot(&root)?;
            }
            Ok((target, root, outer_clip, ring, caption_root, inner_clip))
        };
        match make() {
            Ok((_target, root, outer_clip, ring, caption_root, inner_clip)) => Some(Host {
                hwnd, _target, root, outer_clip, ring, caption_root, inner_clip,
                title: None, buttons: None, glass_strip: None, pad: 0, halo: 0, edge: 0, outer_radius: 0.0, inner_radius: 0.0,
                center_top: false, border_on_top: false, has_border: false, rect: Rect::default(), visible: false,
            }),
            Err(_) => { unsafe { DestroyWindow(hwnd) }; None }
        }
    }

    fn set_border_on_top(&mut self, on_top: bool) {
        if on_top == self.border_on_top { return; }
        unsafe {
            let _ = self.root.RemoveVisual(&self.caption_root);
            let _ = self.root.AddVisual(&self.caption_root, !on_top, self.ring.visual());
        }
        self.border_on_top = on_top;
    }

    fn update_clips(&self, w: i32, h: i32) {
        // When a soft outer halo (Glow/Shadow/Glass) is active, let the halo fade naturally inside [0..w, 0..h].
        apply_clip(&self.outer_clip, 0.0, 0.0, w as f32, h as f32, if self.halo > 0 { 0.0 } else { self.outer_radius });
        let (e, hl) = (self.edge as f32, self.halo as f32);
        let (r, b) = ((w as f32 - e).max(e), (h as f32 - e).max(0.0));
        if self.center_top {
            apply_clip(&self.inner_clip, e, hl, r, b.max(hl), if self.halo > 0 { self.outer_radius } else { 0.0 });
        } else {
            // In border-on-top mode, ring masks the inner corner with its own anti-aliased curve (zero seam).
            apply_clip(&self.inner_clip, e, e, r, b.max(e), if self.border_on_top { 0.0 } else { self.inner_radius });
        }
    }

    fn effective_geo(&self, g: Geo, host_top: i32) -> Geo {
        if !self.center_top { return g; }
        let top = host_top + self.halo;
        Geo { bar: Rect { top, ..g.bar }, buttons: Rect { top, ..g.buttons }, ..g }
    }

    /// Full update: positions the single host window with uniform `total_pad` on all 4 sides and updates ring + caption.
    pub fn place(&mut self, dev: &mut Devices, input: &DecorInput, border: Option<Look>, title_look: Option<Look>, cap_geo: Option<Geo>) -> bool {
        let pad = border.map_or(0, |l| l.total_pad());
        let r = Rect {
            left: input.frame.left - pad,
            top: input.frame.top - pad,
            right: input.frame.right + pad,
            bottom: input.frame.bottom + pad,
        };
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 { return false; }
        if r != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            self.rect = r;
        }
        self.pad = pad;

        let (mut ok, mut on_top) = (true, false);
        match border {
            Some(look) => {
                (self.has_border, self.halo, self.edge, self.outer_radius, self.inner_radius) =
                    (true, look.halo, look.total_edge(), look.outer_radius, look.inner_radius);
                on_top = input.caption.button_layout == ButtonLayout::Native;
                self.center_top = input.caption.button_layout == ButtonLayout::Centered
                    && !input.caption.mica_titlebar
                    && !input.true_glass
                    && look.effect == crate::config::Effect::Solid
                    && (look.argb & 0x00FF_FFFF) == (input.colors.bg & 0x00FF_FFFF);
                if !self.ring.update(dev, w, h, look) { ok = false; }
            }
            None => {
                (self.has_border, self.halo, self.edge, self.outer_radius, self.inner_radius, self.center_top) = (false, 0, 0, 0.0, 0.0, false);
                self.ring.hide();
            }
        }
        self.set_border_on_top(on_top);
        self.update_clips(w, h);

        match cap_geo {
            Some(raw_g) => {
                let g = self.effective_geo(raw_g, r.top);
                if self.title.is_none() {
                    if let Some(t) = TitleVisual::new(dev) {
                        if unsafe { self.caption_root.AddVisual(t.visual(), false, None) }.is_ok() {
                            self.title = Some(t);
                        }
                    }
                }
                if self.buttons.is_none() {
                    if let Some(b) = ButtonsVisual::new(dev) {
                        let res = match self.title.as_ref() {
                            Some(t) => unsafe { self.caption_root.AddVisual(b.visual(), true, t.visual()) },
                            None => unsafe { self.caption_root.AddVisual(b.visual(), false, None) },
                        };
                        if res.is_ok() {
                            self.buttons = Some(b);
                        }
                    }
                }
                if input.true_glass {
                    if self.glass_strip.is_none() { self.glass_strip = GlassStrip::new(); }
                    if let Some(gs) = self.glass_strip.as_mut() {
                        gs.place(input.hwnd, g.bar, self.inner_radius.round() as i32, input.scale, input.zoomed);
                    }
                } else {
                    self.glass_strip = None;
                }
                if let Some(t) = self.title.as_mut() {
                    let tg = input.true_glass && self.glass_strip.is_some();
                    let mica = !tg && input.caption.mica_titlebar && dev.mica().is_some();
                    let bar_bg = BarBgKey::from_look(title_look.as_ref(), input.colors.bg, input.focused, input.colors.dark, mica || tg);
                    let spec = TitleSpec { bar: g.bar, title_w: g.title().width(), text: input.title, icon: input.icon, focused: input.focused, colors: input.colors, scale: input.scale, bar_bg, mica, true_glass: tg };
                    if !t.update(dev, (g.bar.left - r.left) as f32, (g.bar.top - r.top) as f32, &spec) { ok = false; }
                } else { ok = false; }
                if let Some(b) = self.buttons.as_mut() {
                    b.update(input.hwnd, r.left, r.top, g, input.focused, input.colors, input.scale, input.zoomed, input.disabled, input.caption);
                } else { ok = false; }
            }
            None => {
                self.glass_strip = None;
                if let Some(b) = self.buttons.take() { let _ = unsafe { self.caption_root.RemoveVisual(b.visual()) }; }
                if let Some(t) = self.title.take() { let _ = unsafe { self.caption_root.RemoveVisual(t.visual()) }; }
            }
        }
        ok
    }

    /// Zero-paint resize fast path: moves the single host window and updates clips, 9-slice, title, and buttons atomically.
    pub fn fast_move(&mut self, frame: Rect, cap_geo: Option<Geo>) -> bool {
        if cap_geo.is_some() != self.title.is_some() { return false; }
        let r = Rect { left: frame.left - self.pad, top: frame.top - self.pad, right: frame.right + self.pad, bottom: frame.bottom + self.pad };
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 { return false; }
        if let Some(raw_g) = cap_geo {
            let g = self.effective_geo(raw_g, r.top);
            let (Some(t), Some(b)) = (self.title.as_mut(), self.buttons.as_mut()) else { return false };
            if !t.fast_layout((g.bar.left - r.left) as f32, (g.bar.top - r.top) as f32, g.bar, g.title().width()) { return false; }
            if !b.fast_move(r.left, r.top, g) { return false; }
            if let Some(gs) = self.glass_strip.as_mut() { gs.fast_move(g.bar); }
        }
        if r != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
            self.rect = r;
        }
        self.update_clips(w, h);
        if self.has_border { self.ring.layout(w, h); }
        true
    }

    /// Stacks `glass_strip` (if any) above `below`, then this host above that, then the invisible button catcher on top.
    pub fn stack_above(&mut self, below: HWND) {
        let base = self.glass_strip.as_mut().map_or(below, |gs| gs.stack_above(below));
        unsafe {
            let prev = GetWindow(base, GW_HWNDPREV);
            if prev != self.hwnd || !self.visible {
                let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                if prev == self.hwnd { flags |= SWP_NOZORDER; }
                SetWindowPos(self.hwnd, if prev.is_null() { HWND_TOP } else { prev }, 0, 0, 0, 0, flags);
                self.visible = true;
            }
        }
        if let Some(b) = self.buttons.as_mut() { b.stack_above(self.hwnd); }
    }
}

impl Drop for Host {
    fn drop(&mut self) { unsafe { DestroyWindow(self.hwnd) }; }
}
