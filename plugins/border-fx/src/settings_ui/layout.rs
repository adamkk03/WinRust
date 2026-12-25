//! Pure DPI-scaled card layout and hit-testing for BorderFX's settings window (debug/dev panel; schema mirrors
//! `border-fx.txt` so it folds cleanly into WinRust's future extension system).

use crate::config::{ButtonLayout, ButtonStyle, Effect};
use crate::presets::PRESETS;
use crate::settings::{
    ACTIVE_SWATCHES, INACTIVE_SWATCHES, Settings, T_AURORA, T_DARK_NATIVE, T_ENABLED, T_FOLLOW_STYLE, T_MAC_ALWAYS,
    T_MAC_COLORED, T_MATCH_APP_COLOR, T_MICA_TITLEBAR, T_REPLACE_TITLEBARS, T_SKIP_FULLSCREEN, T_STYLE_TITLEBAR,
    T_VSYNC_PACER,
};
#[cfg(feature = "inject")]
use crate::settings::{T_INJECT_ALL, T_INJECT_ENABLED, T_INJECT_TRUE_GLASS};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BoxI { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

impl BoxI {
    pub fn contains(self, x: i32, y: i32) -> bool { x >= self.l && x < self.r && y >= self.t && y < self.b }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepperId { BorderWidth, BorderRadius, Blur, Strength, BtnWidth, BtnHeight, BtnSpacing, BtnRadius, BtnMargin }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SwatchRole { Active, Secondary, Inactive }

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Hit {
    Toggle(usize),
    Step(StepperId, i32),
    Swatch(SwatchRole, u32),
    Theme(usize),
    Effect(Effect),
    ButtonStyle(ButtonStyle),
    ButtonLayout(ButtonLayout),
    SaveBtnPreset,
    LoadBtnPreset,
    #[cfg(feature = "inject")]
    AppToggle(String),
    OpenFile,
    Reset,
}

#[cfg(feature = "inject")]
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AppRow { pub exe: String, pub hooked: bool, pub allowed: bool, pub blocked: bool }

#[derive(Clone, Default, Debug)]
pub struct LiveInfo {
    #[cfg(feature = "inject")]
    pub dll_ok: bool,
    #[cfg(feature = "inject")]
    pub hooked_count: usize,
    #[cfg(feature = "inject")]
    pub apps: Vec<AppRow>,
}

pub struct CardBox {
    pub title: &'static str,
    pub badge: Option<String>,
    pub badge_ok: bool,
    pub header_y: i32,
    pub rect: BoxI,
}

pub struct Pill { pub rect: BoxI, pub label: &'static str, pub selected: bool, pub disabled: bool, pub hit: Hit }

pub enum ItemKind {
    Toggle { idx: usize, switch: BoxI },
    Stepper { id: StepperId, label: &'static str, value: u32, unit: &'static str, zero_auto: bool, minus: BoxI, plus: BoxI },
    Swatches { label: &'static str, role: SwatchRole, selected: u32, swatches: Vec<(BoxI, u32)> },
    Pills { label: Option<&'static str>, pills: Vec<Pill> },
    #[cfg(feature = "inject")]
    App(AppRow),
    #[cfg(feature = "inject")]
    Hint(&'static str),
}

pub struct Item { pub rect: BoxI, pub kind: ItemKind, pub dim: bool }

pub struct Layout {
    pub scale: f32,
    pub pad: i32,
    pub header_h: i32,
    pub cards: Vec<CardBox>,
    pub items: Vec<Item>,
    pub open_btn: BoxI,
    pub reset_btn: BoxI,
    pub content_h: i32,
}

pub fn clamp_scroll(scroll: i32, content_h: i32, view_h: i32) -> i32 {
    scroll.clamp(0, (content_h - view_h).max(0))
}

fn pill_grid(l: i32, r: i32, top: i32, pill_h: i32, gap: i32, cols: usize, entries: &[(&'static str, bool, bool, Hit)]) -> (Vec<Pill>, i32) {
    let rows = entries.len().div_ceil(cols);
    let pw = ((r - l - gap * (cols as i32 - 1)) / cols as i32).max(24);
    let mut out = Vec::with_capacity(entries.len());
    for (i, (label, selected, disabled, hit)) in entries.iter().enumerate() {
        let (col, row) = ((i % cols) as i32, (i / cols) as i32);
        let x = l + col * (pw + gap);
        let y = top + row * (pill_h + gap);
        out.push(Pill { rect: BoxI { l: x, t: y, r: x + pw, b: y + pill_h }, label, selected: *selected, disabled: *disabled, hit: hit.clone() });
    }
    let h = rows as i32 * pill_h + (rows as i32 - 1).max(0) * gap;
    (out, h)
}

pub fn build(w: i32, scale: f32, s: &Settings, live: &LiveInfo) -> Layout {
    let sc = |v: f32| (v * scale).round() as i32;
    let (pad, ip, row_h, sw_row_h) = (sc(16.0), sc(12.0), sc(34.0), sc(38.0));
    let (sw_w, sw_h, header_h, sec_h, card_gap) = (sc(38.0), sc(19.0), sc(52.0), sc(22.0), sc(12.0));
    let (card_l, card_r) = (pad, (w - pad).max(pad + sc(220.0)));
    let (item_l, item_r) = (card_l + ip, card_r - ip);

    let (mut cards, mut items, mut y) = (Vec::new(), Vec::new(), header_h);
    let mk_switch = |ry: i32| { let t = ry + (row_h - sw_h) / 2; BoxI { l: item_r - sw_w, t, r: item_r, b: t + sw_h } };
    let mk_step = |ry: i32| {
        let (btn, gap) = (sc(24.0), sc(44.0));
        let t = ry + (row_h - btn) / 2;
        let plus = BoxI { l: item_r - btn, t, r: item_r, b: t + btn };
        (BoxI { l: plus.l - gap - btn, t, r: plus.l - gap, b: t + btn }, plus)
    };
    let mk_swatches = |ry: i32, colors: &[u32]| {
        let (sz, gap) = (sc(18.0), sc(6.0));
        let mut x = item_r - (colors.len() as i32 * sz + (colors.len() as i32 - 1).max(0) * gap);
        let t = ry + (sw_row_h - sz) / 2;
        colors.iter().map(|&rgb| { let b = BoxI { l: x, t, r: x + sz, b: t + sz }; x += sz + gap; (b, rgb) }).collect()
    };

    // Card 1: Example Themes
    let (t_hdr, t_top) = (y, y + sec_h);
    y = t_top + sc(8.0);
    let theme_entries: Vec<_> = PRESETS.iter().enumerate().map(|(i, p)| (p.label, p.matches(s), false, Hit::Theme(i))).collect();
    let (tpills, th) = pill_grid(item_l, item_r, y, sc(26.0), sc(6.0), 4, &theme_entries);
    items.push(Item { rect: BoxI { l: card_l, t: t_top, r: card_r, b: y + th + sc(8.0) }, kind: ItemKind::Pills { label: None, pills: tpills }, dim: !s.enabled });
    y += th + sc(8.0);
    cards.push(CardBox { title: "THEMES", badge: None, badge_ok: false, header_y: t_hdr, rect: BoxI { l: card_l, t: t_top, r: card_r, b: y } });
    y += card_gap;

    // Card 2: Border & Effects
    let (c1_hdr, c1_top) = (y, y + sec_h);
    y = c1_top + sc(8.0);
    let eff_entries: Vec<_> = Effect::ALL.iter().map(|&e| (e.label(), s.effect == e, false, Hit::Effect(e))).collect();
    let (epills, eh) = pill_grid(item_l, item_r, y, sc(24.0), sc(5.0), 4, &eff_entries);
    items.push(Item { rect: BoxI { l: card_l, t: c1_top, r: card_r, b: y + eh + sc(6.0) }, kind: ItemKind::Pills { label: None, pills: epills }, dim: !s.enabled });
    y += eh + sc(6.0);
    for idx in [T_ENABLED, T_FOLLOW_STYLE, T_MATCH_APP_COLOR, T_AURORA] {
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim: !s.enabled && idx != T_ENABLED });
        y += row_h;
    }
    for (id, label, value, unit) in [
        (StepperId::BorderWidth, "Border width", s.width, "px"),
        (StepperId::BorderRadius, "Corner rounding", s.radius, "px"),
        (StepperId::Blur, "Halo blur", s.blur, "px"),
        (StepperId::Strength, "Effect strength", s.strength, "%"),
    ] {
        let (m, p) = mk_step(y);
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Stepper { id, label, value, unit, zero_auto: false, minus: m, plus: p }, dim: !s.enabled });
        y += row_h;
    }
    for (label, role, sel, pal, dim) in [
        ("Active colour", SwatchRole::Active, s.active_color, ACTIVE_SWATCHES.as_slice(), !s.enabled || s.follow_style),
        ("Secondary colour", SwatchRole::Secondary, s.secondary_color, ACTIVE_SWATCHES.as_slice(), !s.enabled || s.aurora),
        ("Inactive colour", SwatchRole::Inactive, s.inactive_color, INACTIVE_SWATCHES.as_slice(), !s.enabled || s.follow_style),
    ] {
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + sw_row_h }, kind: ItemKind::Swatches { label, role, selected: sel, swatches: mk_swatches(y, pal) }, dim });
        y += sw_row_h;
    }
    cards.push(CardBox { title: "BORDER & EFFECTS", badge: None, badge_ok: false, header_y: c1_hdr, rect: BoxI { l: card_l, t: c1_top, r: card_r, b: y } });
    y += card_gap;

    // Card 3: Title Bars & Buttons
    let (c2_hdr, c2_top) = (y, y + sec_h);
    y = c2_top;
    for idx in [T_REPLACE_TITLEBARS, T_STYLE_TITLEBAR, T_MICA_TITLEBAR, T_DARK_NATIVE, T_MAC_COLORED, T_MAC_ALWAYS] {
        let dim = !s.enabled || (!s.replace_titlebars && matches!(idx, T_STYLE_TITLEBAR | T_MICA_TITLEBAR | T_MAC_COLORED | T_MAC_ALWAYS)) || (!s.mac_colored_buttons && idx == T_MAC_ALWAYS);
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim });
        y += row_h;
    }
    let btn_dim = !s.enabled || !s.replace_titlebars;
    let bs_entries = [
        ("Glyphs", s.button_style == ButtonStyle::Windows, false, Hit::ButtonStyle(ButtonStyle::Windows)),
        ("macOS Dots", s.button_style == ButtonStyle::Mac, false, Hit::ButtonStyle(ButtonStyle::Mac)),
    ];
    let (bspills, _) = pill_grid(item_r - sc(180.0), item_r, y + (row_h - sc(24.0)) / 2, sc(24.0), sc(6.0), 2, &bs_entries);
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Pills { label: Some("Button kind"), pills: bspills }, dim: btn_dim });
    y += row_h;
    let bl_entries: Vec<_> = ButtonLayout::ALL.iter().map(|&bl| (bl.label(), s.button_layout == bl, false, Hit::ButtonLayout(bl))).collect();
    let (bpills, _) = pill_grid(item_r - sc(264.0), item_r, y + (row_h - sc(24.0)) / 2, sc(24.0), sc(4.0), 4, &bl_entries);
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Pills { label: Some("Buttons"), pills: bpills }, dim: btn_dim });
    y += row_h;
    for (id, label, value, zero_auto) in [
        (StepperId::BtnWidth, "Button width", s.btn.width, true),
        (StepperId::BtnHeight, "Button height", s.btn.height, true),
        (StepperId::BtnSpacing, "Button spacing", s.btn.spacing, false),
        (StepperId::BtnRadius, "Button corners", s.btn.radius, false),
        (StepperId::BtnMargin, "Right margin", s.btn.margin, false),
    ] {
        let (m, p) = mk_step(y);
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Stepper { id, label, value, unit: "px", zero_auto, minus: m, plus: p }, dim: btn_dim });
        y += row_h;
    }
    let save_entries = [
        ("Save button preset", false, false, Hit::SaveBtnPreset),
        ("Load saved preset", false, s.saved_btn.is_none(), Hit::LoadBtnPreset),
    ];
    let (spills, sh) = pill_grid(item_l, item_r, y + sc(4.0), sc(26.0), sc(8.0), 2, &save_entries);
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + sh + sc(10.0) }, kind: ItemKind::Pills { label: None, pills: spills }, dim: btn_dim });
    y += sh + sc(10.0);
    cards.push(CardBox { title: "TITLE BARS & BUTTONS", badge: None, badge_ok: false, header_y: c2_hdr, rect: BoxI { l: card_l, t: c2_top, r: card_r, b: y } });
    y += card_gap;

    // Card 4: Performance & Filters
    let (c3_hdr, c3_top) = (y, y + sec_h);
    y = c3_top;
    for idx in [T_SKIP_FULLSCREEN, T_VSYNC_PACER] {
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim: !s.enabled });
        y += row_h;
    }
    cards.push(CardBox { title: "PERFORMANCE & FILTERS", badge: None, badge_ok: false, header_y: c3_hdr, rect: BoxI { l: card_l, t: c3_top, r: card_r, b: y } });
    y += card_gap;

    // Card 5: DLL Injection (compiled only with `--features inject`)
    #[cfg(feature = "inject")]
    {
        let (c4_hdr, c4_top) = (y, y + sec_h);
        y = c4_top;
        let badge = Some(if live.dll_ok { format!("DLL ready · {} hooked", live.hooked_count) } else { "DLL missing".into() });
        for idx in [T_INJECT_ENABLED, T_INJECT_ALL, T_INJECT_TRUE_GLASS] {
            let dim = !s.enabled || (!s.inject_enabled && idx != T_INJECT_ENABLED);
            items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim });
            y += row_h;
        }
        let app_h = sc(28.0);
        if live.apps.is_empty() {
            items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + app_h }, kind: ItemKind::Hint("Open an app window to pick it for injection"), dim: true });
            y += app_h;
        } else {
            for app in &live.apps {
                let dim = !s.enabled || !s.inject_enabled || app.blocked;
                items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + app_h }, kind: ItemKind::App(app.clone()), dim });
                y += app_h;
            }
        }
        cards.push(CardBox { title: "DLL INJECTION (OPT-IN)", badge, badge_ok: live.dll_ok, header_y: c4_hdr, rect: BoxI { l: card_l, t: c4_top, r: card_r, b: y } });
        y += card_gap;
    }
    #[cfg(not(feature = "inject"))]
    let _ = live;

    let (btn_h, btn_gap) = (sc(32.0), sc(10.0));
    let half = (card_r - card_l - btn_gap) / 2;
    let open_btn = BoxI { l: card_l, t: y, r: card_l + half, b: y + btn_h };
    let reset_btn = BoxI { l: open_btn.r + btn_gap, t: y, r: card_r, b: y + btn_h };
    Layout { scale, pad, header_h, cards, items, open_btn, reset_btn, content_h: y + btn_h + pad }
}

pub fn hit(l: &Layout, x: i32, y: i32) -> Option<Hit> {
    if l.open_btn.contains(x, y) { return Some(Hit::OpenFile); }
    if l.reset_btn.contains(x, y) { return Some(Hit::Reset); }
    for item in &l.items {
        if !item.rect.contains(x, y) { continue; }
        return match &item.kind {
            ItemKind::Toggle { idx, .. } => Some(Hit::Toggle(*idx)),
            ItemKind::Stepper { id, minus, plus, .. } => {
                if minus.contains(x, y) { Some(Hit::Step(*id, -1)) } else if plus.contains(x, y) { Some(Hit::Step(*id, 1)) } else { None }
            }
            ItemKind::Swatches { role, swatches, .. } => swatches.iter().find(|(b, _)| b.contains(x, y)).map(|(_, rgb)| Hit::Swatch(*role, *rgb)),
            ItemKind::Pills { pills, .. } => pills.iter().find(|p| !p.disabled && p.rect.contains(x, y)).map(|p| p.hit.clone()),
            #[cfg(feature = "inject")]
            ItemKind::App(app) => (!app.blocked).then(|| Hit::AppToggle(app.exe.clone())),
            #[cfg(feature = "inject")]
            ItemKind::Hint(_) => None,
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_stepper_swatch_and_footer_hits_work() {
        let s = Settings::default();
        let l = build(420, 1.0, &s, &LiveInfo::default());
        let first_toggle = l.items.iter().find(|i| matches!(i.kind, ItemKind::Toggle { idx: T_ENABLED, .. })).unwrap().rect;
        assert_eq!(hit(&l, first_toggle.l + 20, first_toggle.t + 10), Some(Hit::Toggle(T_ENABLED)));
        assert_eq!(hit(&l, l.open_btn.l + 10, l.open_btn.t + 10), Some(Hit::OpenFile));
        assert_eq!(hit(&l, l.reset_btn.l + 10, l.reset_btn.t + 10), Some(Hit::Reset));

        let width_item = l.items.iter().find(|i| matches!(i.kind, ItemKind::Stepper { id: StepperId::BorderWidth, .. })).unwrap();
        if let ItemKind::Stepper { minus, plus, .. } = width_item.kind {
            assert_eq!(hit(&l, minus.l + 5, minus.t + 5), Some(Hit::Step(StepperId::BorderWidth, -1)));
            assert_eq!(hit(&l, plus.l + 5, plus.t + 5), Some(Hit::Step(StepperId::BorderWidth, 1)));
        }

        let active_item = l.items.iter().find(|i| matches!(i.kind, ItemKind::Swatches { role: SwatchRole::Active, .. })).unwrap();
        if let ItemKind::Swatches { ref swatches, .. } = active_item.kind {
            let (b, rgb) = swatches[1];
            assert_eq!(hit(&l, b.l + 5, b.t + 5), Some(Hit::Swatch(SwatchRole::Active, rgb)));
        }
    }

    #[test]
    fn scroll_clamps_to_content_range() {
        assert_eq!(clamp_scroll(-20, 700, 500), 0);
        assert_eq!(clamp_scroll(150, 700, 500), 150);
        assert_eq!(clamp_scroll(400, 700, 500), 200);
        assert_eq!(clamp_scroll(50, 300, 500), 0);
    }

    #[cfg(feature = "inject")]
    #[test]
    fn blocked_apps_ignore_clicks_while_normal_apps_toggle() {
        let s = Settings::default();
        let live = LiveInfo {
            dll_ok: true,
            hooked_count: 1,
            apps: vec![
                AppRow { exe: "wintools.exe".into(), hooked: true, allowed: true, blocked: false },
                AppRow { exe: "valorant.exe".into(), hooked: false, allowed: false, blocked: true },
            ],
        };
        let l = build(420, 1.0, &s, &live);
        let app_items: Vec<&Item> = l.items.iter().filter(|i| matches!(i.kind, ItemKind::App(_))).collect();
        assert_eq!(hit(&l, app_items[0].rect.l + 20, app_items[0].rect.t + 10), Some(Hit::AppToggle("wintools.exe".into())));
        assert_eq!(hit(&l, app_items[1].rect.l + 20, app_items[1].rect.t + 10), None);
    }
}
