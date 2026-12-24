//! The few BorderFX settings a user changes, saved in WinRust's own `key=value` file style so the base WinRust can
//! read them later. File: `%ProgramData%\WinRust\border-fx.txt`.
//!
//! Only the handful of toggles that belong in the tray settings live here; the full theme model (effects, per-exe
//! filters) stays in `config` and comes later. These override the matching `Config` fields at load time.

use std::fmt::Write as _;

/// One on/off setting: its file key, its label, and how it reads from / writes to a [`Settings`].
pub struct Toggle {
    pub key: &'static str,
    pub label: &'static str,
    get: fn(&Settings) -> bool,
    set: fn(&mut Settings, bool),
}

impl Toggle {
    pub fn read(&self, s: &Settings) -> bool {
        (self.get)(s)
    }
    pub fn write(&self, s: &mut Settings, v: bool) {
        (self.set)(s, v)
    }
}

/// The user-facing settings. Width is the one number; the rest are toggles.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub enabled: bool,
    pub follow_style: bool,
    pub replace_titlebars: bool,
    pub dark_native: bool,
    pub skip_fullscreen: bool,
    /// macOS traffic-light buttons instead of Windows glyph buttons.
    pub mac_buttons: bool,
    /// Keep the macOS dots coloured even when the window is not focused (off = colour only on hover).
    pub mac_always_color: bool,
    pub width: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true,
            follow_style: true,
            replace_titlebars: true,
            dark_native: true,
            skip_fullscreen: true,
            mac_buttons: false,
            mac_always_color: true,
            width: 2,
        }
    }
}

/// The toggles shown in the settings window, in order. `enabled` is first and governs the rest.
pub const TOGGLES: [Toggle; 7] = [
    Toggle { key: "enabled", label: "Show borders", get: |s| s.enabled, set: |s, v| s.enabled = v },
    Toggle { key: "follow_style", label: "Match the WinRust style", get: |s| s.follow_style, set: |s, v| s.follow_style = v },
    Toggle { key: "replace_titlebars", label: "Replace title bars", get: |s| s.replace_titlebars, set: |s, v| s.replace_titlebars = v },
    Toggle { key: "dark_native", label: "Darken other title bars", get: |s| s.dark_native, set: |s, v| s.dark_native = v },
    Toggle { key: "skip_fullscreen", label: "Skip full-screen windows", get: |s| s.skip_fullscreen, set: |s, v| s.skip_fullscreen = v },
    Toggle { key: "mac_buttons", label: "macOS-style buttons", get: |s| s.mac_buttons, set: |s, v| s.mac_buttons = v },
    Toggle { key: "mac_always_color", label: "Always colour the dots", get: |s| s.mac_always_color, set: |s, v| s.mac_always_color = v },
];

/// The lowest and highest border width (logical px) the slider offers.
pub const WIDTH_RANGE: (u32, u32) = (1, 6);

impl Settings {
    /// Parses the `key=value` file (unknown keys and junk ignored; missing keys keep the default).
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let on = matches!(v, "1" | "true" | "on" | "yes");
            match k {
                "width" => {
                    if let Ok(w) = v.parse::<u32>() {
                        s.width = w.clamp(WIDTH_RANGE.0, WIDTH_RANGE.1);
                    }
                }
                _ => {
                    if let Some(t) = TOGGLES.iter().find(|t| t.key == k) {
                        t.write(&mut s, on);
                    }
                }
            }
        }
        s
    }

    pub fn to_text(self) -> String {
        let mut out = String::new();
        for t in &TOGGLES {
            let _ = writeln!(out, "{}={}", t.key, if t.read(&self) { 1 } else { 0 });
        }
        let _ = writeln!(out, "width={}", self.width);
        out
    }

    /// Lays `self` over a [`Config`]: the toggles and width override the matching fields.
    pub fn apply_to(&self, cfg: &mut crate::config::Config) {
        use crate::config::{ButtonStyle, MacColor};
        cfg.border.follow_style = self.follow_style;
        cfg.border.width = self.width as f32;
        cfg.caption.enabled = self.replace_titlebars;
        cfg.caption.dark_native = self.dark_native;
        cfg.caption.button_style = if self.mac_buttons { ButtonStyle::Mac } else { ButtonStyle::Windows };
        cfg.caption.mac_color = if self.mac_always_color { MacColor::Always } else { MacColor::OnHover };
        cfg.filters.skip_fullscreen = self.skip_fullscreen;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_the_file() {
        let mut s = Settings::default();
        s.replace_titlebars = false;
        s.width = 4;
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn unknown_keys_and_junk_are_ignored_and_defaults_kept() {
        let s = Settings::parse("enabled=0\nnonsense\nfoo=bar\nwidth=99");
        assert!(!s.enabled);
        assert_eq!(s.width, WIDTH_RANGE.1, "clamped");
        assert!(s.follow_style, "untouched key keeps its default");
    }

    #[test]
    fn truthy_values_all_read_as_on() {
        for v in ["1", "true", "on", "yes"] {
            assert!(Settings::parse(&format!("dark_native={v}")).dark_native);
        }
        assert!(!Settings::parse("dark_native=0").dark_native);
    }

    #[test]
    fn apply_to_config_overrides_the_fields() {
        let mut s = Settings::default();
        s.skip_fullscreen = false;
        s.width = 5;
        let mut cfg = crate::config::Config::default();
        s.apply_to(&mut cfg);
        assert!(!cfg.filters.skip_fullscreen);
        assert_eq!(cfg.border.width, 5.0);
    }
}
