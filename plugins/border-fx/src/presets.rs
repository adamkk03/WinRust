//! Curated M4 example themes for BorderFX: one-click cohesive looks showcasing every border effect, including
//! `Aurora` (matching WinRust `rust-settings`'s signature aurora backdrop) and `Liquid Glass`.

use crate::config::Effect;
use crate::settings::Settings;

/// One ready-to-use visual theme preset.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ThemePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub effect: Effect,
    pub aurora: bool,
    pub follow_style: bool,
    pub active: u32,
    pub secondary: u32,
    pub inactive: u32,
    pub width: u32,
    pub radius: u32,
    pub blur: u32,
    pub strength: u32,
}

pub const PRESETS: [ThemePreset; 8] = [
    ThemePreset {
        id: "winrust", label: "WinRust", effect: Effect::Solid, aurora: false, follow_style: true,
        active: 0x5B8DEF, secondary: 0x8B5CF6, inactive: 0x2E2E32, width: 2, radius: 8, blur: 14, strength: 80,
    },
    ThemePreset {
        id: "aurora", label: "Aurora", effect: Effect::Gradient, aurora: true, follow_style: false,
        active: 0x56BAAC, secondary: 0x8060C4, inactive: 0x262838, width: 3, radius: 10, blur: 14, strength: 85,
    },
    ThemePreset {
        id: "neon", label: "Neon", effect: Effect::Glow, aurora: false, follow_style: false,
        active: 0x00E5FF, secondary: 0xFF3CAC, inactive: 0x2A2240, width: 2, radius: 10, blur: 14, strength: 85,
    },
    ThemePreset {
        id: "glass", label: "Glass", effect: Effect::Glass, aurora: true, follow_style: false,
        active: 0xA8D8FF, secondary: 0xC4B5FD, inactive: 0x3A3F4B, width: 3, radius: 12, blur: 12, strength: 80,
    },
    ThemePreset {
        id: "shadow", label: "Shadow", effect: Effect::Shadow, aurora: false, follow_style: false,
        active: 0x34343A, secondary: 0x000000, inactive: 0x222226, width: 1, radius: 10, blur: 16, strength: 75,
    },
    ThemePreset {
        id: "sunset", label: "Sunset", effect: Effect::Gradient, aurora: false, follow_style: false,
        active: 0xFF6B6B, secondary: 0x7C3AED, inactive: 0x2D2638, width: 3, radius: 10, blur: 14, strength: 85,
    },
    ThemePreset {
        id: "prism", label: "Prism", effect: Effect::Rainbow, aurora: false, follow_style: false,
        active: 0xFF80C0, secondary: 0x2DD4BF, inactive: 0x282830, width: 3, radius: 10, blur: 12, strength: 85,
    },
    ThemePreset {
        id: "pulse", label: "Pulse", effect: Effect::Pulse, aurora: false, follow_style: false,
        active: 0xFF80C0, secondary: 0x8B5CF6, inactive: 0x2E2E32, width: 2, radius: 10, blur: 12, strength: 80,
    },
];

impl ThemePreset {
    /// Applies this theme's border look onto `s` while keeping the user's button, filter, and injection settings.
    pub fn apply(self, s: &mut Settings) {
        s.effect = self.effect;
        s.aurora = self.aurora;
        s.follow_style = self.follow_style;
        s.active_color = self.active;
        s.secondary_color = self.secondary;
        s.inactive_color = self.inactive;
        s.width = self.width;
        s.radius = self.radius;
        s.blur = self.blur;
        s.strength = self.strength;
    }

    /// True if `s` currently matches this theme preset's border properties.
    pub fn matches(self, s: &Settings) -> bool {
        s.effect == self.effect
            && s.aurora == self.aurora
            && s.follow_style == self.follow_style
            && (self.follow_style || (s.active_color == self.active && s.secondary_color == self.secondary))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn applying_any_preset_makes_it_match_and_preserves_buttons() {
        let mut s = Settings::default();
        s.btn.margin = 13;
        for p in PRESETS {
            p.apply(&mut s);
            assert!(p.matches(&s), "preset {} should match after apply", p.id);
            assert_eq!(s.btn.margin, 13, "button metrics untouched by theme preset");
        }
    }
}
