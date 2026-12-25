//! Pure DPI-scaled card layout and hit-testing for BorderFX's settings window.
//!
//! No Win32 calls live here so geometry, hit-testing and scroll clamping are unit-tested on any host. The layout
//! mirrors WinRust's `rust-settings` card aesthetic so the schema and sections fold cleanly into WinRust's future
//! extension system.

use crate::config::ButtonLayout;
use crate::settings::{
    ACTIVE_SWATCHES, INACTIVE_SWATCHES, Settings, T_DARK_NATIVE, T_ENABLED, T_FOLLOW_STYLE, T_MAC_ALWAYS,
    T_MAC_COLORED, T_MATCH_APP_COLOR, T_REPLACE_TITLEBARS, T_SKIP_FULLSCREEN, T_VSYNC_PACER,
};
#[cfg(feature = "inject")]
use crate::settings::{T_INJECT_ALL, T_INJECT_ENABLED};

/// Screen/content rectangle in physical px (document coordinates, before subtracting scroll).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BoxI {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl BoxI {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
}

/// Which numeric stepper row was hovered or clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StepperId { BorderWidth, BorderRadius, BtnWidth, BtnHeight, BtnSpacing, BtnRadius }

/// What the user hovered or clicked.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Hit {
    Toggle(usize),
    Step(StepperId, i32),
    ActiveColor(u32),
    InactiveColor(u32),
    ButtonLayout(ButtonLayout),
    #[cfg(feature = "inject")]
    AppToggle(String),
    OpenFile,
    Reset,
}

/// Live status of one app exe shown in the DLL Injection card.
#[cfg(feature = "inject")]
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AppRow {
    pub exe: String,
    pub hooked: bool,
    pub allowed: bool,
    pub blocked: bool,
}

/// Live injection snapshot passed into the layout builder.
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

pub enum ItemKind {
    Toggle { idx: usize, switch: BoxI },
    Stepper { id: StepperId, label: &'static str, value: u32, unit: &'static str, zero_auto: bool, minus: BoxI, plus: BoxI },
    Swatches { label: &'static str, selected: u32, swatches: Vec<(BoxI, u32)>, is_active: bool },
    Segments { label: &'static str, selected: ButtonLayout, pills: Vec<(BoxI, ButtonLayout)> },
    #[cfg(feature = "inject")]
    App(AppRow),
    #[cfg(feature = "inject")]
    Hint(&'static str),
}

pub struct Item {
    pub rect: BoxI,
    pub kind: ItemKind,
    pub dim: bool,
}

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
    let max_s = (content_h - view_h).max(0);
    scroll.clamp(0, max_s)
}

pub fn build(w: i32, scale: f32, s: &Settings, live: &LiveInfo) -> Layout {
    let sc = |v: f32| (v * scale).round() as i32;
    let pad = sc(16.0);
    let inner_pad = sc(12.0);
    let row_h = sc(36.0);
    let swatch_row_h = sc(40.0);
    let sw_w = sc(40.0);
    let sw_h = sc(20.0);
    let header_h = sc(54.0);
    let sec_h = sc(24.0);
    let card_gap = sc(14.0);

    let mut cards = Vec::new();
    let mut items = Vec::new();
    let mut y = header_h;

    let card_l = pad;
    let card_r = (w - pad).max(card_l + sc(200.0));
    let item_l = card_l + inner_pad;
    let item_r = card_r - inner_pad;

    let mk_switch = |row_y: i32| {
        let t = row_y + (row_h - sw_h) / 2;
        BoxI { l: item_r - sw_w, t, r: item_r, b: t + sw_h }
    };
    let mk_stepper = |row_y: i32| {
        let btn = sc(24.0);
        let gap = sc(42.0);
        let t = row_y + (row_h - btn) / 2;
        let plus = BoxI { l: item_r - btn, t, r: item_r, b: t + btn };
        let minus = BoxI { l: plus.l - gap - btn, t, r: plus.l - gap, b: t + btn };
        (minus, plus)
    };
    let mk_swatches = |row_y: i32, colors: &[u32]| {
        let (sz, gap) = (sc(18.0), sc(6.0));
        let total = colors.len() as i32 * sz + (colors.len() as i32 - 1).max(0) * gap;
        let (mut x, t) = (item_r - total, row_y + (swatch_row_h - sz) / 2);
        colors.iter().map(|&rgb| {
            let b = BoxI { l: x, t, r: x + sz, b: t + sz };
            x += sz + gap;
            (b, rgb)
        }).collect()
    };

    // Card 1: Appearance
    let (c1_hdr, c1_top) = (y, y + sec_h);
    y = c1_top;
    for idx in [T_ENABLED, T_FOLLOW_STYLE, T_MATCH_APP_COLOR] {
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim: !s.enabled && idx != T_ENABLED });
        y += row_h;
    }
    let (wm, wp) = mk_stepper(y);
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Stepper { id: StepperId::BorderWidth, label: "Border width", value: s.width, unit: "px", zero_auto: false, minus: wm, plus: wp }, dim: !s.enabled });
    y += row_h;
    let (rm, rp) = mk_stepper(y);
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Stepper { id: StepperId::BorderRadius, label: "Corner rounding", value: s.radius, unit: "px", zero_auto: false, minus: rm, plus: rp }, dim: !s.enabled });
    y += row_h;
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + swatch_row_h }, kind: ItemKind::Swatches { label: "Active colour", selected: s.active_color, swatches: mk_swatches(y, &ACTIVE_SWATCHES), is_active: true }, dim: !s.enabled || s.follow_style });
    y += swatch_row_h;
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + swatch_row_h }, kind: ItemKind::Swatches { label: "Inactive colour", selected: s.inactive_color, swatches: mk_swatches(y, &INACTIVE_SWATCHES), is_active: false }, dim: !s.enabled || s.follow_style });
    y += swatch_row_h;
    cards.push(CardBox { title: "APPEARANCE", badge: None, badge_ok: false, header_y: c1_hdr, rect: BoxI { l: card_l, t: c1_top, r: card_r, b: y } });
    y += card_gap;

    // Card 2: Title Bars
    let (c2_hdr, c2_top) = (y, y + sec_h);
    y = c2_top;
    for idx in [T_REPLACE_TITLEBARS, T_DARK_NATIVE, T_MAC_COLORED, T_MAC_ALWAYS] {
        let dim = !s.enabled
            || (!s.replace_titlebars && (idx == T_MAC_COLORED || idx == T_MAC_ALWAYS))
            || (!s.mac_colored_buttons && idx == T_MAC_ALWAYS);
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim });
        y += row_h;
    }
    let (pill_h, pill_gap, pill_w) = (sc(24.0), sc(5.0), sc(62.0));
    let mut px = item_r - (ButtonLayout::ALL.len() as i32 * pill_w + (ButtonLayout::ALL.len() as i32 - 1) * pill_gap);
    let pt = y + (row_h - pill_h) / 2;
    let pills = ButtonLayout::ALL.iter().map(|&bl| {
        let b = BoxI { l: px, t: pt, r: px + pill_w, b: pt + pill_h };
        px += pill_w + pill_gap;
        (b, bl)
    }).collect();
    let btn_dim = !s.enabled || !s.replace_titlebars;
    items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Segments { label: "Buttons", selected: s.button_layout, pills }, dim: btn_dim });
    y += row_h;
    for (id, label, value, zero_auto) in [
        (StepperId::BtnWidth, "Button width", s.btn.width, true),
        (StepperId::BtnHeight, "Button height", s.btn.height, true),
        (StepperId::BtnSpacing, "Button spacing", s.btn.spacing, false),
        (StepperId::BtnRadius, "Button corners", s.btn.radius, false),
    ] {
        let (m, p) = mk_stepper(y);
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Stepper { id, label, value, unit: "px", zero_auto, minus: m, plus: p }, dim: btn_dim });
        y += row_h;
    }
    cards.push(CardBox { title: "TITLE BARS & BUTTONS", badge: None, badge_ok: false, header_y: c2_hdr, rect: BoxI { l: card_l, t: c2_top, r: card_r, b: y } });
    y += card_gap;

    // Card 3: Performance & Filters
    let (c3_hdr, c3_top) = (y, y + sec_h);
    y = c3_top;
    for idx in [T_SKIP_FULLSCREEN, T_VSYNC_PACER] {
        items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim: !s.enabled });
        y += row_h;
    }
    cards.push(CardBox { title: "PERFORMANCE & FILTERS", badge: None, badge_ok: false, header_y: c3_hdr, rect: BoxI { l: card_l, t: c3_top, r: card_r, b: y } });
    y += card_gap;

    // Card 4: DLL Injection (compiled only with `--features inject`)
    #[cfg(feature = "inject")]
    {
        let (c4_hdr, c4_top) = (y, y + sec_h);
        y = c4_top;
        let badge = Some(if live.dll_ok { format!("DLL ready · {} hooked", live.hooked_count) } else { "DLL missing".into() });
        for idx in [T_INJECT_ENABLED, T_INJECT_ALL] {
            let dim = !s.enabled || (!s.inject_enabled && idx == T_INJECT_ALL);
            items.push(Item { rect: BoxI { l: card_l, t: y, r: card_r, b: y + row_h }, kind: ItemKind::Toggle { idx, switch: mk_switch(y) }, dim });
            y += row_h;
        }
        let app_h = sc(30.0);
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

    // Footer action buttons
    let btn_h = sc(32.0);
    let btn_gap = sc(10.0);
    let half = (card_r - card_l - btn_gap) / 2;
    let open_btn = BoxI { l: card_l, t: y, r: card_l + half, b: y + btn_h };
    let reset_btn = BoxI { l: open_btn.r + btn_gap, t: y, r: card_r, b: y + btn_h };
    let _ = item_l;
    let content_h = y + btn_h + pad;

    Layout { scale, pad, header_h, cards, items, open_btn, reset_btn, content_h }
}

/// Hit-tests `(x, y)` in document coordinates (caller adds `scroll` to client `y`).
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
            ItemKind::Swatches { swatches, is_active, .. } => swatches
                .iter()
                .find(|(b, _)| b.contains(x, y))
                .map(|(_, rgb)| if *is_active { Hit::ActiveColor(*rgb) } else { Hit::InactiveColor(*rgb) }),
            ItemKind::Segments { pills, .. } => pills.iter().find(|(b, _)| b.contains(x, y)).map(|(_, bl)| Hit::ButtonLayout(*bl)),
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
        let first = l.items[0].rect;
        assert_eq!(hit(&l, first.l + 20, first.t + 10), Some(Hit::Toggle(T_ENABLED)));
        assert_eq!(hit(&l, l.open_btn.l + 10, l.open_btn.t + 10), Some(Hit::OpenFile));
        assert_eq!(hit(&l, l.reset_btn.l + 10, l.reset_btn.t + 10), Some(Hit::Reset));

        let width_item = l.items.iter().find(|i| matches!(i.kind, ItemKind::Stepper { id: StepperId::BorderWidth, .. })).unwrap();
        if let ItemKind::Stepper { minus, plus, .. } = width_item.kind {
            assert_eq!(hit(&l, minus.l + 5, minus.t + 5), Some(Hit::Step(StepperId::BorderWidth, -1)));
            assert_eq!(hit(&l, plus.l + 5, plus.t + 5), Some(Hit::Step(StepperId::BorderWidth, 1)));
        }

        let active_item = l.items.iter().find(|i| matches!(i.kind, ItemKind::Swatches { is_active: true, .. })).unwrap();
        if let ItemKind::Swatches { ref swatches, .. } = active_item.kind {
            let (b, rgb) = swatches[1];
            assert_eq!(hit(&l, b.l + 5, b.t + 5), Some(Hit::ActiveColor(rgb)));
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
