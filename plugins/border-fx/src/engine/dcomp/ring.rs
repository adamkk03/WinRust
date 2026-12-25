//! 9-slice GPU border ring for DirectComposition: 4 tiny corner surfaces (`c x c` px, drawn once per `Look` and shared
//! across every window on the desktop) plus 4 straight edge bars (a single shared 4x4 solid surface scaled on the GPU).
//!
//! Resizing ANY window does ZERO `BeginDraw`, ZERO D2D geometry work, and ZERO VRAM reallocation — only 8 GPU offsets/
//! transforms before `Commit()`. Total border VRAM across the entire desktop drops from ~9 MB per window to ~4 KB.

use super::device::{Devices, SOLID_TEX};
use super::text;
use crate::look::Look;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_COMBINE_MODE_EXCLUDE, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory,
};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, IDCompositionDesktopDevice, IDCompositionSurface,
    IDCompositionVisual2,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_numerics::Matrix3x2;
use windows_sys::Win32::Foundation::{POINT, RECT};

/// Hashable key for caching 9-slice ring assets per resolved `Look`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct RingKey {
    pad: i32,
    overlap: i32,
    outer_q: u32,
    inner_q: u32,
    argb: u32,
}

impl From<&Look> for RingKey {
    fn from(l: &Look) -> RingKey {
        RingKey {
            pad: l.pad,
            overlap: l.overlap,
            outer_q: (l.outer_radius * 100.0).round() as u32,
            inner_q: (l.inner_radius * 100.0).round() as u32,
            argb: l.argb,
        }
    }
}

/// Cached GPU surfaces for one `Look`: 4 corners `[TL, TR, BL, BR]` + 1 shared 4x4 solid edge tile.
#[derive(Clone)]
pub struct RingAssets {
    pub corners: [IDCompositionSurface; 4],
    pub solid: IDCompositionSurface,
    pub c: i32,
    pub e: i32,
}

/// Corner tile side length `c`: wide enough to hold both outer and inner arcs + 1 px AA margin so corners join the
/// straight edge bars seamlessly.
pub fn corner_size(l: &Look) -> i32 {
    let e = (l.pad + l.overlap).max(1);
    let outer = l.outer_radius.ceil() as i32 + 1;
    let inner = l.inner_radius.ceil() as i32 + e + 1;
    outer.max(inner).max(e).max(1)
}

/// Pure 9-slice geometry for padded host `(w, h)`, corner size `c`, and ring thickness `e`: returns `(cw, ch, ew, eh, mid_w, mid_h)`.
fn slice_dims(w: i32, h: i32, c: i32, e: i32) -> (i32, i32, i32, i32, i32, i32) {
    let cw = c.min(w / 2).max(0);
    let ch = c.min(h / 2).max(0);
    let ew = e.min(w).max(0);
    let eh = e.min(h).max(0);
    let mid_w = (w - 2 * cw).max(0);
    let mid_h = (h - 2 * ch).max(0);
    (cw, ch, ew, eh, mid_w, mid_h)
}

/// Draws the 4 `c x c` corner quadrants of a `(2c) x (2c)` rounded-rect ring once.
pub fn build_assets(dcomp: &IDCompositionDesktopDevice, solid: IDCompositionSurface, l: &Look) -> Option<RingAssets> {
    let e = (l.pad + l.overlap).max(1);
    let c = corner_size(l);
    let offsets = [(0, 0), (c, 0), (0, c), (c, c)];
    let mut built = Vec::with_capacity(4);
    for (qx, qy) in offsets {
        built.push(draw_corner(dcomp, c, qx, qy, l)?);
    }
    let [tl, tr, bl, br]: [IDCompositionSurface; 4] = built.try_into().ok()?;
    Some(RingAssets { corners: [tl, tr, bl, br], solid, c, e })
}

fn draw_corner(dcomp: &IDCompositionDesktopDevice, c: i32, qx: i32, qy: i32, l: &Look) -> Option<IDCompositionSurface> {
    let make = || -> windows::core::Result<IDCompositionSurface> {
        let surf = unsafe {
            dcomp.CreateSurface(c as u32, c as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
        }?;
        let update = RECT { left: 0, top: 0, right: c, bottom: c };
        let mut off = POINT { x: 0, y: 0 };
        let dc: ID2D1DeviceContext =
            unsafe { surf.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }?;
        let ok = render_quadrant(&dc, off.x as f32, off.y as f32, c as f32, qx as f32, qy as f32, l).is_ok();
        unsafe { surf.EndDraw() }?;
        if !ok {
            return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
        }
        Ok(surf)
    };
    make().ok()
}

fn render_quadrant(dc: &ID2D1DeviceContext, ox: f32, oy: f32, c: f32, qx: f32, qy: f32, l: &Look) -> windows::core::Result<()> {
    let factory: ID2D1Factory = unsafe { dc.GetFactory() }?;
    let full = 2.0 * c;
    let e = (l.pad + l.overlap) as f32;
    let bx = ox - qx;
    let by = oy - qy;
    let rounded = |left: f32, top: f32, right: f32, bottom: f32, r: f32| D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: bx + left, top: by + top, right: bx + right, bottom: by + bottom },
        radiusX: r,
        radiusY: r,
    };
    let clip = D2D_RECT_F { left: ox, top: oy, right: ox + c, bottom: oy + c };
    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(Some(&text::color(0)));
        let brush = dc.CreateSolidColorBrush(&text::color(l.argb), None)?;
        let outer = factory.CreateRoundedRectangleGeometry(&rounded(0.0, 0.0, full, full, l.outer_radius))?;
        let inner = factory.CreateRoundedRectangleGeometry(&rounded(e, e, full - e, full - e, l.inner_radius))?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        outer.CombineWithGeometry(&inner, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        dc.FillGeometry(&path, &brush, None);
        dc.PopAxisAlignedClip();
    }
    Ok(())
}

/// The 8-child 9-slice visual subtree owned by a `Host`.
pub struct RingVisual {
    root: IDCompositionVisual2,
    corners: [IDCompositionVisual2; 4],
    edges: [IDCompositionVisual2; 4],
    look: Option<Look>,
    c: i32,
    e: i32,
    visible: bool,
}

impl RingVisual {
    pub fn new(dev: &Devices) -> Option<RingVisual> {
        let make = || -> windows::core::Result<RingVisual> {
            let root = unsafe { dev.dcomp.CreateVisual() }?;
            let make_child = || -> windows::core::Result<IDCompositionVisual2> {
                let v = unsafe { dev.dcomp.CreateVisual() }?;
                unsafe {
                    v.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
                    root.AddVisual(&v, false, None)?;
                }
                Ok(v)
            };
            let corners = [make_child()?, make_child()?, make_child()?, make_child()?];
            let edges = [make_child()?, make_child()?, make_child()?, make_child()?];
            Ok(RingVisual { root, corners, edges, look: None, c: 0, e: 0, visible: false })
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
                if unsafe { self.corners[i].SetContent(&assets.corners[i]) }.is_err() {
                    return false;
                }
                if unsafe { self.edges[i].SetContent(&assets.solid) }.is_err() {
                    return false;
                }
            }
            self.c = assets.c;
            self.e = assets.e;
            self.look = Some(look);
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
        let c = self.c as f32;
        let (wf, hf, cwf, chf) = (w as f32, h as f32, cw as f32, ch as f32);
        let clip_all = D2D_RECT_F { left: 0.0, top: 0.0, right: wf, bottom: hf };
        unsafe {
            let _ = self.root.SetClip2(&clip_all);
            // TL, TR, BL, BR
            place_corner(&self.corners[0], 0.0, 0.0, D2D_RECT_F { left: 0.0, top: 0.0, right: cwf, bottom: chf });
            place_corner(&self.corners[1], wf - c, 0.0, D2D_RECT_F { left: c - cwf, top: 0.0, right: c, bottom: chf });
            place_corner(&self.corners[2], 0.0, hf - c, D2D_RECT_F { left: 0.0, top: c - chf, right: cwf, bottom: c });
            place_corner(&self.corners[3], wf - c, hf - c, D2D_RECT_F { left: c - cwf, top: c - chf, right: c, bottom: c });
            // Top, Bottom, Left, Right straight edge bars
            place_edge(&self.edges[0], cwf, 0.0, mid_w as f32, eh as f32);
            place_edge(&self.edges[1], cwf, hf - eh as f32, mid_w as f32, eh as f32);
            place_edge(&self.edges[2], 0.0, chf, ew as f32, mid_h as f32);
            place_edge(&self.edges[3], wf - ew as f32, chf, ew as f32, mid_h as f32);
        }
    }

    /// Hides the ring (maximized window or borders toggled off) in one GPU clip call, keeping visuals warm.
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

unsafe fn place_edge(v: &IDCompositionVisual2, x: f32, y: f32, w: f32, h: f32) {
    unsafe {
        let _ = v.SetOffsetX2(x);
        let _ = v.SetOffsetY2(y);
        if w <= 0.0 || h <= 0.0 {
            let empty = D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
            let _ = v.SetClip2(&empty);
        } else {
            let mat = Matrix3x2 {
                M11: w / SOLID_TEX as f32,
                M12: 0.0,
                M21: 0.0,
                M22: h / SOLID_TEX as f32,
                M31: 0.0,
                M32: 0.0,
            };
            let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: SOLID_TEX as f32, bottom: SOLID_TEX as f32 };
            let _ = v.SetTransform2(&mat);
            let _ = v.SetClip2(&clip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_size_covers_outer_and_inner_arcs() {
        let win10 = Look { pad: 2, overlap: 1, outer_radius: 8.0, inner_radius: 0.0, argb: 0xFF161618 };
        assert_eq!(corner_size(&win10), 9);
        let win11 = Look { pad: 2, overlap: 1, outer_radius: 10.0, inner_radius: 7.0, argb: 0xFF161618 };
        assert_eq!(corner_size(&win11), 11);
        let square = Look { pad: 2, overlap: 1, outer_radius: 0.0, inner_radius: 0.0, argb: 0xFF161618 };
        assert_eq!(corner_size(&square), 4);
    }

    #[test]
    fn slice_dims_clamps_gracefully_on_tiny_windows() {
        assert_eq!(slice_dims(800, 600, 10, 3), (10, 10, 3, 3, 780, 580));
        assert_eq!(slice_dims(12, 8, 10, 3), (6, 4, 3, 3, 0, 0));
    }
}
