//! The border's shape in physical pixels for one window: pure arithmetic from the config, the window's DPI and the
//! Windows version, kept free of Windows calls so it is tested on any host.
//!
//! On Windows 10, a window's native corners are square at `(pad, pad)` inside our padded host. For our outer rounded
//! arc of radius `R` to stay completely outside that square corner (zero poke-through!), geometry requires
//! `sqrt(2) * (R - pad) <= R`, i.e. `R <= pad * 3.41`. Concentric `inner_radius` then rounds the inner edge cleanly.

use crate::config::{Border, Effect};
use crate::effects;

/// Windows 11 rounds top-level windows to 8 logical px.
const WIN11_RADIUS: f32 = 8.0;
/// Exact geometric limit `1 / (1 - 1/sqrt(2)) = 3.4142` using `pad` (not `pad + overlap`) so the square Win10 window
/// corner at `(pad, pad)` NEVER pokes outside the rounded outer arc.
const SQUARE_CORNER_LIMIT: f32 = 3.41;
/// Cap on inner-corner rounding on Windows 10 (logical px) so thick borders never bite into corner UI controls.
const MAX_WIN10_INNER: f32 = 10.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    /// Solid core border outside the window's visible frame, px.
    pub pad: i32,
    /// Soft outer halo (glow / shadow / glass frost) outside `pad`, px. Host extends `pad + halo` outside `frame`.
    pub halo: i32,
    /// How far the ring reaches into the frame, px.
    pub overlap: i32,
    /// Corner radius of the solid core ring's outer edge, px.
    pub outer_radius: f32,
    /// Corner radius of the ring's inner edge, px (concentric with outer_radius).
    pub inner_radius: f32,
    /// Primary 0xAARRGGBB (TL corner, used by Solid & layered fallback).
    pub argb: u32,
    /// 4-corner RGBs `[TL, TR, BL, BR]` (0x00RRGGBB) for multi-stop effects (Gradient, Aurora, Glow, Glass, Rainbow).
    pub corners: [u32; 4],
    /// Active visual effect.
    pub effect: Effect,
    /// Effect opacity / intensity `0.0..=1.0`.
    pub strength: f32,
}

impl Look {
    /// Total outward extension of the overlay host outside `frame` on all 4 sides, px.
    pub fn total_pad(self) -> i32 {
        self.pad + self.halo
    }

    /// Distance from host outer edge `0` to the inner window opening (`halo + pad + overlap`), px.
    pub fn total_edge(self) -> i32 {
        self.halo + self.pad + self.overlap
    }

    /// True if all 4 corners share one RGB colour (lets edges use a tiny 4 px tile instead of a 64 px gradient strip).
    pub fn uniform_color(self) -> bool {
        let c = self.corners[0];
        self.corners[1] == c && self.corners[2] == c && self.corners[3] == c
    }
}

/// The look of the border of a window at `dpi` (0 = unknown, taken as 96), on Windows 11 or not, focused or not.
pub fn look(b: &Border, dpi: u32, win11: bool, focused: bool) -> Look {
    look_with(b, dpi, win11, focused, 0x161618, 0.0)
}

/// Full M4 resolver including desktop theme `bg` (for WinRust Aurora/Glass blending) and animation `phase` (`0..1`).
pub fn look_with(b: &Border, dpi: u32, win11: bool, focused: bool, bg: u32, phase: f32) -> Look {
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
    let pad = ((b.width * scale).round() as i32).max(1);
    let halo = effects::halo_px(b, scale, focused);
    let overlap = 1;
    let edge = (pad + overlap) as f32;
    let wanted = (b.radius * scale).max(0.0);
    let (inner_radius, outer_radius) = if wanted == 0.0 {
        (0.0, 0.0)
    } else if win11 {
        let inner = (WIN11_RADIUS * scale - overlap as f32).max(0.0);
        (inner, inner + edge)
    } else {
        // Clamp outer_radius against `pad` (NOT `edge`) so the square Win10 corner at (pad, pad) never shows outside.
        let outer = wanted.min(pad as f32 * SQUARE_CORNER_LIMIT);
        let inner = (outer - edge).clamp(0.0, MAX_WIN10_INNER * scale);
        (inner, outer)
    };
    let (corners, strength) = effects::resolve(b, focused, bg, phase);
    Look {
        pad,
        halo,
        overlap,
        outer_radius,
        inner_radius,
        argb: 0xFF00_0000 | (corners[0] & 0x00FF_FFFF),
        corners,
        effect: b.effect,
        strength,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows10_default_covers_square_corner_with_concentric_inner_rounding() {
        let l = look(&Border::default(), 96, false, true);
        assert_eq!((l.pad, l.overlap), (2, 1));
        assert!(l.outer_radius <= 2.0 * 3.4142, "outer {} must cover (2,2)", l.outer_radius);
        assert!(2f32.sqrt() * (l.outer_radius - l.pad as f32) <= l.outer_radius);
        assert!((l.outer_radius - l.inner_radius - 3.0).abs() < 1e-4, "concentric ring thickness");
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
    fn a_big_radius_never_exposes_square_window_corners_on_win10() {
        for width in [1.0, 2.0, 4.0, 6.0] {
            let b = Border { width, radius: 20.0, ..Border::default() };
            let l = look(&b, 96, false, true);
            let dist = 2f32.sqrt() * (l.outer_radius - l.pad as f32);
            assert!(dist <= l.outer_radius + 1e-4, "width={width}: square corner pokes out (dist={dist}, r={})", l.outer_radius);
        }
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
