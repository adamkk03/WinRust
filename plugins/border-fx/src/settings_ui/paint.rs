//! Two-pass WinRust-style painter for the settings window: Direct2D shapes first (`draw_shapes`), then DirectWrite
//! text (`draw_text`) after the Direct2D pass ends so nested `BindDC`/`BeginDraw` calls never drop text.

use super::layout::{BoxI, Hit, ItemKind, Layout, SwatchRole};
use crate::caption::text_opaque as text;
use crate::paint::{Box2, Canvas};
use crate::settings::{Settings, TOGGLES};
use crate::theme::{self, Colors};
use windows_sys::Win32::Foundation::RECT;
#[cfg(feature = "inject")]
use windows_sys::Win32::Graphics::Gdi::DT_END_ELLIPSIS;
use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, HDC};

const GREEN: u32 = 0x22C55E;
const AMBER: u32 = 0xF59E0B;

fn box2(b: BoxI, scroll: i32) -> Box2 {
    Box2 { l: b.l as f32, t: (b.t - scroll) as f32, r: b.r as f32, b: (b.b - scroll) as f32 }
}

fn rect(l: i32, t: i32, r: i32, b: i32) -> RECT {
    RECT { left: l, top: t, right: r, bottom: b }
}

/// Pass 1: cards, hover fills, switches, steppers, colour swatches, footer buttons, and scrollbar (Direct2D).
pub fn draw_shapes(cv: &Canvas, w: i32, h: i32, scroll: i32, l: &Layout, s: &Settings, hot: Option<&Hit>, c: &Colors) {
    let sc = |v: f32| v * l.scale;
    let card_bg = theme::mix(c.bg, c.line, 0.28);
    let card_r = sc(8.0);
    let btn_r = sc(6.0);

    // Card panels
    for card in &l.cards {
        let _ = cv.fill_round(box2(card.rect, scroll), card_r, 0xFF00_0000 | card_bg);
    }

    // Items inside cards
    for item in &l.items {
        let r = item.rect;
        if r.b - scroll < 0 || r.t - scroll > h {
            continue;
        }
        match &item.kind {
            ItemKind::Toggle { idx, switch } => {
                if hot == Some(&Hit::Toggle(*idx)) {
                    let _ = cv.fill_round(box2(r, scroll), sc(5.0), 0xFF00_0000 | c.hover);
                }
                draw_switch(cv, *switch, scroll, TOGGLES[*idx].read(s), item.dim, c);
            }
            ItemKind::Stepper { id, minus, plus, .. } => {
                let hm = hot == Some(&Hit::Step(*id, -1));
                let hp = hot == Some(&Hit::Step(*id, 1));
                let _ = cv.fill_round(box2(*minus, scroll), sc(5.0), 0xFF00_0000 | if hm { c.pressed } else { c.hover });
                let _ = cv.fill_round(box2(*plus, scroll), sc(5.0), 0xFF00_0000 | if hp { c.pressed } else { c.hover });
            }
            ItemKind::Swatches { role, selected, swatches, .. } => {
                let show_sel = match role {
                    SwatchRole::Secondary => !s.aurora,
                    _ => !s.follow_style,
                };
                for &(sb, rgb) in swatches {
                    let hit_this = hot == Some(&Hit::Swatch(*role, rgb));
                    let chosen = show_sel && *selected == rgb;
                    if chosen || hit_this {
                        let ring = Box2 {
                            l: sb.l as f32 - sc(2.0),
                            t: (sb.t - scroll) as f32 - sc(2.0),
                            r: sb.r as f32 + sc(2.0),
                            b: (sb.b - scroll) as f32 + sc(2.0),
                        };
                        let ring_col = if chosen { 0xFFFF_FFFF } else { 0xFF00_0000 | c.text };
                        let _ = cv.fill_round(ring, sc(11.0), ring_col);
                    }
                    let fill = if item.dim { theme::mix(rgb, card_bg, 0.45) } else { rgb };
                    let _ = cv.fill_round(box2(sb, scroll), sc(9.0), 0xFF00_0000 | fill);
                }
            }
            ItemKind::Pills { pills, .. } => {
                for p in pills {
                    let hovered = !p.disabled && hot == Some(&p.hit);
                    let fill = if p.selected {
                        if item.dim { theme::mix(c.accent, c.bg, 0.5) } else { c.accent }
                    } else if p.disabled {
                        theme::mix(c.hover, card_bg, 0.5)
                    } else if hovered {
                        c.pressed
                    } else {
                        c.hover
                    };
                    let _ = cv.fill_round(box2(p.rect, scroll), sc(5.0), 0xFF00_0000 | fill);
                }
            }
            #[cfg(feature = "inject")]
            ItemKind::App(app) => {
                if !app.blocked && hot == Some(&Hit::AppToggle(app.exe.clone())) {
                    let _ = cv.fill_round(box2(r, scroll), sc(5.0), 0xFF00_0000 | c.hover);
                }
                let dot = sc(7.0);
                let cx = r.l as f32 + sc(16.0);
                let cy = (r.t + r.b) as f32 / 2.0 - scroll as f32;
                let dot_col = if app.blocked {
                    c.line
                } else if app.hooked {
                    GREEN
                } else if app.allowed || s.inject_all {
                    c.accent
                } else {
                    c.line
                };
                let _ = cv.fill_round(Box2 { l: cx - dot / 2.0, t: cy - dot / 2.0, r: cx + dot / 2.0, b: cy + dot / 2.0 }, dot / 2.0, 0xFF00_0000 | dot_col);
            }
            #[cfg(feature = "inject")]
            ItemKind::Hint(_) => {}
        }
    }

    // Footer buttons
    let open_bg = if hot == Some(&Hit::OpenFile) { c.pressed } else { c.hover };
    let reset_bg = if hot == Some(&Hit::Reset) { c.pressed } else { c.hover };
    let _ = cv.fill_round(box2(l.open_btn, scroll), btn_r, 0xFF00_0000 | open_bg);
    let _ = cv.fill_round(box2(l.reset_btn, scroll), btn_r, 0xFF00_0000 | reset_bg);

    // Slim scrollbar thumb when scrollable
    if l.content_h > h && h > 0 {
        let track_h = h as f32 - sc(12.0);
        let thumb_h = (track_h * (h as f32 / l.content_h as f32)).max(sc(28.0));
        let max_s = (l.content_h - h) as f32;
        let thumb_y = sc(6.0) + (track_h - thumb_h) * (scroll as f32 / max_s);
        let sw = sc(4.0);
        let bar = Box2 { l: w as f32 - sw - sc(3.0), t: thumb_y, r: w as f32 - sc(3.0), b: thumb_y + thumb_h };
        let _ = cv.fill_round(bar, sw / 2.0, 0xFF00_0000 | c.line);
    }
}

/// Pass 2: headers, labels, values, status badges, and footer captions (DirectWrite).
pub fn draw_text(dc: HDC, w: i32, h: i32, scroll: i32, l: &Layout, s: &Settings, c: &Colors) {
    #[cfg(not(feature = "inject"))]
    let _ = s;
    let face = winrust_common::style::ui_face();
    let sc = |v: f32| (v * l.scale).round() as i32;
    let dim_text = theme::mix(c.text, c.bg, 0.48);

    // Top title + subtitle (scrolls with document)
    if l.header_h - scroll > 0 {
        text(dc, "WinRust BorderFX", rect(l.pad, sc(10.0) - scroll, w - l.pad, sc(32.0) - scroll), face, sc(16.0), c.text, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        text(dc, "Border, title bar & injection settings", rect(l.pad, sc(32.0) - scroll, w - l.pad, sc(48.0) - scroll), face, sc(11.0), c.dim, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    }

    // Section headers + optional right-aligned status badge
    for card in &l.cards {
        let hy = card.header_y - scroll;
        if hy + sc(24.0) < 0 || hy > h {
            continue;
        }
        text(dc, card.title, rect(card.rect.l + sc(2.0), hy, card.rect.r - sc(130.0), hy + sc(22.0)), face, sc(11.0), c.dim, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        if let Some(badge) = &card.badge {
            let bcol = if card.badge_ok { GREEN } else { AMBER };
            text(dc, badge, rect(card.rect.l + sc(140.0), hy, card.rect.r - sc(2.0), hy + sc(22.0)), face, sc(11.0), bcol, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
    }

    // Item labels & controls
    let ip = sc(12.0);
    for item in &l.items {
        let r = item.rect;
        if r.b - scroll < 0 || r.t - scroll > h {
            continue;
        }
        let col = if item.dim { dim_text } else { c.text };
        let (t, b) = (r.t - scroll, r.b - scroll);
        match &item.kind {
            ItemKind::Toggle { idx, .. } => {
                text(dc, TOGGLES[*idx].label, rect(r.l + ip, t, r.r - sc(64.0), b), face, sc(13.0), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            ItemKind::Stepper { label, value, unit, zero_auto, minus, plus, .. } => {
                text(dc, label, rect(r.l + ip, t, minus.l - sc(8.0), b), face, sc(13.0), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                text(dc, "\u{2212}", rect(minus.l, minus.t - scroll, minus.r, minus.b - scroll), face, sc(13.0), col, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                text(dc, "+", rect(plus.l, plus.t - scroll, plus.r, plus.b - scroll), face, sc(13.0), col, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                let val = if *zero_auto && *value == 0 { "Auto".into() } else { format!("{value} {unit}") };
                text(dc, &val, rect(minus.r, t, plus.l, b), face, sc(12.0), col, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
            }
            ItemKind::Swatches { label, swatches, .. } => {
                let right = swatches.first().map_or(r.r - ip, |(sb, _)| sb.l - sc(8.0));
                text(dc, label, rect(r.l + ip, t, right, b), face, sc(13.0), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            ItemKind::Pills { label, pills } => {
                if let Some(lbl) = label {
                    let right = pills.first().map_or(r.r - ip, |p| p.rect.l - sc(6.0));
                    text(dc, lbl, rect(r.l + ip, t, right, b), face, sc(13.0), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                }
                for p in pills {
                    let pcol = if p.selected { 0xFFFFFF } else if p.disabled { dim_text } else { col };
                    text(dc, p.label, rect(p.rect.l, p.rect.t - scroll, p.rect.r, p.rect.b - scroll), face, sc(11.0), pcol, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                }
            }
            #[cfg(feature = "inject")]
            ItemKind::App(app) => {
                text(dc, &app.exe, rect(r.l + sc(28.0), t, r.r - sc(86.0), b), face, sc(12.0), col, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                let (tag, tcol) = if app.blocked {
                    ("Protected", dim_text)
                } else if app.hooked {
                    ("Hooked", GREEN)
                } else if app.allowed {
                    ("Allowed", c.accent)
                } else if s.inject_enabled && s.inject_all {
                    ("All", c.accent)
                } else {
                    ("Off", c.dim)
                };
                text(dc, tag, rect(r.r - sc(82.0), t, r.r - ip, b), face, sc(11.0), tcol, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
            }
            #[cfg(feature = "inject")]
            ItemKind::Hint(msg) => {
                text(dc, msg, rect(r.l + ip, t, r.r - ip, b), face, sc(12.0), c.dim, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
    }

    // Footer buttons
    text(dc, "Open border-fx.txt", rect(l.open_btn.l, l.open_btn.t - scroll, l.open_btn.r, l.open_btn.b - scroll), face, sc(12.0), c.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    text(dc, "Reset defaults", rect(l.reset_btn.l, l.reset_btn.t - scroll, l.reset_btn.r, l.reset_btn.b - scroll), face, sc(12.0), c.text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
}

fn draw_switch(cv: &Canvas, r: BoxI, scroll: i32, on: bool, dim: bool, c: &Colors) {
    let track = if on {
        if dim { theme::mix(c.accent, c.bg, 0.5) } else { c.accent }
    } else {
        c.line
    };
    let b = box2(r, scroll);
    let radius = (b.b - b.t) / 2.0;
    let _ = cv.fill_round(b, radius, 0xFF00_0000 | track);
    let knob = (radius - 3.0).max(2.0);
    let cx = if on { b.r - radius } else { b.l + radius };
    let cy = (b.t + b.b) / 2.0;
    let kb = Box2 { l: cx - knob, t: cy - knob, r: cx + knob, b: cy + knob };
    let knob_col = if dim { 0xFF00_0000 | theme::mix(0xFFFFFF, c.bg, 0.4) } else { 0xFFFF_FFFF };
    let _ = cv.fill_round(kb, knob, knob_col);
}
