//! Direct2D + DirectWrite caption-button painter for a DirectComposition surface's `ID2D1DeviceContext`.
//!
//! Shares all colour, fill and glyph rules with `crate::buttons_paint`, differing only in drawing directly onto the
//! GPU surface at its atlas offset `(ox, oy)` instead of an off-screen DIB.

use super::text;
use crate::buttons::State;
use crate::buttons_paint::{self, CLOSE, GLYPH_FACE, MAC_DOTS, MAC_GLYPH, MAC_GREY, MAXIMIZE, MINIMIZE, RESTORE};
use crate::config::{ButtonStyle, MacColor};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ROUNDED_RECT, ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_TEXT_ALIGNMENT_CENTER, IDWriteFactory};
use windows_numerics::Matrix3x2;

/// Draws the button strip into `dc` at atlas offset `(ox, oy)` with size `w` x `h` on a transparent surface (the
/// host's full-width `TitleVisual` background sits directly underneath inside the same visual tree).
pub fn draw(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, ox: f32, oy: f32, w: f32, h: f32, s: &State) -> bool {
    unsafe {
        dc.SetDpi(96.0, 96.0);
        dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        dc.Clear(Some(&text::color(0)));
    }
    let _ = w;
    match s.style {
        ButtonStyle::Windows => draw_windows(dc, dw, ox, oy, h, s),
        ButtonStyle::Mac => draw_mac(dc, ox, oy, h, s),
    }
}

fn fill_round(dc: &ID2D1DeviceContext, rect: D2D_RECT_F, radius: f32, argb: u32) -> bool {
    let Ok(brush) = (unsafe { dc.CreateSolidColorBrush(&text::color(argb), None) }) else {
        return false;
    };
    let rr = D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius };
    unsafe { dc.FillRoundedRectangle(&rr, &brush) };
    true
}

fn draw_windows(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, ox: f32, oy: f32, h: f32, s: &State) -> bool {
    let sc = |v: f32| v * s.scale;
    let inset_x = sc(4.0).max(2.0);
    let inset_y = (h * 0.16).max(sc(5.0));
    let rad = sc(6.0);

    for (i, slot) in s.slots().enumerate() {
        let Some((x0, x1)) = slot else { continue };
        if let Some(fill) = buttons_paint::button_fill(s, i) {
            let pill = D2D_RECT_F {
                left: ox + x0 as f32 + inset_x,
                top: oy + inset_y,
                right: ox + x1 as f32 - inset_x,
                bottom: oy + h - inset_y,
            };
            if !fill_round(dc, pill, rad, 0xFF00_0000 | fill) {
                return false;
            }
        }
    }

    let Some(fmt) = text::make_format(dw, GLYPH_FACE, sc(10.0), DWRITE_TEXT_ALIGNMENT_CENTER, false) else {
        return false;
    };
    for (i, slot) in s.slots().enumerate() {
        let Some((x0, x1)) = slot else { continue };
        let glyph = [MINIMIZE, if s.zoomed { RESTORE } else { MAXIMIZE }, CLOSE][i];
        let color = buttons_paint::glyph_color(s, i);
        let r = D2D_RECT_F { left: ox + x0 as f32, top: oy, right: ox + x1 as f32, bottom: oy + h };
        if !text::draw_text(dc, &fmt, glyph, r, 0xFF00_0000 | color) {
            return false;
        }
    }
    true
}

fn draw_mac(dc: &ID2D1DeviceContext, ox: f32, oy: f32, h: f32, s: &State) -> bool {
    let group_hot = s.hot.is_some();
    let coloured = match s.mac_color {
        MacColor::Always => true,
        MacColor::OnHover => group_hot,
        MacColor::Never => false,
    };
    let d = (h * 0.42).min(14.0 * s.scale);
    for (i, slot) in s.slots().enumerate() {
        let Some((x0, x1)) = slot else { continue };
        let cx = ox + (x0 + x1) as f32 / 2.0;
        let cy = oy + h / 2.0;
        let fill = if s.disabled[i] || !coloured { MAC_GREY } else { MAC_DOTS[i] };
        let dot = D2D_RECT_F { left: cx - d / 2.0, top: cy - d / 2.0, right: cx + d / 2.0, bottom: cy + d / 2.0 };
        if !fill_round(dc, dot, d / 2.0, 0xFF00_0000 | fill) {
            return false;
        }
        if group_hot && !s.disabled[i] {
            let px = (d * 0.7).round();
            let e = px * 0.4;
            let wdt = (px / 6.0).max(1.0);
            let argb = 0xFF00_0000 | MAC_GLYPH;
            match i {
                0 => {
                    bar(dc, cx - e, cy, cx + e, cy, wdt, argb);
                }
                1 => {
                    bar(dc, cx - e, cy, cx + e, cy, wdt, argb);
                    bar(dc, cx, cy - e, cx, cy + e, wdt, argb);
                }
                _ => {
                    bar(dc, cx - e, cy - e, cx + e, cy + e, wdt, argb);
                    bar(dc, cx - e, cy + e, cx + e, cy - e, wdt, argb);
                }
            }
        }
    }
    true
}

fn bar(dc: &ID2D1DeviceContext, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, argb: u32) {
    let Ok(brush) = (unsafe { dc.CreateSolidColorBrush(&text::color(argb), None) }) else {
        return;
    };
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (dx, dy) = (x1 - x0, y1 - y0);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    let angle = dy.atan2(dx);
    let rr = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F { left: -len / 2.0, top: -width / 2.0, right: len / 2.0, bottom: width / 2.0 },
        radiusX: width / 2.0,
        radiusY: width / 2.0,
    };
    let (c, s) = (angle.cos(), angle.sin());
    let rot = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: cx, M32: cy };
    let id = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };
    unsafe {
        dc.SetTransform(&rot);
        dc.FillRoundedRectangle(&rr, &brush);
        dc.SetTransform(&id);
    }
}
