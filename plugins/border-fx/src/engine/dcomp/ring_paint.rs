//! Direct2D 9-slice asset painter for M4 border effects (`Solid`, `Gradient`, `Glow`, `Shadow`, `Glass`, `Pulse`,
//! `Rainbow`). Paints 4 cached `c x c` corner surfaces and 4 directional edge strips (`(strip + 2) x e` or
//! `e x (strip + 2)`) from ONE unified ring-geometry routine so corners and edges meet with zero pixel seams.

use super::text;
use crate::config::Effect;
use crate::look::Look;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_COMBINE_MODE_EXCLUDE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_ROUNDED_RECT, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, ID2D1Brush, ID2D1DeviceContext, ID2D1Factory,
    ID2D1PathGeometry, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionDesktopDevice, IDCompositionSurface};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::core::Interface;
use windows_numerics::Vector2;
use windows_sys::Win32::Foundation::{POINT, RECT};

/// Edge strip interior length for multi-colour gradients (64 px interpolated smoothly on GPU) vs uniform edges (4 px).
pub const GRAD_STRIP: i32 = 64;
pub const UNIFORM_STRIP: i32 = 4;

/// Which colour(s) fill one tile: solid RGB (corners & uniform edges) or 1D linear gradient (multi-colour edges).
#[derive(Clone, Copy)]
enum Fill {
    Solid(u32),
    Horiz(u32, u32, f32, f32),
    Vert(u32, u32, f32, f32),
}

/// Paints all 4 corners `[TL, TR, BL, BR]` and 4 edge strips `[Top, Bottom, Left, Right]` for `l`.
pub fn build(dcomp: &IDCompositionDesktopDevice, l: &Look, c: i32, e: i32) -> Option<([IDCompositionSurface; 4], [IDCompositionSurface; 4], i32)> {
    let cs = l.corners;
    let strip = if l.uniform_color() { UNIFORM_STRIP } else { GRAD_STRIP };
    let pad_s = strip + 2; // 1 px clamp pad on each end prevents bilinear edge-texel bleed

    // 4 corners cropped from a (2c x 2c) ring
    let mut corners = Vec::with_capacity(4);
    for (q, (qx, qy)) in [(0, 0), (c, 0), (0, c), (c, c)].into_iter().enumerate() {
        let bias = if q >= 2 { 1.0 } else { 0.65 };
        let spec = if q == 0 { 0.48 } else if q == 3 { 0.18 } else { 0.30 };
        corners.push(paint_surf(dcomp, c, c, |dc, ox, oy| {
            render_ring(dc, ox, oy, c as f32, c as f32, ox - qx as f32, oy - qy as f32, 2.0 * c as f32, 2.0 * c as f32, l, Fill::Solid(cs[q]), bias, spec)
        })?);
    }
    let [tl, tr, bl, br]: [IDCompositionSurface; 4] = corners.try_into().ok()?;

    // 4 edge strips cropped from straight middle bands of a matching ring (exact corner match at x=1 / y=1)
    let (fw, fh) = ((2 * c + strip) as f32, 2.0 * c as f32);
    let top = paint_surf(dcomp, pad_s, e, |dc, ox, oy| {
        let fill = if strip == UNIFORM_STRIP { Fill::Solid(cs[0]) } else { Fill::Horiz(cs[0], cs[1], ox + 1.0, ox + 1.0 + strip as f32) };
        render_ring(dc, ox, oy, pad_s as f32, e as f32, ox - (c - 1) as f32, oy, fw, fh, l, fill, 0.55, 0.46)
    })?;
    let bot = paint_surf(dcomp, pad_s, e, |dc, ox, oy| {
        let fill = if strip == UNIFORM_STRIP { Fill::Solid(cs[2]) } else { Fill::Horiz(cs[2], cs[3], ox + 1.0, ox + 1.0 + strip as f32) };
        render_ring(dc, ox, oy, pad_s as f32, e as f32, ox - (c - 1) as f32, oy - (2 * c - e) as f32, fw, fh, l, fill, 1.0, 0.18)
    })?;
    let (vw, vh) = (2.0 * c as f32, (2 * c + strip) as f32);
    let left = paint_surf(dcomp, e, pad_s, |dc, ox, oy| {
        let fill = if strip == UNIFORM_STRIP { Fill::Solid(cs[0]) } else { Fill::Vert(cs[0], cs[2], oy + 1.0, oy + 1.0 + strip as f32) };
        render_ring(dc, ox, oy, e as f32, pad_s as f32, ox, oy - (c - 1) as f32, vw, vh, l, fill, 0.78, 0.36)
    })?;
    let right = paint_surf(dcomp, e, pad_s, |dc, ox, oy| {
        let fill = if strip == UNIFORM_STRIP { Fill::Solid(cs[1]) } else { Fill::Vert(cs[1], cs[3], oy + 1.0, oy + 1.0 + strip as f32) };
        render_ring(dc, ox, oy, e as f32, pad_s as f32, ox - (2 * c - e) as f32, oy - (c - 1) as f32, vw, vh, l, fill, 0.78, 0.22)
    })?;

    Some(([tl, tr, bl, br], [top, bot, left, right], strip))
}

fn paint_surf(
    dcomp: &IDCompositionDesktopDevice,
    w: i32,
    h: i32,
    draw: impl FnOnce(&ID2D1DeviceContext, f32, f32) -> windows::core::Result<()>,
) -> Option<IDCompositionSurface> {
    let make = || -> windows::core::Result<IDCompositionSurface> {
        let surf = unsafe {
            dcomp.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
        }?;
        let update = RECT { left: 0, top: 0, right: w, bottom: h };
        let mut off = POINT { x: 0, y: 0 };
        let dc: ID2D1DeviceContext =
            unsafe { surf.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }?;
        let res = draw(&dc, off.x as f32, off.y as f32);
        unsafe { surf.EndDraw() }?;
        res?;
        Ok(surf)
    };
    make().ok()
}

fn argb_alpha(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |s: u32| ((rgb >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: a.clamp(0.0, 1.0) }
}

fn make_brush(dc: &ID2D1DeviceContext, fill: Fill, alpha: f32) -> windows::core::Result<ID2D1Brush> {
    let rt: &ID2D1RenderTarget = dc;
    match fill {
        Fill::Solid(rgb) => unsafe { dc.CreateSolidColorBrush(&argb_alpha(rgb, alpha), None) }?.cast(),
        Fill::Horiz(c0, c1, x0, x1) => {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: argb_alpha(c0, alpha) },
                D2D1_GRADIENT_STOP { position: 1.0, color: argb_alpha(c1, alpha) },
            ];
            let coll = unsafe { rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: x0, Y: 0.0 },
                endPoint: Vector2 { X: x1, Y: 0.0 },
            };
            unsafe { rt.CreateLinearGradientBrush(&props, None, &coll) }?.cast()
        }
        Fill::Vert(c0, c1, y0, y1) => {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: argb_alpha(c0, alpha) },
                D2D1_GRADIENT_STOP { position: 1.0, color: argb_alpha(c1, alpha) },
            ];
            let coll = unsafe { rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: 0.0, Y: y0 },
                endPoint: Vector2 { X: 0.0, Y: y1 },
            };
            unsafe { rt.CreateLinearGradientBrush(&props, None, &coll) }?.cast()
        }
    }
}

fn ring_path(factory: &ID2D1Factory, outer: &D2D1_ROUNDED_RECT, inner: &D2D1_ROUNDED_RECT) -> windows::core::Result<ID2D1PathGeometry> {
    unsafe {
        let og = factory.CreateRoundedRectangleGeometry(outer)?;
        let ig = factory.CreateRoundedRectangleGeometry(inner)?;
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        og.CombineWithGeometry(&ig, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink)?;
        sink.Close()?;
        Ok(path)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_ring(
    dc: &ID2D1DeviceContext,
    ox: f32,
    oy: f32,
    sw: f32,
    sh: f32,
    bx: f32,
    by: f32,
    fw: f32,
    fh: f32,
    l: &Look,
    fill: Fill,
    shadow_bias: f32,
    spec_alpha: f32,
) -> windows::core::Result<()> {
    let factory: ID2D1Factory = unsafe { dc.GetFactory() }?;
    let halo = l.halo as f32;
    let e = l.total_edge() as f32;
    let rr = |inset: f32, r: f32| D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: bx + inset, top: by + inset, right: bx + fw - inset, bottom: by + fh - inset },
        radiusX: r.max(0.0),
        radiusY: r.max(0.0),
    };
    let inner = rr(e, l.inner_radius);
    let core_outer = rr(halo, l.outer_radius);
    let clip = D2D_RECT_F { left: ox, top: oy, right: ox + sw, bottom: oy + sh };

    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(Some(&text::color(0)));
    }

    // 1. Soft outer halo shells: ambient dark elevation shadow for Glass & Shadow; coloured bloom for Glow & Pulse.
    if halo > 0.0 {
        let steps = if l.effect == Effect::Glass { 8 } else { 10 };
        for s in 0..steps {
            let t = (s as f32 + 0.5) / steps as f32;
            let exp = halo * (1.0 - t);
            let shell_outer = rr(halo - exp, l.outer_radius + exp);
            let path = ring_path(&factory, &shell_outer, &inner)?;
            let (sfill, alpha) = match l.effect {
                Effect::Shadow => (Fill::Solid(0x000000), (-(2.9 * (1.0 - t)).powi(2)).exp() * l.strength * 0.12 * shadow_bias),
                Effect::Glass => (Fill::Solid(0x000000), (-(3.1 * (1.0 - t)).powi(2)).exp() * l.strength * 0.095 * shadow_bias),
                _ => (fill, (-(2.4 * (1.0 - t)).powi(2)).exp() * l.strength * 0.14),
            };
            let br = make_brush(dc, sfill, alpha)?;
            unsafe { dc.FillGeometry(&path, &br, None) };
        }
    }

    // 2. Crisp core border ring (for Glass: semi-translucent neutral frost matching title bar's overlay opacity!).
    let light_bg = ((l.corners[0] >> 16) & 255) + ((l.corners[0] >> 8) & 255) + (l.corners[0] & 255) > 384;
    let core_alpha = if l.effect == Effect::Glass {
        if light_bg { (0.52 + 0.16 * l.strength).min(0.74) } else { (0.44 + 0.16 * l.strength).min(0.66) }
    } else {
        1.0
    };
    let core_path = ring_path(&factory, &core_outer, &inner)?;
    let core_br = make_brush(dc, fill, core_alpha)?;
    unsafe { dc.FillGeometry(&core_path, &core_br, None) };

    // 3. Modern Liquid Glass directional 1 px specular rim + outer definition hairline (zero whiteout on light mode!).
    if l.effect == Effect::Glass {
        let outer_hair = rr(halo + 0.5, (l.outer_radius - 0.5).max(0.0));
        let spec_rim = rr(halo + 1.25, (l.outer_radius - 1.25).max(0.0));
        // Subtle dark outer edge definition prevents light-mode glass from washing out against bright wallpapers.
        let def_a = if light_bg { 0.18 } else { 0.38 };
        if let Ok(br) = unsafe { dc.CreateSolidColorBrush(&argb_alpha(0x000000, def_a), None) } {
            unsafe { dc.DrawRoundedRectangle(&outer_hair, &br, 1.0, None) };
        }
        // Directional top-left bright specular catch fading cleanly toward bottom-right (Apple Tahoe / VisionOS style).
        let spec_mul = if light_bg { 1.35 } else { 0.85 };
        if let Ok(br) = unsafe { dc.CreateSolidColorBrush(&argb_alpha(0xFFFFFF, (spec_alpha * spec_mul * l.strength).min(0.82)), None) } {
            unsafe { dc.DrawRoundedRectangle(&spec_rim, &br, 1.0, None) };
        }
    } else if matches!(l.effect, Effect::Glow | Effect::Pulse) {
        let rim = rr(halo + 0.5, (l.outer_radius - 0.5).max(0.0));
        if let Ok(br) = unsafe { dc.CreateSolidColorBrush(&argb_alpha(0xFFFFFF, 0.26 * l.strength), None) } {
            unsafe { dc.DrawRoundedRectangle(&rim, &br, 0.8, None) };
        }
    }

    unsafe { dc.PopAxisAlignedClip() };
    Ok(())
}
