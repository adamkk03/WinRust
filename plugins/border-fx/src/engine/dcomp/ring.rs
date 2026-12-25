//! 9-slice GPU border ring for DirectComposition: 4 tiny cached corner surfaces (`c x c` px) plus 4 directional edge
//! strips (`(strip + 2) x e` / `e x (strip + 2)`), shared across every window on the desktop.
//!
//! Resizing ANY window does ZERO `BeginDraw`, ZERO D2D geometry work, and ZERO VRAM reallocation for EVERY M4 effect
//! (`Solid`, `Gradient`, `Aurora`, `Glow`, `Shadow`, `Glass`, `Pulse`, `Rainbow`) — only 8 GPU transforms + `Commit()`.

use super::device::Devices;
use super::ring_paint;
use crate::config::Effect;
use crate::look::Look;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    IDCompositionDesktopDevice, IDCompositionSurface, IDCompositionVisual2,
};
use windows_numerics::Matrix3x2;

/// Hashable cache key for 9-slice ring assets per resolved `Look`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct RingKey {
    pad: i32,
    halo: i32,
    overlap: i32,
    outer_q: u32,
    inner_q: u32,
    corners: [u32; 4],
    effect: u8,
    strength_q: u16,
}

impl From<&Look> for RingKey {
    fn from(l: &Look) -> RingKey {
        RingKey {
            pad: l.pad,
            halo: l.halo,
            overlap: l.overlap,
            outer_q: (l.outer_radius * 100.0).round() as u32,
            inner_q: (l.inner_radius * 100.0).round() as u32,
            corners: l.corners,
            effect: match l.effect {
                Effect::Solid => 0, Effect::Gradient => 1, Effect::Glow => 2, Effect::Shadow => 3,
                Effect::Glass => 4, Effect::Pulse => 5, Effect::Rainbow => 6,
            },
            strength_q: (l.strength * 100.0).round() as u16,
        }
    }
}

/// Cached GPU surfaces for one `Look`: 4 corners `[TL, TR, BL, BR]` + 4 edge strips `[Top, Bottom, Left, Right]`.
#[derive(Clone)]
pub struct RingAssets {
    pub corners: [IDCompositionSurface; 4],
    pub edges: [IDCompositionSurface; 4],
    pub c: i32,
    pub e: i32,
    pub strip: i32,
}

/// Corner tile side length `c`: holds outer halo + outer arc + inner arc + 1 px AA margin so corners join edges seamlessly.
pub fn corner_size(l: &Look) -> i32 {
    let e = l.total_edge().max(1);
    let outer = l.halo + l.outer_radius.ceil() as i32 + 1;
    let inner = l.inner_radius.ceil() as i32 + e + 1;
    outer.max(inner).max(e).max(1)
}

/// Pure 9-slice geometry for padded host `(w, h)`, corner size `c`, and ring thickness `e`.
fn slice_dims(w: i32, h: i32, c: i32, e: i32) -> (i32, i32, i32, i32, i32, i32) {
    let cw = c.min(w / 2).max(0);
    let ch = c.min(h / 2).max(0);
    let ew = e.min(w).max(0);
    let eh = e.min(h).max(0);
    let mid_w = (w - 2 * cw).max(0);
    let mid_h = (h - 2 * ch).max(0);
    (cw, ch, ew, eh, mid_w, mid_h)
}

/// Builds the 4 corner + 4 edge surfaces for `l` once (cached in `Devices`).
pub fn build_assets(dcomp: &IDCompositionDesktopDevice, l: &Look) -> Option<RingAssets> {
    let e = l.total_edge().max(1);
    let c = corner_size(l);
    let (corners, edges, strip) = ring_paint::build(dcomp, l, c, e)?;
    Some(RingAssets { corners, edges, c, e, strip })
}

/// The 8-child 9-slice visual subtree owned by a `Host`.
pub struct RingVisual {
    root: IDCompositionVisual2,
    corners: [IDCompositionVisual2; 4],
    edges: [IDCompositionVisual2; 4],
    look: Option<Look>,
    c: i32,
    e: i32,
    strip: i32,
    visible: bool,
}

impl RingVisual {
    pub fn new(dev: &Devices) -> Option<RingVisual> {
        let make = || -> windows::core::Result<RingVisual> {
            let root = unsafe { dev.dcomp.CreateVisual() }?;
            let make_child = |linear: bool| -> windows::core::Result<IDCompositionVisual2> {
                let v = unsafe { dev.dcomp.CreateVisual() }?;
                let mode = if linear {
                    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR
                } else {
                    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                };
                unsafe {
                    v.SetBitmapInterpolationMode(mode)?;
                    root.AddVisual(&v, false, None)?;
                }
                Ok(v)
            };
            let corners = [make_child(false)?, make_child(false)?, make_child(false)?, make_child(false)?];
            let edges = [make_child(true)?, make_child(true)?, make_child(true)?, make_child(true)?];
            Ok(RingVisual { root, corners, edges, look: None, c: 0, e: 0, strip: 4, visible: false })
        };
        make().ok()
    }

    pub fn visual(&self) -> &IDCompositionVisual2 {
        &self.root
    }

    /// Binds cached 9-slice assets when `look` changes, then lays out the 8 GPU visuals for `(w, h)`.
    pub fn update(&mut self, dev: &mut Devices, w: i32, h: i32, look: Look) -> bool {
        if self.look != Some(look) {
            let Some(assets) = dev.ring_assets(look) else { return false };
            for i in 0..4 {
                if unsafe { self.corners[i].SetContent(&assets.corners[i]) }.is_err() { return false; }
                if unsafe { self.edges[i].SetContent(&assets.edges[i]) }.is_err() { return false; }
            }
            (self.c, self.e, self.strip, self.look) = (assets.c, assets.e, assets.strip, Some(look));
        }
        self.visible = true;
        self.layout(w, h);
        true
    }

    /// Pure GPU reposition/resize of the 9-slice ring (zero `BeginDraw`, zero allocations).
    pub fn layout(&self, w: i32, h: i32) {
        if !self.visible || self.c <= 0 {
            return;
        }
        let (cw, ch, ew, eh, mid_w, mid_h) = slice_dims(w, h, self.c, self.e);
        let (c, e, s) = (self.c as f32, self.e as f32, self.strip as f32);
        let (wf, hf, cwf, chf) = (w as f32, h as f32, cw as f32, ch as f32);
        let clip_all = D2D_RECT_F { left: 0.0, top: 0.0, right: wf, bottom: hf };
        unsafe {
            let _ = self.root.SetClip2(&clip_all);
            place_corner(&self.corners[0], 0.0, 0.0, D2D_RECT_F { left: 0.0, top: 0.0, right: cwf, bottom: chf });
            place_corner(&self.corners[1], wf - c, 0.0, D2D_RECT_F { left: c - cwf, top: 0.0, right: c, bottom: chf });
            place_corner(&self.corners[2], 0.0, hf - c, D2D_RECT_F { left: 0.0, top: c - chf, right: cwf, bottom: c });
            place_corner(&self.corners[3], wf - c, hf - c, D2D_RECT_F { left: c - cwf, top: c - chf, right: c, bottom: c });
            place_horiz(&self.edges[0], cwf, 0.0, mid_w as f32, eh as f32, s, e);
            place_horiz(&self.edges[1], cwf, hf - eh as f32, mid_w as f32, eh as f32, s, e);
            place_vert(&self.edges[2], 0.0, chf, ew as f32, mid_h as f32, s, e);
            place_vert(&self.edges[3], wf - ew as f32, chf, ew as f32, mid_h as f32, s, e);
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            let empty = D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
            let _ = unsafe { self.root.SetClip2(&empty) };
            self.visible = false;
        }
    }
}

unsafe fn place_corner(v: &IDCompositionVisual2, x: f32, y: f32, clip: D2D_RECT_F) {
    unsafe {
        let _ = v.SetOffsetX2(x);
        let _ = v.SetOffsetY2(y);
        let _ = v.SetClip2(&clip);
    }
}

/// Scales a `(strip + 2) x e` horizontal strip so interior texels `[1 .. strip + 1]` stretch cleanly across `0..w`.
unsafe fn place_horiz(v: &IDCompositionVisual2, x: f32, y: f32, w: f32, h: f32, strip: f32, e: f32) {
    unsafe {
        let _ = v.SetOffsetX2(x);
        let _ = v.SetOffsetY2(y);
        if w <= 0.0 || h <= 0.0 {
            let _ = v.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 });
            return;
        }
        let sx = w / strip;
        let sy = h / e;
        let mat = Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: -sx, M32: 0.0 };
        let clip = D2D_RECT_F { left: 1.0, top: 0.0, right: strip + 1.0, bottom: e };
        let _ = v.SetTransform2(&mat);
        let _ = v.SetClip2(&clip);
    }
}

/// Scales an `e x (strip + 2)` vertical strip so interior texels `[1 .. strip + 1]` stretch cleanly across `0..h`.
unsafe fn place_vert(v: &IDCompositionVisual2, x: f32, y: f32, w: f32, h: f32, strip: f32, e: f32) {
    unsafe {
        let _ = v.SetOffsetX2(x);
        let _ = v.SetOffsetY2(y);
        if w <= 0.0 || h <= 0.0 {
            let _ = v.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 });
            return;
        }
        let sx = w / e;
        let sy = h / strip;
        let mat = Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: 0.0, M32: -sy };
        let clip = D2D_RECT_F { left: 0.0, top: 1.0, right: e, bottom: strip + 1.0 };
        let _ = v.SetTransform2(&mat);
        let _ = v.SetClip2(&clip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_look(pad: i32, halo: i32, outer: f32, inner: f32) -> Look {
        Look {
            pad, halo, overlap: 1, outer_radius: outer, inner_radius: inner,
            argb: 0xFF161618, corners: [0x161618; 4], effect: Effect::Solid, strength: 0.8,
        }
    }

    #[test]
    fn corner_size_covers_outer_halo_and_inner_arcs() {
        assert_eq!(corner_size(&mk_look(2, 0, 8.0, 0.0)), 9);
        assert_eq!(corner_size(&mk_look(2, 0, 10.0, 7.0)), 11);
        assert_eq!(corner_size(&mk_look(2, 0, 0.0, 0.0)), 4);
        assert_eq!(corner_size(&mk_look(2, 14, 10.0, 7.0)), 25);
    }

    #[test]
    fn slice_dims_clamps_gracefully_on_tiny_windows() {
        assert_eq!(slice_dims(800, 600, 10, 3), (10, 10, 3, 3, 780, 580));
        assert_eq!(slice_dims(12, 8, 10, 3), (6, 4, 3, 3, 0, 0));
    }
}
