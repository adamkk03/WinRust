//! Curated modern desktop themes for BorderFX: one-click complete looks (border effect, title-bar material,
//! Mica backdrop, and caption button style) inspired by macOS Tahoe Liquid Glass, Cupertino, Windows 11 Fluent 2,
//! Linear/Arc, and WinRust Aurora.

use crate::config::{ButtonLayout, ButtonMetrics, ButtonStyle, Effect};
use crate::settings::Settings;

/// One ready-to-use complete visual style preset.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ThemePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub effect: Effect,
    pub aurora: bool,
    pub follow_style: bool,
    pub mica: bool,
    pub style_bar: bool,
    pub active: u32,
    pub secondary: u32,
    pub inactive: u32,
    pub width: u32,
    pub radius: u32,
    pub blur: u32,
    pub strength: u32,
    pub btn_style: ButtonStyle,
    pub btn_layout: ButtonLayout,
    pub btn: ButtonMetrics,
}

const CAPSULE: ButtonMetrics = ButtonMetrics { width: 28, height: 20, spacing: 6, radius: 10, margin: 8 };
const DOTS: ButtonMetrics = ButtonMetrics { width: 14, height: 14, spacing: 8, radius: 7, margin: 11 };
const NATIVE_M: ButtonMetrics = ButtonMetrics { width: 0, height: 0, spacing: 0, radius: 0, margin: 0 };
const GHOST: ButtonMetrics = ButtonMetrics { width: 28, height: 20, spacing: 5, radius: 6, margin: 7 };
const SQUIRCLE: ButtonMetrics = ButtonMetrics { width: 28, height: 20, spacing: 6, radius: 7, margin: 7 };
const CLASSIC_M: ButtonMetrics = ButtonMetrics { width: 38, height: 22, spacing: 6, radius: 6, margin: 6 };

pub const PRESETS: [ThemePreset; 8] = [
    // 1. Apple Tahoe / VisionOS Liquid Glass: unified frosted wallpaper glass + 1px specular rim + capsule pills
    ThemePreset {
        id: "liquid", label: "Liquid", effect: Effect::Glass, aurora: false, follow_style: false, mica: true, style_bar: true,
        active: 0xE4E4F0, secondary: 0xA8B8D0, inactive: 0x3A3A44, width: 2, radius: 12, blur: 14, strength: 85,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Centered, btn: CAPSULE,
    },
    // 2. Cupertino macOS: frosted Mica + subtle glass rim + soft elevation shadow + Traffic-Light dots
    ThemePreset {
        id: "cupertino", label: "Cupertino", effect: Effect::Glass, aurora: false, follow_style: false, mica: true, style_bar: true,
        active: 0xD8DCE8, secondary: 0x98A4B8, inactive: 0x363640, width: 2, radius: 12, blur: 14, strength: 80,
        btn_style: ButtonStyle::Mac, btn_layout: ButtonLayout::Centered, btn: DOTS,
    },
    // 3. Windows 11 Fluent 2 Mica Alt: crisp 1px hairline + ambient shadow + Native border-on-top rectangles
    ThemePreset {
        id: "fluent", label: "Fluent 2", effect: Effect::Shadow, aurora: false, follow_style: false, mica: true, style_bar: true,
        active: 0x3C3C44, secondary: 0x000000, inactive: 0x26262C, width: 1, radius: 8, blur: 16, strength: 75,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Native, btn: NATIVE_M,
    },
    // 4. Linear / Arc ultra-minimal: crisp 1px luminous steel-slate hairline gradient + calm Mica + ghost buttons
    ThemePreset {
        id: "linear", label: "Linear", effect: Effect::Gradient, aurora: false, follow_style: false, mica: true, style_bar: false,
        active: 0x585C72, secondary: 0x262834, inactive: 0x282A32, width: 1, radius: 10, blur: 12, strength: 80,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Classic, btn: GHOST,
    },
    // 5. WinRust Settings Aurora: 4-corner teal-blue-violet aurora flowing across border & title bar
    ThemePreset {
        id: "aurora", label: "Aurora", effect: Effect::Gradient, aurora: true, follow_style: false, mica: true, style_bar: true,
        active: 0x56BAAC, secondary: 0x8060C4, inactive: 0x262838, width: 2, radius: 10, blur: 14, strength: 85,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Centered, btn: SQUIRCLE,
    },
    // 6. Cyber Neon: electric cyan-to-magenta outer bloom + inner top-bar glow
    ThemePreset {
        id: "neon", label: "Neon", effect: Effect::Glow, aurora: false, follow_style: false, mica: false, style_bar: true,
        active: 0x00E5FF, secondary: 0xFF3CAC, inactive: 0x2A2240, width: 2, radius: 10, blur: 14, strength: 85,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Centered, btn: SQUIRCLE,
    },
    // 7. Prism: smooth animated 4-corner rotating spectrum
    ThemePreset {
        id: "prism", label: "Prism", effect: Effect::Rainbow, aurora: false, follow_style: false, mica: false, style_bar: true,
        active: 0xFF80C0, secondary: 0x2DD4BF, inactive: 0x282830, width: 2, radius: 10, blur: 12, strength: 85,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Centered, btn: SQUIRCLE,
    },
    // 8. WinRust classic solid: matches WinRust style palette + app colour
    ThemePreset {
        id: "winrust", label: "WinRust", effect: Effect::Solid, aurora: false, follow_style: true, mica: false, style_bar: true,
        active: 0x5B8DEF, secondary: 0x8B5CF6, inactive: 0x2E2E32, width: 2, radius: 8, blur: 14, strength: 80,
        btn_style: ButtonStyle::Windows, btn_layout: ButtonLayout::Classic, btn: CLASSIC_M,
    },
];

impl ThemePreset {
    /// Applies this theme's complete look (border, title bar, Mica, and button style) onto `s`.
    pub fn apply(self, s: &mut Settings) {
        s.effect = self.effect;
        s.aurora = self.aurora;
        s.follow_style = self.follow_style;
        s.mica_titlebar = self.mica;
        s.style_titlebar = self.style_bar;
        s.active_color = self.active;
        s.secondary_color = self.secondary;
        s.inactive_color = self.inactive;
        s.width = self.width;
        s.radius = self.radius;
        s.blur = self.blur;
        s.strength = self.strength;
        s.button_style = self.btn_style;
        s.button_layout = self.btn_layout;
        s.btn = self.btn;
    }

    /// True if `s` currently matches this theme preset's signature properties.
    pub fn matches(self, s: &Settings) -> bool {
        s.effect == self.effect
            && s.aurora == self.aurora
            && s.follow_style == self.follow_style
            && s.button_style == self.btn_style
            && s.button_layout == self.btn_layout
            && (self.follow_style || (s.active_color == self.active && s.secondary_color == self.secondary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applying_any_preset_makes_it_match_and_preserves_saved_preset() {
        let mut s = Settings::default();
        s.saved_btn = Some(ButtonMetrics { width: 30, height: 22, spacing: 6, radius: 8, margin: 13 });
        for p in PRESETS {
            p.apply(&mut s);
            assert!(p.matches(&s), "preset {} should match after apply", p.id);
            assert_eq!(s.saved_btn.unwrap().margin, 13, "user's saved button preset is never clobbered");
        }
    }
}
