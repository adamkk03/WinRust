//! Draws the border ring into a DirectComposition surface's Direct2D device context: the outer rounded rectangle
//! minus the inner one, the same shape `look` describes for the layered engine, but on a GPU-composed surface so a
//! resize costs no CPU repaint of unchanged content.
//!
//! `IDCompositionSurface::BeginDraw` may hand back a context whose origin is offset into a shared atlas texture, so
//! every coordinate is shifted by `(ox, oy)` and the context is clipped to the surface's own rectangle.

use crate::look::Look;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_COMBINE_MODE_EXCLUDE, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1Factory,
};

fn color(argb: u32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((argb >> shift) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: c(24) }
}

/// Clears the surface and fills the ring of a `w` x `h` border at origin `(ox, oy)` in the device context's space.
/// Returns false if any Direct2D step failed.
pub fn draw(dc: &ID2D1DeviceContext, ox: f32, oy: f32, w: f32, h: f32, l: &Look) -> bool {
    render(dc, ox, oy, w, h, l).is_ok()
}

fn render(dc: &ID2D1DeviceContext, ox: f32, oy: f32, w: f32, h: f32, l: &Look) -> windows::core::Result<()> {
    let factory: ID2D1Factory = unsafe { dc.GetFactory() }?;
    let rounded = |left: f32, top: f32, right: f32, bottom: f32, r: f32| D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: ox + left, top: oy + top, right: ox + right, bottom: oy + bottom },
        radiusX: r,
        radiusY: r,
    };
    let e = (l.pad + l.overlap) as f32;
    // IMPORTANT: the context from IDCompositionSurface::BeginDraw is ALREADY in a drawing state. Do NOT call D2D
    // BeginDraw/EndDraw on it (that returns D2DERR_WRONG_STATE and the whole ring fails to appear). Draw straight on
    // the context; the surface's EndDraw (in window.rs) finishes the batch.
    unsafe {
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(Some(&color(0))); // transparent; the ring is the only opaque content
        let brush = dc.CreateSolidColorBrush(&color(l.argb), None)?;
        let outer = factory.CreateRoundedRectangleGeometry(&rounded(0.0, 0.0, w, h, l.outer_radius))?;
        let inner = factory.CreateRoundedRectangleGeometry(&rounded(e, e, w - e, h - e, l.inner_radius))?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        outer.CombineWithGeometry(&inner, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        dc.FillGeometry(&path, &brush, None);
    }
    Ok(())
}
