//! BorderFX configuration: the border look and the window filters.
//!
//! The source of truth is `%ProgramData%\WinRust\border-fx.toml`, a hand-editable UTF-8 file
//! that is hot-reloaded while border-fx runs. A missing or broken file falls back to [`Config::default`],
//! which is the "Win11" preset (subtle 8 px rounded accent border).

/// Which effect paints the border. Each maps to an `effects::Effect` impl in later milestones.
///
/// The non-`Solid` variants and the `parse`/`name` helpers are the config/theme surface that M2-M4
/// consume (Direct2D paint, TOML parsing, share codes); M1 only constructs the default, so they are
/// allowed to be unused until then.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Effect { #[default] Solid, Gradient, Glow, Shadow, Glass, Pulse, Rainbow }

impl Effect {
    pub const ALL: [Effect; 7] = [
        Effect::Solid, Effect::Gradient, Effect::Glow, Effect::Shadow, Effect::Glass, Effect::Pulse, Effect::Rainbow,
    ];
    pub fn parse(s: &str) -> Effect {
        match s.trim().to_ascii_lowercase().as_str() {
            "gradient" => Effect::Gradient, "glow" => Effect::Glow, "shadow" => Effect::Shadow,
            "glass" => Effect::Glass, "pulse" => Effect::Pulse, "rainbow" => Effect::Rainbow,
            _ => Effect::Solid,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Effect::Solid => "solid", Effect::Gradient => "gradient", Effect::Glow => "glow",
            Effect::Shadow => "shadow", Effect::Glass => "glass", Effect::Pulse => "pulse", Effect::Rainbow => "rainbow",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Effect::Solid => "Solid", Effect::Gradient => "Gradient", Effect::Glow => "Glow",
            Effect::Shadow => "Shadow", Effect::Glass => "Glass", Effect::Pulse => "Pulse", Effect::Rainbow => "Rainbow",
        }
    }
    pub fn animated(self) -> bool {
        matches!(self, Effect::Pulse | Effect::Rainbow)
    }
}

/// The painted look of the border.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Border {
    pub effect: Effect,
    /// Corner radius in logical px (0 = square). Scaled by the owner window's monitor DPI at paint time.
    pub radius: f32,
    /// Stroke width in logical px.
    pub width: f32,
    /// 0xRRGGBB primary border colour on the focused window.
    pub active: u32,
    /// 0xRRGGBB secondary colour for Gradient / Glow / Glass / Pulse.
    pub secondary: u32,
    /// 0xRRGGBB border colour on background windows.
    pub inactive: u32,
    /// Gradient angle in degrees (default 135 = top-left to bottom-right).
    pub angle: f32,
    /// Use WinRust's 4-corner `rust-settings` Aurora palette for Gradient / Glass / Glow.
    pub aurora: bool,
    /// Glow/shadow halo radius in logical px.
    pub blur: f32,
    /// Glow/shadow/glass strength 0.0..=1.0.
    pub strength: f32,
    /// Take `active` / `inactive` from the WinRust style (its accent and line colours) instead of the two values above.
    pub follow_style: bool,
    /// For custom-chrome apps (Steam, Discord, Chrome, VS Code) whose title bar we don't replace, sample the app's own
    /// top-bar colour automatically so the border blends with the app instead of clashing with WinRust's colour.
    pub match_app_color: bool,
}

impl Default for Border {
    fn default() -> Self {
        Border {
            effect: Effect::Solid, radius: 8.0, width: 2.0, active: 0x161618, secondary: 0x8B5CF6,
            inactive: 0x161618, angle: 135.0, aurora: false, blur: 14.0, strength: 0.8,
            follow_style: true, match_app_color: true,
        }
    }
}

/// How the caption buttons look.
///
/// `parse`/`name` and the full `MacColor::Never` are the TOML surface M4 reads; the tray settings use bool toggles,
/// so they are allowed to be unused until then.
#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ButtonStyle { #[default] Windows, Mac }

#[allow(dead_code)]
impl ButtonStyle {
    pub fn parse(s: &str) -> ButtonStyle {
        if s.trim().eq_ignore_ascii_case("mac") { ButtonStyle::Mac } else { ButtonStyle::Windows }
    }
    pub fn name(self) -> &'static str {
        match self { ButtonStyle::Windows => "windows", ButtonStyle::Mac => "mac" }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MacColor { #[default] Always, OnHover, Never }

#[allow(dead_code)]
impl MacColor {
    pub fn parse(s: &str) -> MacColor {
        match s.trim().to_ascii_lowercase().as_str() {
            "hover" | "on_hover" => MacColor::OnHover, "never" => MacColor::Never, _ => MacColor::Always,
        }
    }
    pub fn name(self) -> &'static str {
        match self { MacColor::Always => "always", MacColor::OnHover => "hover", MacColor::Never => "never" }
    }
}

/// Placement & visual style preset for caption buttons (switchable live in Settings).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ButtonLayout { Native, #[default] Centered, Classic, Compact }

/// User-tunable caption button dimensions (logical px; `0` width/height = auto-fit).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ButtonMetrics { pub width: u32, pub height: u32, pub spacing: u32, pub radius: u32, pub margin: u32 }

impl Default for ButtonMetrics { fn default() -> Self { ButtonLayout::default().preset() } }

impl ButtonLayout {
    pub const ALL: [ButtonLayout; 4] = [ButtonLayout::Native, ButtonLayout::Centered, ButtonLayout::Classic, ButtonLayout::Compact];
    pub fn parse(s: &str) -> ButtonLayout {
        match s.trim().to_ascii_lowercase().as_str() {
            "native" | "flush" => ButtonLayout::Native,
            "classic" => ButtonLayout::Classic,
            "compact" => ButtonLayout::Compact,
            _ => ButtonLayout::Centered,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            ButtonLayout::Native => "native", ButtonLayout::Centered => "centered",
            ButtonLayout::Classic => "classic", ButtonLayout::Compact => "compact",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ButtonLayout::Native => "Native", ButtonLayout::Centered => "Centered",
            ButtonLayout::Classic => "Classic", ButtonLayout::Compact => "Compact",
        }
    }
    /// Curated `(width, height, spacing, radius)` defaults applied when picking a preset.
    pub fn preset(self) -> ButtonMetrics {
        match self {
            ButtonLayout::Native => ButtonMetrics { width: 0, height: 0, spacing: 0, radius: 0, margin: 0 },
            ButtonLayout::Centered => ButtonMetrics { width: 28, height: 20, spacing: 6, radius: 7, margin: 7 },
            ButtonLayout::Classic => ButtonMetrics { width: 38, height: 22, spacing: 6, radius: 6, margin: 6 },
            ButtonLayout::Compact => ButtonMetrics { width: 36, height: 18, spacing: 8, radius: 6, margin: 5 },
        }
    }
}

/// The title bar BorderFX draws over a window's own one (only where the app has a standard, system-drawn title bar).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Caption {
    /// Replace standard title bars with the WinRust-styled one.
    pub enabled: bool,
    /// Extend the active border effect (Aurora, Gradient, Glow, Glass, Pulse, Rainbow) onto replaced title bars.
    pub style_titlebar: bool,
    /// Sample and blur the desktop (or live) wallpaper behind replaced title bars for opaque Windows 11–style Mica.
    pub mica_titlebar: bool,
    /// Switch standard title bars to Windows' dark mode underneath (what shows while a window is dragged).
    pub dark_native: bool,
    /// Windows-11 glyph buttons or macOS traffic-light dots.
    pub button_style: ButtonStyle,
    /// Placement & visual style preset for caption buttons.
    pub button_layout: ButtonLayout,
    /// Tunable width, height, spacing and corner radius of the caption buttons.
    pub button_metrics: ButtonMetrics,
    /// For the macOS dots: when the colour shows.
    pub mac_color: MacColor,
    /// Keep the Windows button shape and glyph, but fill each with its macOS traffic-light colour.
    pub mac_colored_buttons: bool,
    /// When `mac_colored_buttons` is on: colour every button at rest (not only on hover); hover is a shade darker.
    pub mac_always_colored: bool,
}

impl Default for Caption {
    fn default() -> Self {
        let button_layout = ButtonLayout::default();
        Caption {
            enabled: true, style_titlebar: true, mica_titlebar: true, dark_native: true,
            button_style: ButtonStyle::Windows, button_layout, button_metrics: button_layout.preset(),
            mac_color: MacColor::Always, mac_colored_buttons: false, mac_always_colored: false,
        }
    }
}

/// Which windows get a border.
#[derive(Clone, PartialEq, Debug)]
pub struct Filters {
    /// Skip any window that covers its whole monitor (games, video players) to avoid flicker / frame cost.
    pub skip_fullscreen: bool,
    /// Lower-cased exe names that never get a border (anti-cheat, exclusive-fullscreen games).
    pub deny_exe: Vec<String>,
    /// If non-empty, ONLY these lower-cased exe names get a border.
    pub allow_exe: Vec<String>,
}

impl Default for Filters {
    fn default() -> Self {
        Filters {
            skip_fullscreen: true,
            deny_exe: vec!["easyanticheat.exe".into(), "vgtray.exe".into(), "valorant.exe".into()],
            allow_exe: Vec::new(),
        }
    }
}

/// Opt-in per-app DLL injection for perfect resize glue (M3.8). OFF by default and never applied to anti-cheat/games
/// (`Filters::deny_exe`) or protected/system processes (`inject::protected`). See `project/planning/INJECTION.md`.
/// Off by default: `enabled` is false, both lists empty (the derived `Default`), so nothing is ever injected until the
/// user turns it on and names an app. Only present under the optional `inject` feature.
#[cfg(feature = "inject")]
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Inject {
    /// Master switch for injection. When false, no process is ever injected (the default, the overlay-only behaviour).
    pub enabled: bool,
    /// When true (and `enabled`), inject every allowed non-protected, non-denied app instead of only `allow_exe`.
    pub inject_all: bool,
    /// Strip native Win32 caption chrome inside hooked apps and apply real-time DWM behind-window glass blur.
    pub true_glass: bool,
    /// Lower-cased exe names allowed to be injected. Empty + `!inject_all` = nothing is injected.
    pub allow_exe: Vec<String>,
    /// If set, inject ONLY this one lower-cased exe and ignore `allow_exe`/`inject_all` -- the single-app test mode.
    pub test_exe: Option<String>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    /// The master switch: when false, BorderFX puts nothing on any window.
    pub enabled: bool,
    /// Drive non-injected resizes at monitor refresh via `DwmFlush` while dragging (0% CPU when idle).
    pub vsync_pacer: bool,
    pub border: Border,
    pub caption: Caption,
    pub filters: Filters,
    /// The injection policy; only compiled in under the optional `inject` feature.
    #[cfg(feature = "inject")]
    pub inject: Inject,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: true, vsync_pacer: true, border: Border::default(), caption: Caption::default(),
            filters: Filters::default(),
            #[cfg(feature = "inject")]
            inject: Inject::default(),
        }
    }
}

impl Config {
    /// The default config with the saved [`Settings`] laid over it.
    pub fn load() -> Config {
        let mut cfg = Config::default();
        crate::store::load().apply_to(&mut cfg);
        cfg
    }

    /// Whether an app with this (already lower-cased) exe name is allowed a border by the exe filters.
    pub fn exe_allowed(&self, exe_lower: &str) -> bool {
        if self.filters.deny_exe.iter().any(|d| d == exe_lower) {
            return false;
        }
        self.filters.allow_exe.is_empty() || self.filters.allow_exe.iter().any(|a| a == exe_lower)
    }

    /// Whether this (already lower-cased) exe name should be DLL-injected for in-frame resize (M3.8). The gates, in
    /// order: injection must be enabled; a hard-protected process is never injected; the border deny-list
    /// (anti-cheat/games) is honoured and cannot be overridden; a set `test_exe` narrows to exactly one app;
    /// otherwise the exe must be in `allow_exe` (empty => nothing). This is the pure policy; the runtime adds the
    /// elevation/UIPI and open-rights checks that need the live process.
    ///
    /// Consumed by the injector in M3.8.3; unit-tested already, so allowed to be unused until the injector lands.
    #[cfg(feature = "inject")]
    #[allow(dead_code)]
    pub fn should_inject(&self, exe_lower: &str) -> bool {
        if !self.inject.enabled || crate::inject::protected::is_protected_exe(exe_lower) {
            return false;
        }
        if self.filters.deny_exe.iter().any(|d| d == exe_lower) {
            return false;
        }
        match &self.inject.test_exe {
            Some(t) => t == exe_lower,
            None => self.inject.inject_all || self.inject.allow_exe.iter().any(|a| a == exe_lower),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_round_trips_and_defaults_to_solid() {
        for e in [Effect::Solid, Effect::Gradient, Effect::Glow, Effect::Shadow, Effect::Glass, Effect::Pulse, Effect::Rainbow] {
            assert_eq!(Effect::parse(e.name()), e);
        }
        assert_eq!(Effect::parse("nonsense"), Effect::Solid);
        assert_eq!(Effect::parse("GLOW"), Effect::Glow);
    }

    #[test]
    fn default_is_the_win11_preset() {
        let c = Config::default();
        assert_eq!(c.border.radius, 8.0);
        assert_eq!(c.border.effect, Effect::Solid);
        assert!(c.filters.skip_fullscreen);
    }

    #[test]
    fn deny_list_blocks_even_when_allow_is_empty() {
        let c = Config::default();
        assert!(!c.exe_allowed("valorant.exe")); // on the default deny list
        assert!(c.exe_allowed("notepad.exe")); // allow empty => everything else passes
    }

    #[test]
    fn allow_list_restricts_to_named_exes() {
        let mut c = Config::default();
        c.filters.allow_exe = vec!["chrome.exe".into()];
        assert!(c.exe_allowed("chrome.exe"));
        assert!(!c.exe_allowed("notepad.exe"));
    }

    #[cfg(feature = "inject")]
    #[test]
    fn injection_is_off_by_default() {
        let c = Config::default();
        assert!(!c.inject.enabled);
        assert!(!c.should_inject("notepad.exe"), "nothing is injected while disabled");
    }

    #[cfg(feature = "inject")]
    #[test]
    fn injection_needs_an_explicit_allow_or_test_exe() {
        let mut c = Config::default();
        c.inject.enabled = true;
        assert!(!c.should_inject("notepad.exe"), "enabled but no allow/test list => nothing");
        c.inject.allow_exe = vec!["notepad.exe".into()];
        assert!(c.should_inject("notepad.exe"));
        assert!(!c.should_inject("chrome.exe"));
    }

    #[cfg(feature = "inject")]
    #[test]
    fn test_exe_narrows_to_exactly_one_app() {
        let mut c = Config::default();
        c.inject.enabled = true;
        c.inject.allow_exe = vec!["chrome.exe".into(), "code.exe".into()];
        c.inject.test_exe = Some("notepad.exe".into());
        assert!(c.should_inject("notepad.exe"));
        assert!(!c.should_inject("chrome.exe"), "test_exe overrides the allow list");
    }

    #[cfg(feature = "inject")]
    #[test]
    fn deny_list_and_protected_win_over_any_injection_request() {
        let mut c = Config::default();
        c.inject.enabled = true;
        c.inject.allow_exe = vec!["valorant.exe".into(), "dwm.exe".into()];
        c.inject.test_exe = Some("dwm.exe".into());
        assert!(!c.should_inject("valorant.exe"), "anti-cheat/game deny-list is never overridden");
        assert!(!c.should_inject("dwm.exe"), "protected process is never injected, even as test_exe");
        c.inject.test_exe = None;
        c.inject.inject_all = true;
        assert!(c.should_inject("notepad.exe"), "inject_all injects ordinary apps");
        assert!(!c.should_inject("valorant.exe"), "inject_all still honours deny_exe");
        assert!(!c.should_inject("dwm.exe"), "inject_all still honours protected list");
    }
}
