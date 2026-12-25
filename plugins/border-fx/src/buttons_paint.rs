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

/// Pure pill metrics `(inset_x, inset_y, radius)` for button height `h`, respecting `ButtonLayout` and never
/// squishing short maximized title bars (`h <= 32 * scale` or `s.zoomed`).
pub(crate) fn pill_metrics(s: &State, h: f32) -> (f32, f32, f32) {
    use crate::config::ButtonLayout;
    let sc = |v: f32| v * s.scale;
    let short = s.zoomed || h <= sc(32.0);
    let (ix, iy, rad) = match s.layout {
        ButtonLayout::Classic | ButtonLayout::Centered => {
            (sc(4.0).max(2.0), if short { sc(2.0).max(1.0) } else { sc(4.0).max(2.0) }, sc(5.0))
        }
        ButtonLayout::Flush => (sc(2.0).max(1.0), sc(2.0).max(1.0), sc(5.0)),
        ButtonLayout::Compact => (
            sc(4.0).max(2.0),
            if short { sc(2.5).max(1.5) } else { (h * 0.16).max(sc(5.0)) },
            sc(6.0),
        ),
    };
    // Cap radius at 38% of pill height so pills stay sleek rounded rectangles and never collapse into flat ovals.
    let pill_h = (h - 2.0 * iy).max(4.0);
    (ix, iy, rad.min(pill_h * 0.38))
}

/// Windows 11 style: a glyph, with a rounded hover/press fill (red on close). Draws the fills, then the glyphs.
fn paint_windows(dc: HDC, w: i32, h: i32, s: &State) -> bool {
    let c = s.colors;
    let sc = |v: f32| v * s.scale;
    let (inset_x, inset_y, rad) = pill_metrics(s, h as f32);
    let drawn = paint::draw(dc as _, w, h, |cv| {
        cv.clear(0xFF00_0000 | c.bg);
        for (i, slot) in s.slots().enumerate() {
            let Some((x0, x1)) = slot else { continue };
            if let Some(f) = button_fill(s, i) {
                let pill = Box2 { l: x0 as f32 + inset_x, t: inset_y, r: x1 as f32 - inset_x, b: h as f32 - inset_y };
                cv.fill_round(pill, rad, 0xFF00_0000 | f)?;
            }
        }
        Some(())
    });
    if !drawn {
        return false;
    }
    for (i, slot) in s.slots().enumerate() {
        let Some((x0, x1)) = slot else { continue };
        let glyph = [MINIMIZE, if s.zoomed { RESTORE } else { MAXIMIZE }, CLOSE][i];
        let color = glyph_color(s, i);
        let r = RECT { left: x0, top: 0, right: x1, bottom: h };
        text(dc, glyph, r, GLYPH_FACE, sc(10.0).round() as i32, color, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
    true
}

/// macOS traffic-light colours (close, minimize, maximize), and their neutral grey.
pub(crate) const MAC_DOTS: [u32; 3] = [0xFF5F57, 0xFEBC2E, 0x28C840];
pub(crate) const MAC_GREY: u32 = 0x5A5A5E;
pub(crate) const MAC_GLYPH: u32 = 0x4D0000; // the dark symbol shown inside a dot on hover

/// macOS style: three coloured dots. On hover the whole group shows its symbols; a disabled dot is greyed.
fn paint_mac(cv: &paint::Canvas, _w: i32, h: i32, s: &State) -> Option<()> {
    use crate::config::MacColor;
    let c = s.colors;
    cv.clear(0xFF00_0000 | c.bg);
    let group_hot = s.hot.is_some();
    let coloured = match s.mac_color {
        MacColor::Always => true,
        MacColor::OnHover => group_hot,
        MacColor::Never => false,
    };
    let d = (h as f32 * 0.42).min(14.0 * s.scale); // dot diameter
    for (i, slot) in s.slots().enumerate() {
        let Some((x0, x1)) = slot else { continue };
        let cx = (x0 + x1) as f32 / 2.0;
        let cy = h as f32 / 2.0;
        let fill = if s.disabled[i] || !coloured { MAC_GREY } else { MAC_DOTS[i] };
        let dot = Box2 { l: cx - d / 2.0, t: cy - d / 2.0, r: cx + d / 2.0, b: cy + d / 2.0 };
        cv.fill_round(dot, d / 2.0, 0xFF00_0000 | fill)?;
        // the symbol inside, only while the group is hovered and the button is enabled (as macOS does)
        if group_hot && !s.disabled[i] {
            let glyph = [MAC_MIN, MAC_MAX, MAC_CLOSE][i];
            let r = RECT { left: x0, top: 0, right: x1, bottom: h };
            let px = (d * 0.7).round() as i32;
            // text() is on a layered surface; draw straight here via the shared helper
            mac_glyph(cv, r, glyph, px, 0xFF00_0000 | MAC_GLYPH);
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
