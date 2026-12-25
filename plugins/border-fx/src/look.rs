//! The border's shape in physical pixels for one window: pure arithmetic from the config, the window's DPI and the
//! Windows version, kept free of Windows calls so it is tested on any host.
//!
//! Both Windows 10 and Windows 11 get concentric outer + inner rounded corners: the opaque ring masks the sharp 1-2 px
//! corner tips of a Windows 10 window so even Win10 windows get crisp Win11-style rounded inner corners.

use crate::config::Border;

/// Windows 11 rounds top-level windows to 8 logical px.
const WIN11_RADIUS: f32 = 8.0;
/// Cap on inner-corner rounding on Windows 10 (logical px) so high outer radii never bite into corner UI controls.
const MAX_WIN10_INNER: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// How far the overlay reaches outside the window's visible frame (left, right, bottom; top = 0 when caption replaced), px.
    pub pad: i32,
    /// How far the ring reaches into the frame, px.
    pub overlap: i32,
    /// Corner radius of the ring's outer edge, px.
    pub outer_radius: f32,
    /// Corner radius of the ring's inner edge, px (concentric with outer_radius for crisp rounded inner corners).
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
    let (inner_radius, outer_radius) = if wanted == 0.0 {
        (0.0, 0.0)
    } else if win11 {
        let inner = (WIN11_RADIUS * scale - overlap as f32).max(0.0);
        (inner, inner + edge)
    } else {
        // Concentric inner rounding on Windows 10 too: masks the sharp corner tips without clipping controls.
        let inner = (wanted - edge).clamp(0.0, MAX_WIN10_INNER * scale);
        (inner, if inner > 0.0 { inner + edge } else { wanted })
    };
    let rgb = if focused { b.active } else { b.inactive };
    Look { pad, overlap, outer_radius, inner_radius, argb: 0xFF00_0000 | (rgb & 0x00FF_FFFF) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows10_default_has_concentric_outer_and_inner_rounding() {
        let l = look(&Border::default(), 96, false, true);
        assert_eq!((l.pad, l.overlap), (2, 1));
        assert_eq!(l.outer_radius, 8.0);
        assert_eq!(l.inner_radius, 5.0);
    }

    #[test]
    fn the_ring_scales_with_dpi() {
        let l = look(&Border::default(), 120, false, true); // 125 %
        assert_eq!(l.pad, 3);
        assert_eq!(l.outer_radius, 10.0);
        assert_eq!(l.inner_radius, 6.0);
        assert_eq!(look(&Border::default(), 0, false, true).pad, 2, "unknown DPI is 96");
    }

    #[test]
    fn a_big_radius_caps_inner_rounding_so_controls_stay_safe() {
        let b = Border { radius: 40.0, ..Border::default() };
        let l = look(&b, 96, false, true);
        assert_eq!(l.inner_radius, MAX_WIN10_INNER);
        assert_eq!(l.outer_radius, MAX_WIN10_INNER + 3.0);
    }

    #[test]
    fn square_radius_stays_square_on_both_os_versions() {
        for win11 in [false, true] {
            let l = look(&Border { radius: 0.0, ..Border::default() }, 96, win11, true);
            assert_eq!((l.inner_radius, l.outer_radius), (0.0, 0.0));
        }
    }

    #[test]
    fn windows11_ring_is_concentric_with_the_window_corner() {
        let l = look(&Border::default(), 96, true, true);
        assert_eq!(l.inner_radius, 7.0);
        assert_eq!(l.outer_radius, 10.0);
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
