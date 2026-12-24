//! Layout and hit-testing for the settings window: where each toggle row and the width stepper sit, kept apart from the
//! drawing and the Win32 so the geometry is tested on any host.

use crate::caption::text_opaque as text;
use crate::paint::{Box2, Canvas};
use crate::settings::{Settings, TOGGLES};
use crate::theme::Colors;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER};

const PAD: i32 = 16;
const ROW_H: i32 = 34;
const TOP: i32 = 44; // under the window's own title bar area (title drawn by us)
const SWITCH_W: i32 = 40;
const SWITCH_H: i32 = 20;

/// What the user clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {
    Toggle(usize),
    WidthMinus,
    WidthPlus,
    RadiusMinus,
    RadiusPlus,
}

fn row_top(i: usize) -> i32 {
    TOP + i as i32 * ROW_H
}

/// The on/off switch rectangle of toggle `i`, at window width `w`.
fn switch_rect(w: i32, i: usize) -> (i32, i32, i32, i32) {
    let top = row_top(i) + (ROW_H - SWITCH_H) / 2;
    (w - PAD - SWITCH_W, top, w - PAD, top + SWITCH_H)
}

/// The minus and plus button rectangles of a stepper row (`n` counts from the first stepper = 0).
fn stepper_buttons(w: i32, n: usize) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let top = row_top(TOGGLES.len() + n) + (ROW_H - SWITCH_H) / 2;
    let plus = (w - PAD - SWITCH_H, top, w - PAD, top + SWITCH_H);
    let minus = (w - PAD - SWITCH_H * 3 - 8, top, w - PAD - SWITCH_H * 2 - 8, top + SWITCH_H);
    (minus, plus)
}

fn width_buttons(w: i32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    stepper_buttons(w, 0)
}

fn radius_buttons(w: i32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    stepper_buttons(w, 1)
}

/// Which control is at `(x, y)` in a window of width `w`.
pub fn hit(w: i32, x: i32, y: i32) -> Option<Row> {
    let inside = |r: (i32, i32, i32, i32)| x >= r.0 && x < r.2 && y >= r.1 && y < r.3;
    // a click anywhere on a toggle row flips it, not only on the switch
    for i in 0..TOGGLES.len() {
        let top = row_top(i);
        if y >= top && y < top + ROW_H && x >= PAD && x < w - PAD {
            return Some(Row::Toggle(i));
        }
    }
    let (wm, wp) = width_buttons(w);
    if inside(wm) {
        return Some(Row::WidthMinus);
    }
    if inside(wp) {
        return Some(Row::WidthPlus);
    }
    let (rm, rp) = radius_buttons(w);
    if inside(rm) {
        return Some(Row::RadiusMinus);
    }
    if inside(rp) {
        return Some(Row::RadiusPlus);
    }
    None
}

/// The shapes of the settings body (switch tracks, knobs, stepper pills), in one Direct2D pass.
pub fn draw_shapes(cv: &Canvas, w: i32, s: &Settings, c: &Colors) {
    for (i, t) in TOGGLES.iter().enumerate() {
        switch(cv, switch_rect(w, i), t.read(s), c);
    }
    let (wm, wp) = width_buttons(w);
    let (rm, rp) = radius_buttons(w);
    for b in [wm, wp, rm, rp] {
        let bx = Box2 { l: b.0 as f32, t: b.1 as f32, r: b.2 as f32, b: b.3 as f32 };
        let _ = cv.fill_round(bx, 5.0, 0xFF00_0000 | c.hover);
    }
}

/// The text of the settings body (DirectWrite), drawn AFTER [`draw_shapes`]'s Direct2D pass has ended.
pub fn draw_text(dc: windows_sys::Win32::Graphics::Gdi::HDC, w: i32, s: &Settings, c: &Colors) {
    let face = winrust_common::style::ui_face();
    let rect = |l: i32, t: i32, r: i32, b: i32| RECT { left: l, top: t, right: r, bottom: b };
    text(dc, "WinRust BorderFX", rect(PAD, 10, w - PAD, 36), face, 15, c.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

    for (i, t) in TOGGLES.iter().enumerate() {
        let dim = !s.enabled && i != 0; // while off, the rest look disabled
        let label = if dim { crate::theme::mix(c.text, c.bg, 0.45) } else { c.text };
        let top = row_top(i);
        text(dc, t.label, rect(PAD, top, w - PAD - 56, top + ROW_H), face, 13, label, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    }

    stepper_text(dc, w, TOGGLES.len(), "Border width", s.width, width_buttons(w), face, c);
    stepper_text(dc, w, TOGGLES.len() + 1, "Corner rounding", s.radius, radius_buttons(w), face, c);
}

#[allow(clippy::too_many_arguments)]
fn stepper_text(
    dc: windows_sys::Win32::Graphics::Gdi::HDC,
    w: i32,
    row: usize,
    label: &str,
    value: u32,
    buttons: ((i32, i32, i32, i32), (i32, i32, i32, i32)),
    face: &str,
    c: &Colors,
) {
    let rect = |l: i32, t: i32, r: i32, b: i32| RECT { left: l, top: t, right: r, bottom: b };
    let top = row_top(row);
    let (minus, plus) = buttons;
    text(dc, label, rect(PAD, top, w - 120, top + ROW_H), face, 13, c.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    text(dc, "\u{2212}", rect(minus.0, minus.1, minus.2, minus.3), face, 13, c.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    text(dc, "+", rect(plus.0, plus.1, plus.2, plus.3), face, 13, c.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    let mid = rect((minus.2 + plus.0) / 2 - 12, top, (minus.2 + plus.0) / 2 + 12, top + ROW_H);
    text(dc, &value.to_string(), mid, face, 13, c.text, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
}

fn switch(cv: &Canvas, r: (i32, i32, i32, i32), on: bool, c: &Colors) {
    let track = if on { c.accent } else { c.line };
    let b = Box2 { l: r.0 as f32, t: r.1 as f32, r: r.2 as f32, b: r.3 as f32 };
    let radius = (r.3 - r.1) as f32 / 2.0;
    let _ = cv.fill_round(b, radius, 0xFF00_0000 | track);
    let knob = radius - 3.0;
    let cx = if on { r.2 as f32 - radius } else { r.0 as f32 + radius };
    let cy = (r.1 + r.3) as f32 / 2.0;
    let kb = Box2 { l: cx - knob, t: cy - knob, r: cx + knob, b: cy + knob };
    let _ = cv.fill_round(kb, knob, 0xFFFF_FFFF);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicking_a_toggle_row_returns_its_index() {
        let w = 320;
        assert_eq!(hit(w, 100, row_top(0) + 5), Some(Row::Toggle(0)));
        assert_eq!(hit(w, 100, row_top(2) + 5), Some(Row::Toggle(2)));
    }

    #[test]
    fn the_width_stepper_buttons_are_hit() {
        let w = 320;
        let (minus, plus) = width_buttons(w);
        assert_eq!(hit(w, (minus.0 + minus.2) / 2, (minus.1 + minus.3) / 2), Some(Row::WidthMinus));
        assert_eq!(hit(w, (plus.0 + plus.2) / 2, (plus.1 + plus.3) / 2), Some(Row::WidthPlus));
    }

    #[test]
    fn empty_space_hits_nothing() {
        assert_eq!(hit(320, 160, 8), None); // the title area
    }
}
