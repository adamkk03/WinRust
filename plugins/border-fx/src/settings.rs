//! User-facing BorderFX settings, saved in WinRust's flat `key=value` format (`%ProgramData%\WinRust\border-fx.txt`)
//! so WinRust's future extension system can read and drive the exact same file without migration.

use crate::config::{ButtonLayout, ButtonMetrics, ButtonStyle, Effect};
use std::fmt::Write as _;

/// One on/off setting: its file key, UI section, and accessor pair.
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

/// Curated border colour swatches offered in the settings UI (0xRRGGBB). Any hex colour also parses from `border-fx.txt`.
pub const ACTIVE_SWATCHES: [u32; 8] = [
    0x5B8DEF, 0xFF80C0, 0x8B5CF6, 0x2DD4BF, 0x22C55E, 0xF59E0B, 0xE4E4E7, 0x161618,
];

pub const INACTIVE_SWATCHES: [u32; 6] = [
    0x161618, 0x2E2E32, 0x3F3F46, 0x52525B, 0x3B82F6, 0x71717A,
];

pub const WIDTH_RANGE: (u32, u32) = (1, 6);
pub const RADIUS_RANGE: (u32, u32) = (0, 20);
pub const BLUR_RANGE: (u32, u32) = (4, 24);
pub const STRENGTH_RANGE: (u32, u32) = (20, 100);
pub const BTN_WIDTH_RANGE: (u32, u32) = (0, 56);
pub const BTN_HEIGHT_RANGE: (u32, u32) = (0, 36);
pub const BTN_SPACING_RANGE: (u32, u32) = (0, 16);
pub const BTN_RADIUS_RANGE: (u32, u32) = (0, 16);
pub const BTN_MARGIN_RANGE: (u32, u32) = (0, 20);

/// All user-editable settings persisted to `%ProgramData%\WinRust\border-fx.txt`.
#[derive(Clone, PartialEq, Debug)]
pub struct Settings {
    pub enabled: bool,
    pub follow_style: bool,
    pub match_app_color: bool,
    pub effect: Effect,
    pub aurora: bool,
    pub active_color: u32,
    pub secondary_color: u32,
    pub inactive_color: u32,
    pub blur: u32,
    pub strength: u32,
    pub replace_titlebars: bool,
    pub style_titlebar: bool,
    pub mica_titlebar: bool,
    pub dark_native: bool,
    pub skip_fullscreen: bool,
    pub vsync_pacer: bool,
    pub mac_colored_buttons: bool,
    pub mac_always_colored: bool,
    pub button_style: ButtonStyle,
    pub button_layout: ButtonLayout,
    pub btn: ButtonMetrics,
    pub saved_btn: Option<ButtonMetrics>,
    pub width: u32,
    pub radius: u32,
    /// Optional comma-separated user additions/overrides to the denied exe list (empty = use built-in defaults).
    pub deny_exe: Vec<String>,
    #[cfg(feature = "inject")]
    pub inject_enabled: bool,
    #[cfg(feature = "inject")]
    pub inject_all: bool,
    #[cfg(feature = "inject")]
    pub inject_true_glass: bool,
    #[cfg(feature = "inject")]
    pub inject_allow_exe: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: true, follow_style: true, match_app_color: true, effect: Effect::Solid, aurora: false,
            active_color: 0x5B8DEF, secondary_color: 0x8B5CF6, inactive_color: 0x2E2E32, blur: 14, strength: 80,
            replace_titlebars: true, style_titlebar: true, mica_titlebar: true, dark_native: true, skip_fullscreen: true, vsync_pacer: true,
            mac_colored_buttons: false, mac_always_colored: false,
            button_style: ButtonStyle::Windows, button_layout: ButtonLayout::Centered, btn: ButtonLayout::Centered.preset(), saved_btn: None,
            width: 2, radius: 8, deny_exe: Vec::new(),
            #[cfg(feature = "inject")]
            inject_enabled: false,
            #[cfg(feature = "inject")]
            inject_all: false,
            #[cfg(feature = "inject")]
            inject_true_glass: true,
            #[cfg(feature = "inject")]
            inject_allow_exe: Vec::new(),
        }
    }
}

/// Indices into [`TOGGLES`] for grouped rendering in `settings_ui`.
pub const T_ENABLED: usize = 0;
pub const T_FOLLOW_STYLE: usize = 1;
pub const T_MATCH_APP_COLOR: usize = 2;
pub const T_AURORA: usize = 3;
pub const T_REPLACE_TITLEBARS: usize = 4;
pub const T_STYLE_TITLEBAR: usize = 5;
pub const T_MICA_TITLEBAR: usize = 6;
pub const T_DARK_NATIVE: usize = 7;
pub const T_MAC_COLORED: usize = 8;
pub const T_MAC_ALWAYS: usize = 9;
pub const T_SKIP_FULLSCREEN: usize = 10;
pub const T_VSYNC_PACER: usize = 11;
#[cfg(feature = "inject")]
pub const T_INJECT_ENABLED: usize = 12;
#[cfg(feature = "inject")]
pub const T_INJECT_ALL: usize = 13;
#[cfg(feature = "inject")]
pub const T_INJECT_TRUE_GLASS: usize = 14;

pub const TOGGLES: &[Toggle] = &[
    Toggle { key: "enabled", label: "Show borders", get: |s| s.enabled, set: |s, v| s.enabled = v },
    Toggle { key: "follow_style", label: "Match WinRust style", get: |s| s.follow_style, set: |s, v| s.follow_style = v },
    Toggle { key: "match_app_color", label: "Match app colour (custom bars)", get: |s| s.match_app_color, set: |s, v| s.match_app_color = v },
    Toggle { key: "aurora", label: "WinRust Aurora palette", get: |s| s.aurora, set: |s, v| s.aurora = v },
    Toggle { key: "replace_titlebars", label: "Replace title bars", get: |s| s.replace_titlebars, set: |s, v| s.replace_titlebars = v },
    Toggle { key: "style_titlebar", label: "Apply effect to title bars", get: |s| s.style_titlebar, set: |s, v| s.style_titlebar = v },
    Toggle { key: "mica_titlebar", label: "Mica wallpaper title bars", get: |s| s.mica_titlebar, set: |s, v| s.mica_titlebar = v },
    Toggle { key: "dark_native", label: "Darken native title bars", get: |s| s.dark_native, set: |s, v| s.dark_native = v },
    Toggle { key: "mac_colored_buttons", label: "macOS button colours", get: |s| s.mac_colored_buttons, set: |s, v| s.mac_colored_buttons = v },
    Toggle { key: "mac_always_colored", label: "Always colour buttons", get: |s| s.mac_always_colored, set: |s, v| s.mac_always_colored = v },
    Toggle { key: "skip_fullscreen", label: "Skip full-screen windows", get: |s| s.skip_fullscreen, set: |s, v| s.skip_fullscreen = v },
    Toggle { key: "vsync_pacer", label: "Vsync resize pacer", get: |s| s.vsync_pacer, set: |s, v| s.vsync_pacer = v },
    #[cfg(feature = "inject")]
    Toggle { key: "inject_enabled", label: "In-frame DLL injection", get: |s| s.inject_enabled, set: |s, v| s.inject_enabled = v },
    #[cfg(feature = "inject")]
    Toggle { key: "inject_all", label: "Inject all allowed apps", get: |s| s.inject_all, set: |s, v| s.inject_all = v },
    #[cfg(feature = "inject")]
    Toggle { key: "inject_true_glass", label: "True glass title bars (injected)", get: |s| s.inject_true_glass, set: |s, v| s.inject_true_glass = v },
];

fn parse_hex_rgb(s: &str) -> Option<u32> {
    let hex = s.trim().trim_start_matches('#').trim_start_matches("0x").trim_start_matches("0X");
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn parse_exe_list(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in s.split(',') {
        let exe = part.trim().to_ascii_lowercase();
        if !exe.is_empty() && !out.iter().any(|x| x == &exe) {
            out.push(exe);
        }
    }
    out
}

fn parse_btn_preset(s: &str) -> Option<ButtonMetrics> {
    let n: Vec<u32> = s.split(',').filter_map(|p| p.trim().parse::<u32>().ok()).collect();
    if n.len() != 5 { return None; }
    Some(ButtonMetrics {
        width: n[0].clamp(BTN_WIDTH_RANGE.0, BTN_WIDTH_RANGE.1),
        height: n[1].clamp(BTN_HEIGHT_RANGE.0, BTN_HEIGHT_RANGE.1),
        spacing: n[2].clamp(BTN_SPACING_RANGE.0, BTN_SPACING_RANGE.1),
        radius: n[3].clamp(BTN_RADIUS_RANGE.0, BTN_RADIUS_RANGE.1),
        margin: n[4].clamp(BTN_MARGIN_RANGE.0, BTN_MARGIN_RANGE.1),
    })
}

impl Settings {
    /// Parses the `key=value` file (unknown keys and junk ignored; missing keys keep defaults).
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let (mut has_w, mut has_h, mut has_sp, mut has_r, mut has_m) = (false, false, false, false, false);
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            let on = matches!(v, "1" | "true" | "on" | "yes");
            match k {
                "width" => if let Ok(w) = v.parse::<u32>() { s.width = w.clamp(WIDTH_RANGE.0, WIDTH_RANGE.1); },
                "radius" => if let Ok(r) = v.parse::<u32>() { s.radius = r.clamp(RADIUS_RANGE.0, RADIUS_RANGE.1); },
                "effect" => s.effect = Effect::parse(v),
                "blur" => if let Ok(b) = v.parse::<u32>() { s.blur = b.clamp(BLUR_RANGE.0, BLUR_RANGE.1); },
                "strength" => if let Ok(x) = v.parse::<u32>() { s.strength = x.clamp(STRENGTH_RANGE.0, STRENGTH_RANGE.1); },
                "active_color" => if let Some(c) = parse_hex_rgb(v) { s.active_color = c; },
                "secondary_color" => if let Some(c) = parse_hex_rgb(v) { s.secondary_color = c; },
                "inactive_color" => if let Some(c) = parse_hex_rgb(v) { s.inactive_color = c; },
                "button_style" => s.button_style = ButtonStyle::parse(v),
                "button_layout" => s.button_layout = ButtonLayout::parse(v),
                "btn_width" => if let Ok(x) = v.parse::<u32>() { s.btn.width = x.clamp(BTN_WIDTH_RANGE.0, BTN_WIDTH_RANGE.1); has_w = true; },
                "btn_height" => if let Ok(x) = v.parse::<u32>() { s.btn.height = x.clamp(BTN_HEIGHT_RANGE.0, BTN_HEIGHT_RANGE.1); has_h = true; },
                "btn_spacing" => if let Ok(x) = v.parse::<u32>() { s.btn.spacing = x.clamp(BTN_SPACING_RANGE.0, BTN_SPACING_RANGE.1); has_sp = true; },
                "btn_radius" => if let Ok(x) = v.parse::<u32>() { s.btn.radius = x.clamp(BTN_RADIUS_RANGE.0, BTN_RADIUS_RANGE.1); has_r = true; },
                "btn_margin" => if let Ok(x) = v.parse::<u32>() { s.btn.margin = x.clamp(BTN_MARGIN_RANGE.0, BTN_MARGIN_RANGE.1); has_m = true; },
                "saved_btn" => s.saved_btn = parse_btn_preset(v),
                "deny_exe" => s.deny_exe = parse_exe_list(v),
                #[cfg(feature = "inject")]
                "inject_allow_exe" => s.inject_allow_exe = parse_exe_list(v),
                _ => if let Some(t) = TOGGLES.iter().find(|t| t.key == k) { t.write(&mut s, on); },
            }
        }
        let p = s.button_layout.preset();
        if !has_w { s.btn.width = p.width; }
        if !has_h { s.btn.height = p.height; }
        if !has_sp { s.btn.spacing = p.spacing; }
        if !has_r { s.btn.radius = p.radius; }
        if !has_m { s.btn.margin = p.margin; }
        s
    }

    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for t in TOGGLES {
            let _ = writeln!(out, "{}={}", t.key, if t.read(self) { 1 } else { 0 });
        }
        let _ = writeln!(out, "effect={}", self.effect.name());
        let _ = writeln!(out, "width={}", self.width);
        let _ = writeln!(out, "radius={}", self.radius);
        let _ = writeln!(out, "blur={}", self.blur);
        let _ = writeln!(out, "strength={}", self.strength);
        let _ = writeln!(out, "active_color={:06X}", self.active_color & 0xFF_FFFF);
        let _ = writeln!(out, "secondary_color={:06X}", self.secondary_color & 0xFF_FFFF);
        let _ = writeln!(out, "inactive_color={:06X}", self.inactive_color & 0xFF_FFFF);
        let _ = writeln!(out, "button_style={}", self.button_style.name());
        let _ = writeln!(out, "button_layout={}", self.button_layout.name());
        let _ = writeln!(out, "btn_width={}", self.btn.width);
        let _ = writeln!(out, "btn_height={}", self.btn.height);
        let _ = writeln!(out, "btn_spacing={}", self.btn.spacing);
        let _ = writeln!(out, "btn_radius={}", self.btn.radius);
        let _ = writeln!(out, "btn_margin={}", self.btn.margin);
        if let Some(b) = self.saved_btn {
            let _ = writeln!(out, "saved_btn={},{},{},{},{}", b.width, b.height, b.spacing, b.radius, b.margin);
        }
        if !self.deny_exe.is_empty() {
            let _ = writeln!(out, "deny_exe={}", self.deny_exe.join(","));
        }
        #[cfg(feature = "inject")]
        if !self.inject_allow_exe.is_empty() {
            let _ = writeln!(out, "inject_allow_exe={}", self.inject_allow_exe.join(","));
        }
        out
    }

    /// Toggles `exe_lower` in `inject_allow_exe` (adds sorted if absent, removes if present).
    #[cfg(feature = "inject")]
    pub fn toggle_inject_exe(&mut self, exe_lower: &str) {
        if let Some(pos) = self.inject_allow_exe.iter().position(|e| e == exe_lower) {
            self.inject_allow_exe.remove(pos);
        } else {
            self.inject_allow_exe.push(exe_lower.to_string());
            self.inject_allow_exe.sort();
        }
    }

    /// Lays `self` over a [`Config`].
    pub fn apply_to(&self, cfg: &mut crate::config::Config) {
        (cfg.enabled, cfg.vsync_pacer) = (self.enabled, self.vsync_pacer);
        (cfg.border.effect, cfg.border.aurora, cfg.border.follow_style, cfg.border.match_app_color) =
            (self.effect, self.aurora, self.follow_style, self.match_app_color);
        (cfg.border.active, cfg.border.secondary, cfg.border.inactive) = (self.active_color, self.secondary_color, self.inactive_color);
        (cfg.border.width, cfg.border.radius, cfg.border.blur, cfg.border.strength) =
            (self.width as f32, self.radius as f32, self.blur as f32, self.strength as f32 / 100.0);
        (cfg.caption.enabled, cfg.caption.style_titlebar, cfg.caption.mica_titlebar, cfg.caption.dark_native) =
            (self.replace_titlebars, self.style_titlebar, self.mica_titlebar, self.dark_native);
        (cfg.caption.button_style, cfg.caption.button_layout, cfg.caption.button_metrics) =
            (self.button_style, self.button_layout, self.btn);
        (cfg.caption.mac_colored_buttons, cfg.caption.mac_always_colored) = (self.mac_colored_buttons, self.mac_always_colored);
        cfg.filters.skip_fullscreen = self.skip_fullscreen;
        for exe in &self.deny_exe {
            if !cfg.filters.deny_exe.iter().any(|d| d == exe) { cfg.filters.deny_exe.push(exe.clone()); }
        }
        #[cfg(feature = "inject")]
        {
            (cfg.inject.enabled, cfg.inject.inject_all, cfg.inject.true_glass) = (self.inject_enabled, self.inject_all, self.inject_true_glass);
            cfg.inject.allow_exe = self.inject_allow_exe.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_the_file() {
        let mut s = Settings::default();
        s.replace_titlebars = false;
        s.mac_colored_buttons = true;
        s.mac_always_colored = true;
        s.effect = Effect::Glow;
        s.aurora = true;
        s.blur = 18;
        s.strength = 90;
        s.button_layout = ButtonLayout::Native;
        s.btn = ButtonMetrics { width: 32, height: 22, spacing: 5, radius: 9, margin: 8 };
        s.saved_btn = Some(ButtonMetrics { width: 26, height: 18, spacing: 4, radius: 6, margin: 10 });
        s.vsync_pacer = false;
        s.width = 4;
        s.radius = 14;
        s.active_color = 0xFF80C0;
        s.secondary_color = 0x2DD4BF;
        s.inactive_color = 0x3F3F46;
        s.deny_exe = vec!["mygame.exe".into()];
        #[cfg(feature = "inject")]
        {
            s.inject_enabled = true;
            s.inject_all = true;
            s.inject_allow_exe = vec!["notepad.exe".into(), "wintools.exe".into()];
        }
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn radius_is_clamped_and_applied() {
        assert_eq!(Settings::parse("radius=99").radius, RADIUS_RANGE.1);
        assert_eq!(Settings::parse("radius=0").radius, 0);
        let mut cfg = crate::config::Config::default();
        let mut s = Settings::default();
        s.radius = 12;
        s.apply_to(&mut cfg);
        assert_eq!(cfg.border.radius, 12.0);
    }

    #[test]
    fn unknown_keys_and_junk_are_ignored_and_defaults_kept() {
        let s = Settings::parse("enabled=0\nnonsense\nfoo=bar\nwidth=99\nactive_color=zzz");
        assert!(!s.enabled);
        assert_eq!(s.width, WIDTH_RANGE.1, "clamped");
        assert!(s.follow_style, "untouched key keeps its default");
        assert_eq!(s.active_color, Settings::default().active_color, "invalid hex ignored");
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
        s.vsync_pacer = false;
        s.width = 5;
        s.active_color = 0x2DD4BF;
        s.deny_exe = vec!["customgame.exe".into()];
        let mut cfg = crate::config::Config::default();
        s.apply_to(&mut cfg);
        assert!(!cfg.filters.skip_fullscreen);
        assert!(!cfg.vsync_pacer);
        assert_eq!(cfg.border.width, 5.0);
        assert_eq!(cfg.border.active, 0x2DD4BF);
        assert!(!cfg.exe_allowed("customgame.exe"));
    }

    #[cfg(feature = "inject")]
    #[test]
    fn toggle_inject_exe_adds_and_removes_sorted() {
        let mut s = Settings::default();
        s.toggle_inject_exe("wintools.exe");
        s.toggle_inject_exe("code.exe");
        assert_eq!(s.inject_allow_exe, vec!["code.exe", "wintools.exe"]);
        s.toggle_inject_exe("code.exe");
        assert_eq!(s.inject_allow_exe, vec!["wintools.exe"]);
    }
}
