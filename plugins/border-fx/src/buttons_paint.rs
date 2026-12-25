//! Drawing the caption buttons: Windows 11 glyph style and macOS traffic-light style. Split from the buttons
//! (which owns the window and its input) to keep each file under the ADR-0001 line ceiling.

use crate::buttons::State;
use crate::caption::text;
use crate::paint::{self, Box2};
use crate::theme;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_SINGLELINE, DT_VCENTER, HDC};

pub(crate) const GLYPH_FACE: &str = "Segoe MDL2 Assets";
// macOS traffic-light colours used for the "mac colours on the normal buttons" option (minimize, maximize, close).
const MAC_MIN_FILL: u32 = 0xFEBC2E;
const MAC_MAX_FILL: u32 = 0x28C840;
const MAC_CLOSE_FILL: u32 = 0xFF5F57;
pub(crate) const MINIMIZE: &str = "\u{E921}";
pub(crate) const MAXIMIZE: &str = "\u{E922}";
pub(crate) const RESTORE: &str = "\u{E923}";
pub(crate) const CLOSE: &str = "\u{E8BB}";

/// Hover/press pill fill for Windows-style button `i` (0 min, 1 max, 2 close), or `None` for no fill.
pub(crate) fn button_fill(s: &State, i: usize) -> Option<u32> {
    let c = s.colors;
    let hot = s.hot == Some(i) && !s.disabled[i];
    // mac_colored: keep the Windows shape + glyph, but the fill is the traffic-light colour per button.
    // mac_always: coloured at rest too, a shade darker on hover/press; else coloured only on hover.
    if s.mac_colored && !s.disabled[i] {
        let base = [MAC_MIN_FILL, MAC_MAX_FILL, MAC_CLOSE_FILL][i];
        match (s.mac_always, hot, s.pressed) {
            (_, true, true) => Some(theme::mix(base, 0x000000, 0.28)),
            (_, true, false) => Some(theme::mix(base, 0x000000, 0.14)),
            (true, false, _) => Some(base),
            (false, false, _) => None,
        }
    } else if s.mac_colored {
        None // a disabled button in mac mode: no fill
    } else {
        match (i, hot, s.pressed) {
            (2, true, true) => Some(theme::CLOSE_PRESSED),
            (2, true, false) => Some(theme::CLOSE_HOT),
            (_, true, true) => Some(c.pressed),
            (_, true, false) => Some(c.hover),
            _ => None,
        }
    }
}

/// Glyph RGB colour for Windows-style button `i` (0 min, 1 max, 2 close).
pub(crate) fn glyph_color(s: &State, i: usize) -> u32 {
    let c = s.colors;
    let hot = s.hot == Some(i) && !s.disabled[i];
    // a coloured fill is behind the glyph when: mac always-on, mac on hover, or the Windows red-close hover.
    let on_fill = !s.disabled[i] && ((s.mac_colored && (s.mac_always || hot)) || (!s.mac_colored && i == 2 && hot));
    if s.disabled[i] {
        theme::mix(c.bg, c.dim, 0.5)
    } else if on_fill {
        0xFFFFFF // white glyph on a coloured fill
    } else if s.focused {
        c.text
    } else {
        c.dim
    }
}

/// Paints the whole button layer; false if Direct2D failed.
pub fn paint(dc: HDC, px: &mut [u32], w: i32, h: i32, s: &State) -> bool {
    let drawn = match s.style {
        crate::config::ButtonStyle::Mac => paint::draw(dc as _, w, h, |cv| paint_mac(cv, w, h, s)),
        crate::config::ButtonStyle::Windows => paint_windows(dc, w, h, s),
    };
    if !drawn {
        return false;
    }
    crate::caption::opaque(px);
    true
}

/// Subtle frosted keycap fill (ARGB) for the `Centered` / Liquid Glass design when a button is resting.
pub(crate) fn centered_rest_fill(s: &State) -> Option<u32> {
    if s.layout != crate::config::ButtonLayout::Centered {
        return None;
    }
    let (a, rgb): (u32, u32) = if s.colors.dark {
        (if s.focused { 0x18 } else { 0x0E }, 0xFF_FFFF)
    } else {
        (if s.focused { 0x10 } else { 0x08 }, 0x00_0000)
    };
    Some((a << 24) | rgb)
}

/// Crisp 1 px inner specular rim (ARGB) for the `Centered` / Liquid Glass preset (adapts to dark & light modes).
pub(crate) fn centered_rim(s: &State, i: usize, has_fill: bool) -> Option<u32> {
    if s.layout != crate::config::ButtonLayout::Centered || s.disabled[i] {
        return None;
    }
    let hot = s.hot == Some(i);
    let bright = (s.mac_colored && (s.mac_always || hot)) || (!s.mac_colored && i == 2 && hot);
    let (a, rgb): (u32, u32) = if bright {
        (0x3C, 0xFF_FFFF)
    } else if s.colors.dark {
        (if has_fill { 0x28 } else if s.focused { 0x20 } else { 0x12 }, 0xFF_FFFF)
    } else {
        (if has_fill { 0x24 } else if s.focused { 0x18 } else { 0x10 }, 0x00_0000)
    };
    Some((a << 24) | rgb)
}

/// Glyph font size in physical px: slightly sleeker in `Centered` so glyphs breathe inside compact squircle pills.
pub(crate) fn glyph_px(s: &State) -> f32 {
    let base = if s.layout == crate::config::ButtonLayout::Centered { 9.0 } else { 10.0 };
    base * s.scale
}

/// Windows 11 style: a glyph, with a rounded hover/press fill (red on close). Draws the fills, then the glyphs.
fn paint_windows(dc: HDC, w: i32, h: i32, s: &State) -> bool {
    let c = s.colors;
    let bl = crate::btngeo::compute(s.geo.slots, w as f32, h as f32, s.scale, s.zoomed, s.layout, s.metrics);
    let drawn = paint::draw(dc as _, w, h, |cv| {
        cv.clear(0xFF00_0000 | c.bg);
        for (i, slot) in bl.rects.iter().enumerate() {
            let Some(br) = *slot else { continue };
            let pill = Box2 { l: br.l, t: br.t, r: br.r, b: br.b };
            if let Some(f) = button_fill(s, i) {
                cv.fill_round(pill, br.radius, 0xFF00_0000 | f)?;
            } else if !s.disabled[i] {
                if let Some(rest) = centered_rest_fill(s) {
                    cv.fill_round(pill, br.radius, rest)?;
                }
            }
        }
        Some(())
    });
    if !drawn {
        return false;
    }
    let px = glyph_px(s).round() as i32;
    for (i, slot) in bl.rects.iter().enumerate() {
        let Some(br) = *slot else { continue };
        let glyph = [MINIMIZE, if s.zoomed { RESTORE } else { MAXIMIZE }, CLOSE][i];
        let color = glyph_color(s, i);
        let r = RECT { left: br.l.round() as i32, top: br.t.round() as i32, right: br.r.round() as i32, bottom: br.b.round() as i32 };
        text(dc, glyph, r, GLYPH_FACE, px, color, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
    true
}

/// macOS traffic-light colours in slot order `(minimize = amber, maximize = green, close = red)` + unfocused grey.
pub(crate) const MAC_DOTS: [u32; 3] = [0xFEBC2E, 0x28C840, 0xFF5F57];
pub(crate) const MAC_GREY: u32 = 0x5A5A5E;
pub(crate) const MAC_GLYPH: u32 = 0x4D0000; // the dark symbol shown inside a dot on hover

/// macOS style: three coloured dots aligned via `btngeo`. On hover the whole group shows its symbols.
fn paint_mac(cv: &paint::Canvas, w: i32, h: i32, s: &State) -> Option<()> {
    use crate::config::MacColor;
    let c = s.colors;
    cv.clear(0xFF00_0000 | c.bg);
    let bl = crate::btngeo::compute(s.geo.slots, w as f32, h as f32, s.scale, s.zoomed, s.layout, s.metrics);
    let group_hot = s.hot.is_some();
    let coloured = match s.mac_color {
        MacColor::Always => s.focused || group_hot,
        MacColor::OnHover => group_hot,
        MacColor::Never => false,
    };
    for (i, slot) in bl.rects.iter().enumerate() {
        let Some(br) = *slot else { continue };
        let d = (br.r - br.l).min(br.b - br.t);
        let (cx, cy) = ((br.l + br.r) * 0.5, (br.t + br.b) * 0.5);
        let fill = if s.disabled[i] || !coloured { MAC_GREY } else { MAC_DOTS[i] };
        let dot = Box2 { l: cx - d * 0.5, t: cy - d * 0.5, r: cx + d * 0.5, b: cy + d * 0.5 };
        cv.fill_round(dot, d * 0.5, 0xFF00_0000 | fill)?;
        if group_hot && !s.disabled[i] {
            let glyph = [MAC_MIN, MAC_MAX, MAC_CLOSE][i];
            let r = RECT { left: (cx - d * 0.5) as i32, top: (cy - d * 0.5) as i32, right: (cx + d * 0.5) as i32, bottom: (cy + d * 0.5) as i32 };
            mac_glyph(cv, r, glyph, (d * 0.62).round() as i32, 0xFF00_0000 | MAC_GLYPH);
        }
    }
    Some(())
}

/// Draws a small centred mark inside a traffic-light dot (close =×, min =−, max =+). Simple strokes, not a font, so
/// it stays crisp at any dot size and needs no glyph font.
fn mac_glyph(cv: &paint::Canvas, r: RECT, kind: u8, px: i32, argb: u32) {
    let cx = (r.left + r.right) as f32 / 2.0;
    let cy = (r.top + r.bottom) as f32 / 2.0;
    let e = px as f32 / 2.0;
    let wdt = (px as f32 / 6.0).max(1.0);
    let e = e * 0.8; // the marks sit a little inside the dot
    match kind {
        MAC_CLOSE => {
            let _ = cv.bar(cx - e, cy - e, cx + e, cy + e, wdt, argb);
            let _ = cv.bar(cx - e, cy + e, cx + e, cy - e, wdt, argb);
        }
        MAC_MIN => {
            let _ = cv.bar(cx - e, cy, cx + e, cy, wdt, argb);
        }
        MAC_MAX => {
            let _ = cv.bar(cx - e, cy, cx + e, cy, wdt, argb);
            let _ = cv.bar(cx, cy - e, cx, cy + e, wdt, argb);
        }
        _ => {}
    }
}

const MAC_CLOSE: u8 = 0;
const MAC_MIN: u8 = 1;
const MAC_MAX: u8 = 2;
