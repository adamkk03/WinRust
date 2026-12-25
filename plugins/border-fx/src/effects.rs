//! Pure M4 border-effect math: 4-corner colour resolution (`[TL, TR, BL, BR]`), outer halo sizing, WinRust Aurora
//! backdrop palette extension, HSV rainbow cycling, and breathing pulse curves. Zero Win32 calls, unit-tested.

use crate::config::{Border, Effect};
use crate::theme;
use std::f32::consts::TAU;

/// Exact 4-corner colours derived from WinRust `rust-settings`'s `glass/back.rs` Aurora glows:
/// TL lavender `#7A7CBE`, TR teal `#56BAAC`, BL violet `#8060C4`, BR cyan-cobalt `#429EA8`.
pub const WINRUST_AURORA: [u32; 4] = [0x7A7CBE, 0x56BAAC, 0x8060C4, 0x429EA8];

/// Quantized phase steps so animated effects (`Rainbow`, `Pulse`) hit the GPU 9-slice ring cache instead of churning.
pub const RAINBOW_STEPS: u32 = 60;
pub const PULSE_STEPS: u32 = 36;

/// Converts HSV (`h` in `0.0..1.0` wrapping, `s`/`v` in `0.0..=1.0`) to `0x00RRGGBB`.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(1.0) * 6.0;
    let i = h.floor() as u32;
    let f = h - i as f32;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
    (c(r) << 16) | (c(g) << 8) | c(b)
}

/// Projects `[TL, TR, BL, BR]` onto a 2-stop linear gradient at `angle_deg` (`0°` = left→right, `135°` = TL→BR).
pub fn gradient_corners(c1: u32, c2: u32, angle_deg: f32) -> [u32; 4] {
    let rad = angle_deg.to_radians();
    let (dx, dy) = (rad.cos(), rad.sin());
    let span = (dx.abs() + dy.abs()).max(1e-4);
    let pts = [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
    std::array::from_fn(|i| {
        let t = ((pts[i].0 * dx + pts[i].1 * dy) / span) * 0.5 + 0.5;
        theme::mix(c1, c2, t)
    })
}

/// Resolves the 4 corner RGBs `[TL, TR, BL, BR]` and effective strength `0.0..=1.0` for one window frame.
pub fn resolve(b: &Border, focused: bool, bg: u32, phase: f32) -> ([u32; 4], f32) {
    let str_base = b.strength.clamp(0.15, 1.0);
    let aurora_corners = |blend: f32| -> [u32; 4] {
        std::array::from_fn(|i| theme::mix(bg, WINRUST_AURORA[i], blend))
    };
    match b.effect {
        Effect::Solid | Effect::Shadow => {
            let c = if focused { b.active } else { b.inactive };
            let st = if focused { str_base } else { str_base * 0.55 };
            ([c, c, c, c], st)
        }
        Effect::Gradient => {
            let cs = if b.aurora {
                aurora_corners(if focused { 0.88 } else { 0.32 })
            } else if focused {
                gradient_corners(b.active, b.secondary, b.angle)
            } else {
                let d = gradient_corners(b.active, b.secondary, b.angle);
                std::array::from_fn(|i| theme::mix(b.inactive, d[i], 0.28))
            };
            (cs, str_base)
        }
        Effect::Glow => {
            let cs = if b.aurora {
                aurora_corners(if focused { 0.95 } else { 0.35 })
            } else if focused {
                gradient_corners(b.active, b.secondary, b.angle)
            } else {
                [b.inactive; 4]
            };
            (cs, if focused { str_base } else { str_base * 0.30 })
        }
        Effect::Glass => {
            // Neutral smoked/alabaster frosted glass matching the title bar's backdrop (unless user enables Aurora).
            let cs = if b.aurora {
                aurora_corners(if focused { 0.52 } else { 0.22 })
            } else {
                // Blend subtle active tint into neutral base `bg` so border and Mica title bar fuse seamlessly!
                let base = if focused { theme::mix(bg, b.active, 0.14) } else { bg };
                [base; 4]
            };
            (cs, if focused { str_base } else { str_base * 0.55 })
        }
        Effect::Pulse => {
            if !focused {
                return ([b.inactive; 4], str_base * 0.25);
            }
            let q = ((phase.rem_euclid(1.0) * PULSE_STEPS as f32).floor() as u32 % PULSE_STEPS) as f32 / PULSE_STEPS as f32;
            let wave = 0.5 - 0.5 * (q * TAU).cos();
            let hi = theme::mix(b.active, 0xFFFFFF, 0.22);
            let lo = theme::mix(b.active, b.secondary, 0.45);
            let c1 = theme::mix(lo, hi, wave);
            let c2 = theme::mix(b.secondary, b.active, wave);
            (gradient_corners(c1, c2, b.angle), str_base * (0.45 + 0.55 * wave))
        }
        Effect::Rainbow => {
            if !focused {
                return ([b.inactive; 4], str_base * 0.35);
            }
            let q = ((phase.rem_euclid(1.0) * RAINBOW_STEPS as f32).floor() as u32 % RAINBOW_STEPS) as f32 / RAINBOW_STEPS as f32;
            let cs = [
                hsv_to_rgb(q, 0.80, 1.0),
                hsv_to_rgb(q + 0.25, 0.80, 1.0),
                hsv_to_rgb(q + 0.75, 0.80, 1.0),
                hsv_to_rgb(q + 0.50, 0.80, 1.0),
            ];
            (cs, str_base)
        }
    }
}

/// Extra outer halo padding (physical px) needed outside the solid border ring for soft bloom / shadow / glass frost.
pub fn halo_px(b: &Border, scale: f32, focused: bool) -> i32 {
    let blur = b.blur.clamp(4.0, 24.0) * scale;
    match b.effect {
        Effect::Solid | Effect::Gradient | Effect::Rainbow => 0,
        Effect::Glass => if focused { (b.blur.clamp(6.0, 18.0) * 0.75 * scale).round().max(6.0) as i32 } else { (5.0 * scale).round().max(4.0) as i32 },
        Effect::Glow => if focused { blur.round() as i32 } else { (blur * 0.35).round() as i32 }.max(2),
        Effect::Pulse => if focused { blur.round() as i32 } else { 0 },
        Effect::Shadow => if focused { blur.round() as i32 } else { (blur * 0.55).round() as i32 }.max(4),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_hits_primary_colours() {
        assert_eq!(hsv_to_rgb(0.0, 1.0, 1.0), 0xFF0000);
        assert_eq!(hsv_to_rgb(1.0 / 3.0, 1.0, 1.0), 0x00FF00);
        assert_eq!(hsv_to_rgb(2.0 / 3.0, 1.0, 1.0), 0x0000FF);
    }

    #[test]
    fn diagonal_gradient_puts_c1_at_tl_and_c2_at_br() {
        let cs = gradient_corners(0xFF0000, 0x0000FF, 45.0);
        assert_eq!(cs[0], 0xFF0000);
        assert_eq!(cs[3], 0x0000FF);
        assert_eq!(cs[1], cs[2]);
    }

    #[test]
    fn aurora_uses_winrust_four_corner_palette() {
        let b = Border { effect: Effect::Gradient, aurora: true, ..Border::default() };
        let (cs, _) = resolve(&b, true, 0x161618, 0.0);
        assert_ne!(cs[0], cs[1]);
        assert_ne!(cs[1], cs[2]);
        assert_ne!(cs[2], cs[3]);
    }

    #[test]
    fn solid_and_gradient_have_zero_halo_while_glow_and_shadow_expand() {
        let mut b = Border::default();
        assert_eq!(halo_px(&b, 1.0, true), 0);
        b.effect = Effect::Gradient;
        assert_eq!(halo_px(&b, 1.0, true), 0);
        b.effect = Effect::Glow;
        assert!(halo_px(&b, 1.0, true) >= 10);
        b.effect = Effect::Shadow;
        assert!(halo_px(&b, 1.0, true) >= 10);
        b.effect = Effect::Glass;
        assert!(halo_px(&b, 1.0, true) >= 6);
    }
}
