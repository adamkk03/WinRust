//! Pure caption-button geometry and hit-testing: computes physical button rectangles and mouse hit zones from
//! `ButtonLayout`, `ButtonMetrics`, DPI scale, and the window's native caption slots. No Win32 calls, unit-tested.

use crate::config::{ButtonLayout, ButtonMetrics};

/// One painted button's rectangle in button-strip local px (`0..w`, `0..h`), plus its clamped corner radius.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BtnRect {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
    pub radius: f32,
}

/// Complete layout for the 3 caption slots `[minimize, maximize, close]`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BtnLayout {
    pub rects: [Option<BtnRect>; 3],
    /// Leftmost x of the active button group (used to shrink the invisible mouse catcher so extra title-bar space
    /// beside compact buttons remains natively draggable).
    pub catcher_dx: i32,
}

/// Computes painted button rects for a strip of physical size `w` x `h`.
pub fn compute(
    slots: [Option<(i32, i32)>; 3],
    w: f32,
    h: f32,
    scale: f32,
    zoomed: bool,
    layout: ButtonLayout,
    m: ButtonMetrics,
) -> BtnLayout {
    let sc = |v: f32| v * scale;
    let native = layout == ButtonLayout::Native;
    let short = zoomed || h <= sc(32.0);
    let max_h = if native { h } else { (h - sc(4.0).max(2.0)).max(sc(12.0).min(h)) };
    let bh = if m.height == 0 {
        if native { h } else if short { max_h } else { (h - sc(8.0).max(4.0)).clamp(sc(14.0).min(h), max_h) }
    } else {
        sc(m.height as f32).min(max_h).max(sc(10.0).min(h))
    };
    let top = ((h - bh) * 0.5).max(0.0);
    let bot = (top + bh).min(h);
    let gap = sc(m.spacing as f32);

    // Pure Native flush mode: exact native slot rectangles edge-to-edge (border sits on top, rounding close's corner).
    if native && m.width == 0 && m.spacing == 0 && m.margin == 0 {
        let mut rects = [None; 3];
        for (i, slot) in slots.iter().enumerate() {
            if let Some((x0, x1)) = *slot {
                let bw = (x1 - x0).max(1) as f32;
                let rad = sc(m.radius as f32).min(bh * 0.5).min(bw * 0.5);
                rects[i] = Some(BtnRect { l: x0 as f32, t: top, r: x1 as f32, b: bot, radius: rad });
            }
        }
        return BtnLayout { rects, catcher_dx: 0 };
    }

    let count = slots.iter().filter(|s| s.is_some()).count();
    if count == 0 || w <= 0.0 || h <= 0.0 {
        return BtnLayout { rects: [None; 3], catcher_dx: 0 };
    }
    let rm = sc(m.margin as f32);
    let gaps = gap * (count.saturating_sub(1) as f32);
    let avail = (w - rm - gaps).max(count as f32 * 4.0);
    let max_bw = (avail / count as f32).max(4.0);
    let avg_slot = slots
        .iter()
        .flatten()
        .map(|(a, b)| (b - a).max(1) as f32)
        .sum::<f32>()
        / count as f32;
    let want_bw = if m.width > 0 { sc(m.width as f32) } else { (avg_slot - gap).max(sc(12.0)) };
    let bw = want_bw.min(max_bw);
    let rad = sc(m.radius as f32).min(bh * 0.5).min(bw * 0.5);

    let mut rects = [None; 3];
    let mut right = w - rm;
    let mut min_l = w;
    for i in (0..3).rev() {
        if slots[i].is_none() {
            continue;
        }
        let l = (right - bw).max(0.0);
        rects[i] = Some(BtnRect { l, t: top, r: right, b: bot, radius: rad });
        min_l = min_l.min(l);
        right = l - gap;
    }
    let pad = if native { 0.0 } else { (gap * 0.5).min(sc(4.0)) };
    let catcher_dx = (min_l - pad).floor().max(0.0) as i32;
    BtnLayout { rects, catcher_dx }
}

/// Hit-tests local strip coordinates `(x, y)` against the computed button rectangles.
pub fn hit_at(bl: &BtnLayout, layout: ButtonLayout, zoomed: bool, h: f32, scale: f32, x: i32, y: i32) -> Option<usize> {
    let (fx, fy) = (x as f32, y as f32);
    if fy < 0.0 || fy >= h {
        return None;
    }
    let full_y = layout == ButtonLayout::Native || zoomed;
    let pad_y = 2.0 * scale;
    let pad_x = if layout == ButtonLayout::Native { 0.0 } else { 2.0 * scale };
    for (i, slot) in bl.rects.iter().enumerate() {
        let Some(r) = *slot else { continue };
        let y_ok = full_y || (fy >= (r.t - pad_y).max(0.0) && fy <= (r.b + pad_y).min(h));
        if !y_ok {
            continue;
        }
        // Maximized close button honours Fitts's law all the way to the top-right screen edge.
        let right = if zoomed && i == 2 { f32::MAX } else { r.r + pad_x };
        if fx >= r.l - pad_x && fx < right {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREE: [Option<(i32, i32)>; 3] = [Some((0, 46)), Some((46, 92)), Some((92, 138))];

    #[test]
    fn native_preset_fills_exact_slots_edge_to_edge_with_sharp_corners() {
        let bl = compute(THREE, 138.0, 30.0, 1.0, false, ButtonLayout::Native, ButtonLayout::Native.preset());
        assert_eq!(bl.catcher_dx, 0);
        let c = bl.rects[2].unwrap();
        assert_eq!((c.l, c.t, c.r, c.b, c.radius), (92.0, 0.0, 138.0, 30.0, 0.0));
        assert_eq!(hit_at(&bl, ButtonLayout::Native, false, 30.0, 1.0, 137, 0), Some(2));
    }

    #[test]
    fn centered_preset_is_optically_centered_with_matching_right_margin() {
        let m = ButtonLayout::Centered.preset();
        let bl = compute(THREE, 138.0, 34.0, 1.0, false, ButtonLayout::Centered, m);
        let c = bl.rects[2].unwrap();
        let x = bl.rects[1].unwrap();
        assert_eq!(c.b - c.t, 20.0);
        assert_eq!(c.r - c.l, 28.0);
        assert_eq!(c.t, 7.0, "centered vertically");
        assert_eq!(138.0 - c.r, 7.0, "right margin matches vertical margin");
        assert_eq!(c.l - x.r, 6.0, "exact configured spacing");
        assert_eq!(c.radius, 7.0);
        assert!(bl.catcher_dx > 20, "extra left strip stays draggable");
        assert_eq!(hit_at(&bl, ButtonLayout::Centered, false, 34.0, 1.0, (c.l + 5.0) as i32, 17), Some(2));
    }

    #[test]
    fn maximized_bars_never_squish_and_keep_corner_fitts_hit() {
        let m = ButtonLayout::Centered.preset();
        let bl = compute(THREE, 138.0, 24.0, 1.0, true, ButtonLayout::Centered, m);
        let c = bl.rects[2].unwrap();
        assert_eq!(c.b - c.t, 20.0, "stays tall even on short maximized bar");
        assert_eq!(hit_at(&bl, ButtonLayout::Centered, true, 24.0, 1.0, 137, 0), Some(2));
    }

    #[test]
    fn right_margin_is_independent_of_button_height() {
        let a = ButtonMetrics { width: 28, height: 16, spacing: 6, radius: 6, margin: 10 };
        let b = ButtonMetrics { height: 28, ..a };
        let la = compute(THREE, 138.0, 34.0, 1.0, false, ButtonLayout::Centered, a);
        let lb = compute(THREE, 138.0, 34.0, 1.0, false, ButtonLayout::Centered, b);
        assert_eq!(138.0 - la.rects[2].unwrap().r, 10.0);
        assert_eq!(138.0 - lb.rects[2].unwrap().r, 10.0, "right margin does not shrink when height grows");
    }

    #[test]
    fn narrow_strip_clamps_width_without_overflowing_left_edge() {
        let m = ButtonMetrics { width: 48, height: 22, spacing: 10, radius: 8, margin: 6 };
        let bl = compute(THREE, 70.0, 30.0, 1.0, false, ButtonLayout::Classic, m);
        assert!(bl.rects[0].unwrap().l >= 0.0);
        assert!(bl.rects[2].unwrap().r <= 70.0);
    }
}
