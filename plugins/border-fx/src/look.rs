//! The border's shape in physical pixels for one window: pure arithmetic from the config, the window's DPI and the
//! Windows version, kept free of Windows calls so it is tested on any host.
//!
//! The border is a ring: its inner edge hugs the window's own corner (square on Windows 10, 8 px round on Windows 11)
//! and reaches 1 px into the frame, over the 1 px accent edge Windows paints itself; its outer edge is rounded.

use crate::config::Border;

/// Windows 11 rounds top-level windows to 8 logical px.
const WIN11_RADIUS: f32 = 8.0;

/// The largest outer radius, as a multiple of the ring's thickness, that still covers a square window corner:
/// the arc's centre (R, R) must be within R of the corner (e, e), so sqrt(2) * (R - e) <= R, R <= e * 3.414.
const SQUARE_CORNER_LIMIT: f32 = 3.41;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// How far the overlay reaches outside the window's visible frame, px.
    pub pad: i32,
    /// How far the ring reaches into the frame, px.
    pub overlap: i32,
    /// Corner radius of the ring's outer edge, px.
    pub outer_radius: f32,
    /// Corner radius of the ring's inner edge (the window's own corner), px.
    pub inner_radius: f32,
    /// 0xAARRGGBB.
    pub argb: u32,
}

/// The look of the border of a window at `dpi` (0 = unknown, taken as 96), on Windows 11 or not, focused or not.
pub fn look(b: &Border, dpi: u32, win11: bool, focused: bool) -> Look {
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let pad = ((b.width * scale).round() as i32).max(1);
    let overlap = 1;
    let edge = (pad + overlap) as f32;
    let wanted = (b.radius * scale).max(0.0);
    let (inner_radius, outer_radius) = if win11 {
        // concentric with the window's own rounded corner; a square theme (radius 0) keeps a square outer edge
        let inner = (WIN11_RADIUS * scale - overlap as f32).max(0.0);
        (inner, if wanted == 0.0 { 0.0 } else { inner + edge })
    } else {
        (0.0, wanted.min(edge * SQUARE_CORNER_LIMIT))
    };
    let rgb = if focused { b.active } else { b.inactive };
    Look { pad, overlap, outer_radius, inner_radius, argb: 0xFF00_0000 | (rgb & 0x00FF_FFFF) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows10_default_is_a_2px_ring_rounded_outside_square_inside() {
        let l = look(&Border::default(), 96, false, true);
        assert_eq!((l.pad, l.overlap), (2, 1));
        assert_eq!(l.inner_radius, 0.0);
        assert_eq!(l.outer_radius, 8.0);
    }

    #[test]
    fn the_ring_scales_with_dpi() {
        let l = look(&Border::default(), 120, false, true); // 125 %
        assert_eq!(l.pad, 3);
        assert_eq!(l.outer_radius, 10.0);
        assert_eq!(look(&Border::default(), 0, false, true).pad, 2, "unknown DPI is 96");
    }

    #[test]
    fn a_big_radius_on_windows10_still_covers_the_square_corner() {
        let b = Border { radius: 40.0, ..Border::default() };
        let l = look(&b, 96, false, true);
        assert!(l.outer_radius <= 3.0 * 3.414, "{}", l.outer_radius);
        // the arc's nearest point to the window corner (3, 3) is outside it
        let r = l.outer_radius;
        assert!(2f32.sqrt() * (r - 3.0) <= r);
    }

    #[test]
    fn windows11_ring_is_concentric_with_the_window_corner() {
        let l = look(&Border::default(), 96, true, true);
        assert_eq!(l.inner_radius, 7.0);
        assert_eq!(l.outer_radius, 10.0);
        let square = look(&Border { radius: 0.0, ..Border::default() }, 96, true, true);
        assert_eq!(square.outer_radius, 0.0);
    }

    #[test]
    fn focus_picks_the_colour_and_it_is_opaque() {
        let b = Border::default();
        assert_eq!(look(&b, 96, false, true).argb, 0xFF00_0000 | b.active);
        assert_eq!(look(&b, 96, false, false).argb, 0xFF00_0000 | b.inactive);
    }

    #[test]
    fn a_thin_border_is_at_least_one_pixel() {
        assert_eq!(look(&Border { width: 0.2, ..Border::default() }, 96, false, true).pad, 1);
    }
}
