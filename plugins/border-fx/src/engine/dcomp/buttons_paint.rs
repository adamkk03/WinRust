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
    match s.style {
        ButtonStyle::Windows => draw_windows(dc, dw, ox, oy, w, h, s),
        ButtonStyle::Mac => draw_mac(dc, ox, oy, w, h, s),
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

fn stroke_round(dc: &ID2D1DeviceContext, rect: D2D_RECT_F, radius: f32, width: f32, argb: u32) {
    let Ok(brush) = (unsafe { dc.CreateSolidColorBrush(&text::color(argb), None) }) else {
        return;
    };
    let inset = width * 0.5;
    let r = D2D_RECT_F { left: rect.left + inset, top: rect.top + inset, right: rect.right - inset, bottom: rect.bottom - inset };
    let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: (radius - inset).max(0.0), radiusY: (radius - inset).max(0.0) };
    unsafe { dc.DrawRoundedRectangle(&rr, &brush, width, None) };
}

fn draw_windows(dc: &ID2D1DeviceContext, dw: &IDWriteFactory, ox: f32, oy: f32, w: f32, h: f32, s: &State) -> bool {
    let bl = crate::btngeo::compute(s.geo.slots, w, h, s.scale, s.zoomed, s.layout, s.metrics);
    for (i, slot) in bl.rects.iter().enumerate() {
        let Some(br) = *slot else { continue };
        let pill = D2D_RECT_F { left: ox + br.l, top: oy + br.t, right: ox + br.r, bottom: oy + br.b };
        let fill = buttons_paint::button_fill(s, i);
        if let Some(rgb) = fill {
            if !fill_round(dc, pill, br.radius, 0xFF00_0000 | rgb) {
                return false;
            }
        } else if !s.disabled[i] {
            if let Some(rest) = buttons_paint::centered_rest_fill(s) {
                if !fill_round(dc, pill, br.radius, rest) {
                    return false;
                }
            }
        }
        if let Some(rim) = buttons_paint::centered_rim(s, i, fill.is_some()) {
            stroke_round(dc, pill, br.radius, s.scale.max(1.0), rim);
        }
    }

    let Some(fmt) = text::make_format(dw, GLYPH_FACE, buttons_paint::glyph_px(s), DWRITE_TEXT_ALIGNMENT_CENTER, false) else {
        return false;
    };
    for (i, slot) in bl.rects.iter().enumerate() {
        let Some(br) = *slot else { continue };
        let glyph = [MINIMIZE, if s.zoomed { RESTORE } else { MAXIMIZE }, CLOSE][i];
        let color = buttons_paint::glyph_color(s, i);
        let r = D2D_RECT_F { left: ox + br.l, top: oy + br.t, right: ox + br.r, bottom: oy + br.b };
        if !text::draw_text(dc, &fmt, glyph, r, 0xFF00_0000 | color) {
            return false;
        }
    }
    true
}

fn draw_mac(dc: &ID2D1DeviceContext, ox: f32, oy: f32, w: f32, h: f32, s: &State) -> bool {
    let bl = crate::btngeo::compute(s.geo.slots, w, h, s.scale, s.zoomed, s.layout, s.metrics);
    let group_hot = s.hot.is_some();
    let coloured = match s.mac_color {
        MacColor::Always => s.focused || group_hot,
        MacColor::OnHover => group_hot,
        MacColor::Never => false,
    };
    for (i, slot) in bl.rects.iter().enumerate() {
        let Some(br) = *slot else { continue };
        let d = (br.r - br.l).min(br.b - br.t).max(8.0 * s.scale);
        let (cx, cy) = (ox + (br.l + br.r) * 0.5, oy + (br.t + br.b) * 0.5);
        let base = if s.disabled[i] || !coloured { MAC_GREY } else { MAC_DOTS[i] };
        let fill = if s.hot == Some(i) && s.pressed { crate::theme::mix(base, 0x000000, 0.25) } else { base };
        let dot = D2D_RECT_F { left: cx - d * 0.5, top: cy - d * 0.5, right: cx + d * 0.5, bottom: cy + d * 0.5 };
        if !fill_round(dc, dot, d * 0.5, 0xFF00_0000 | fill) {
            return false;
        }
        // Subtle macOS Sonoma/Tahoe 1px inner border ring for tactile dot depth.
        stroke_round(dc, dot, d * 0.5, (0.85 * s.scale).max(0.8), if s.colors.dark { 0x26FF_FFFF } else { 0x2200_0000 });
        if group_hot && !s.disabled[i] {
            let e = d * 0.23;
            let wdt = (d * 0.11).max(1.1);
            let argb = 0xCC00_0000 | MAC_GLYPH;
            match i {
                0 => bar(dc, cx - e, cy, cx + e, cy, wdt, argb),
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
