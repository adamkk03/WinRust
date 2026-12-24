//! Colours from the WinRust style (`winrust_common::style`), so borders and title bars look like the bar and the WinRust
//! windows and change with them. Every colour here is 0xRRGGBB.

use winrust_common::style;

/// The close button on hover and pressed: Windows 11's caption red.
pub const CLOSE_HOT: u32 = 0xC42B1C;
pub const CLOSE_PRESSED: u32 = 0xA82A1F;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Colors {
    pub bg: u32,
    pub line: u32,
    pub hover: u32,
    pub pressed: u32,
    pub accent: u32,
    pub text: u32,
    pub dim: u32,
    /// Light text on a dark background: Windows' own title bars are switched to dark mode too.
    pub dark: bool,
}

/// 0xRRGGBB from a GDI COLORREF (0x00BBGGRR).
pub fn rgb_of(colorref: u32) -> u32 {
    (colorref & 0xFF) << 16 | (colorref & 0xFF00) | (colorref >> 16 & 0xFF)
}

/// A GDI COLORREF from 0xRRGGBB (the same swap both ways).
pub fn colorref_of(rgb: u32) -> u32 {
    rgb_of(rgb)
}

/// `a` moved toward `b` by `t` (0..1), per channel.
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        ((x + (y - x) * t.clamp(0.0, 1.0)).round() as u32) << s
    };
    ch(0) | ch(8) | ch(16)
}

/// The current WinRust look (the style file is re-read at most once a second by `style()`).
pub fn current() -> Colors {
    let p = style::pal();
    Colors {
        bg: rgb_of(p.bg),
        line: rgb_of(p.line),
        hover: rgb_of(p.hover),
        pressed: rgb_of(p.active),
        accent: rgb_of(p.accent),
        text: rgb_of(p.text),
        dim: rgb_of(p.dim),
        dark: !style::style().light(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colorref_and_rgb_swap_red_and_blue() {
        assert_eq!(rgb_of(0x00C08040), 0x4080C0);
        assert_eq!(colorref_of(0x4080C0), 0x00C08040);
        assert_eq!(rgb_of(colorref_of(0x123456)), 0x123456);
    }

    #[test]
    fn mix_goes_from_a_to_b() {
        assert_eq!(mix(0x000000, 0xFFFFFF, 0.0), 0x000000);
        assert_eq!(mix(0x000000, 0xFFFFFF, 1.0), 0xFFFFFF);
        assert_eq!(mix(0x000000, 0x204060, 0.5), 0x102030);
        assert_eq!(mix(0x000000, 0xFFFFFF, 7.0), 0xFFFFFF, "t is clamped");
    }
}
