//! Cached GPU title-bar background painter for M4 effects: renders a tiny clamp-padded `(BAR_W + 2) x BAR_H` surface
//! once per `(effect, bg, top_left, top_right, strength, focused)` and stretches it across any window's title bar on
//! the GPU with zero `BeginDraw` on resize.

use crate::config::Effect;
use crate::look::Look;
use crate::theme;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, ID2D1DeviceContext,
    ID2D1LinearGradientBrush, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectComposition::{IDCompositionDesktopDevice, IDCompositionSurface};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_numerics::Vector2;
use windows_sys::Win32::Foundation::{POINT, RECT};

/// Interior width & height of the shared styled title-bar surface (16 KB VRAM, bilinearly stretched on GPU).
pub const BAR_W: i32 = 128;
pub const BAR_H: i32 = 32;

/// Cache key for a styled title-bar background surface.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct BarBgKey {
    pub bg: u32,
    pub left: u32,
    pub right: u32,
    pub effect: u8,
    pub strength_q: u16,
    pub focused: bool,
    pub dark: bool,
    pub mica: bool,
}

impl BarBgKey {
    /// Returns `Some(key)` when `look` or `mica` needs a styled/translucent bar overlay, else `None` (solid 4x4 `bg`).
    pub fn from_look(look: Option<&Look>, bg: u32, focused: bool, dark: bool, mica: bool) -> Option<BarBgKey> {
        let Some(look) = look else {
            return mica.then_some(BarBgKey { bg, left: bg, right: bg, effect: 0, strength_q: 80, focused, dark, mica: true });
        };
        let (left, right) = (look.corners[0] & 0xFF_FFFF, look.corners[1] & 0xFF_FFFF);
        if !mica && look.effect == Effect::Solid && left == bg && right == bg {
            return None;
        }
        let effect = match look.effect {
            Effect::Solid => 0, Effect::Gradient => 1, Effect::Glow => 2, Effect::Shadow => 3,
            Effect::Glass => 4, Effect::Pulse => 5, Effect::Rainbow => 6,
        };
        Some(BarBgKey { bg, left, right, effect, strength_q: (look.strength * 100.0).round() as u16, focused, dark, mica })
    }
}

fn col(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let c = |s: u32| ((rgb >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: a.clamp(0.0, 1.0) }
}

fn lin_brush(dc: &ID2D1DeviceContext, p0: (f32, f32), p1: (f32, f32), stops: &[D2D1_GRADIENT_STOP]) -> windows::core::Result<ID2D1LinearGradientBrush> {
    let rt: &ID2D1RenderTarget = dc;
    let coll = unsafe { rt.CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }?;
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
        startPoint: Vector2 { X: p0.0, Y: p0.1 },
        endPoint: Vector2 { X: p1.0, Y: p1.1 },
    };
    unsafe { rt.CreateLinearGradientBrush(&props, None, &coll) }
}

/// Paints the clamp-padded `(BAR_W + 2) x BAR_H` styled title-bar surface for `k`.
pub fn build(dcomp: &IDCompositionDesktopDevice, k: BarBgKey) -> Option<IDCompositionSurface> {
    let (w, h) = (BAR_W + 2, BAR_H);
    let make = || -> windows::core::Result<IDCompositionSurface> {
        let surf = unsafe {
            dcomp.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
        }?;
        let update = RECT { left: 0, top: 0, right: w, bottom: h };
        let mut off = POINT { x: 0, y: 0 };
        let dc: ID2D1DeviceContext =
            unsafe { surf.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }?;
        let res = paint(&dc, off.x as f32, off.y as f32, w as f32, h as f32, k);
        unsafe { surf.EndDraw() }?;
        res?;
        Ok(surf)
    };
    make().ok()
}

fn paint(dc: &ID2D1DeviceContext, ox: f32, oy: f32, w: f32, h: f32, k: BarBgKey) -> windows::core::Result<()> {
    let st = (k.strength_q as f32 / 100.0).clamp(0.15, 1.0);
    let rect = D2D_RECT_F { left: ox, top: oy, right: ox + w, bottom: oy + h };
    // Keep title text effortlessly legible by blending the effect's top colours gracefully over the WinRust base `bg`.
    let tint = match k.effect {
        0 => if k.focused { 0.24 } else { 0.12 },                          // Solid (custom colour)
        1 => (if k.focused { 0.44 } else { 0.18 }) * st,                   // Gradient / Aurora
        2 | 5 => (if k.focused { 0.42 } else { 0.14 }) * st,               // Glow / Pulse
        3 => if k.focused { 0.08 } else { 0.04 },                          // Shadow (subtle elevated tone)
        4 => (if k.focused { 0.22 } else { 0.10 }) * st,                   // Modern Liquid Glass: clean neutral frost
        _ => (if k.focused { 0.36 } else { 0.14 }) * st,                   // Rainbow
    };
    let c0 = theme::mix(k.bg, k.left, tint);
    let c1 = theme::mix(k.bg, k.right, tint);

    // When Mica / True Glass sits underneath, match the border's exact frost opacity for one unified pane!
    let base_a = if !k.mica {
        1.0
    } else {
        match k.effect {
            4 => if k.dark {
                if k.focused { 0.48 } else { 0.68 }
            } else if k.focused { 0.62 } else { 0.78 },
            1 | 6 => if k.focused { 0.56 } else { 0.74 },
            2 | 5 => if k.focused { 0.58 } else { 0.76 },
            _ => if k.focused { 0.68 } else { 0.84 },
        }
    };

    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.Clear(Some(&col(0, 0.0)));
    }

    // 1. Horizontal base gradient (clamp-padded at x=1..129 so bilinear GPU stretching never bleeds at the edges).
    let horiz = lin_brush(
        dc,
        (ox + 1.0, oy),
        (ox + 1.0 + BAR_W as f32, oy),
        &[D2D1_GRADIENT_STOP { position: 0.0, color: col(c0, base_a) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(c1, base_a) }],
    )?;
    unsafe { dc.FillRectangle(&rect, &horiz) };

    // 2. Vertical depth / effect finish so the top bar merges naturally with the border above & client area below.
    let sheen = if k.dark { 0xFFFFFF } else { 0x000000 };
    let settle_mul = if k.mica { 0.35 } else { 1.0 };
    match k.effect {
        2 | 5 => {
            // Glow / Pulse: bright near top border, gently settling into base `bg` toward the menu/client area.
            let fade = lin_brush(
                dc, (ox, oy), (ox, oy + h),
                &[D2D1_GRADIENT_STOP { position: 0.0, color: col(k.bg, 0.0) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(k.bg, 0.68 * settle_mul) }],
            )?;
            unsafe { dc.FillRectangle(&rect, &fade) };
        }
        4 => {
            // Modern Liquid Glass (Tahoe / VisionOS / Fluent 2): smooth top luminance wash (NO 50% Vista stripe!)
            // + razor-sharp 1 px top specular highlight + hairline bottom separator.
            let wash = lin_brush(
                dc, (ox, oy), (ox, oy + h),
                &[
                    D2D1_GRADIENT_STOP { position: 0.0, color: col(0xFFFFFF, if k.dark { 0.12 * st } else { 0.42 * st }) },
                    D2D1_GRADIENT_STOP { position: 0.35, color: col(0xFFFFFF, if k.dark { 0.03 * st } else { 0.14 * st }) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: col(k.bg, 0.18 * settle_mul) },
                ],
            )?;
            unsafe { dc.FillRectangle(&rect, &wash) };
            // 1 px subtle bottom edge separator so glass title bar transitions crisply into the app body.
            let sep = D2D_RECT_F { left: ox, top: oy + h - 1.0, right: ox + w, bottom: oy + h };
            if let Ok(br) = unsafe { dc.CreateSolidColorBrush(&col(if k.dark { 0xFFFFFF } else { 0x000000 }, 0.09), None) } {
                unsafe { dc.FillRectangle(&sep, &br) };
            }
        }
        3 => {
            // Shadow: calm architectural top sheen + subtle bottom lift.
            let lift = lin_brush(
                dc, (ox, oy), (ox, oy + h),
                &[D2D1_GRADIENT_STOP { position: 0.0, color: col(sheen, 0.07) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(0x000000, 0.08) }],
            )?;
            unsafe { dc.FillRectangle(&rect, &lift) };
        }
        _ => {
            // Gradient / Aurora / Rainbow / Solid: soft vertical settle toward `bg` so the menu bar transition is seamless.
            let settle = lin_brush(
                dc, (ox, oy), (ox, oy + h),
                &[
                    D2D1_GRADIENT_STOP { position: 0.0, color: col(sheen, 0.07 * st) },
                    D2D1_GRADIENT_STOP { position: 0.35, color: col(k.bg, 0.0) },
                    D2D1_GRADIENT_STOP { position: 1.0, color: col(k.bg, 0.42 * settle_mul) },
                ],
            )?;
            unsafe { dc.FillRectangle(&rect, &settle) };
        }
    }
    Ok(())
}
