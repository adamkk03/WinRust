use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};

pub const BG_BASE: Color32 = Color32::from_rgb(11, 15, 23);
pub const BG_SURFACE: Color32 = Color32::from_rgb(17, 24, 39);
pub const BG_CARD: Color32 = Color32::from_rgb(21, 30, 48);
pub const BG_ELEVATED: Color32 = Color32::from_rgb(28, 39, 60);
pub const BG_ROW_ALT: Color32 = Color32::from_rgb(15, 22, 36);
pub const BG_ROW_SEL: Color32 = Color32::from_rgb(25, 45, 74);
pub const BORDER: Color32 = Color32::from_rgb(38, 50, 72);
pub const BORDER_STRONG: Color32 = Color32::from_rgb(56, 74, 106);

pub const TEXT: Color32 = Color32::from_rgb(229, 236, 248);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(142, 159, 188);
pub const TEXT_DIM: Color32 = Color32::from_rgb(95, 112, 140);

pub const CYAN: Color32 = Color32::from_rgb(56, 189, 248);
pub const ORANGE: Color32 = Color32::from_rgb(251, 146, 60);
pub const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
pub const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
pub const RED: Color32 = Color32::from_rgb(248, 113, 113);
pub const VIOLET: Color32 = Color32::from_rgb(167, 139, 250);

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(6.0, 5.0);
    style.spacing.button_padding = Vec2::new(9.0, 4.0);
    style.spacing.window_margin = Margin::same(10);
    style.spacing.indent = 14.0;
    style.spacing.scroll.bar_width = 8.0;

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_BASE;
    v.window_fill = BG_SURFACE;
    v.faint_bg_color = BG_ROW_ALT;
    v.extreme_bg_color = Color32::from_rgb(8, 11, 18);
    v.code_bg_color = Color32::from_rgb(14, 20, 33);
    v.window_corner_radius = CornerRadius::same(8);
    v.window_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    v.selection.bg_fill = Color32::from_rgba_unmultiplied(56, 189, 248, 52);
    v.selection.stroke = Stroke::new(1.0_f32, CYAN);
    v.override_text_color = Some(TEXT);

    v.widgets.noninteractive.bg_fill = BG_SURFACE;
    v.widgets.noninteractive.weak_bg_fill = BG_CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    v.widgets.inactive.bg_fill = BG_ELEVATED;
    v.widgets.inactive.weak_bg_fill = BG_CARD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    v.widgets.inactive.corner_radius = CornerRadius::same(5);

    v.widgets.hovered.bg_fill = Color32::from_rgb(38, 53, 80);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(32, 46, 70);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, CYAN);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.hovered.corner_radius = CornerRadius::same(5);

    v.widgets.active.bg_fill = Color32::from_rgb(24, 64, 96);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, CYAN);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.corner_radius = CornerRadius::same(5);

    style.visuals = v;
    ctx.set_style(style);
}

pub fn severity_color(sev: &str) -> Color32 {
    match sev {
        "error" => RED,
        "warn" => AMBER,
        _ => CYAN,
    }
}

pub fn pill(ui: &mut egui::Ui, label: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 30);
    let stroke = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 110);
    egui::Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, stroke))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(label).size(11.0).strong().color(color));
        });
}

pub fn accent_button(ui: &mut egui::Ui, label: &str, color: Color32) -> egui::Response {
    let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 40);
    let stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 150));
    ui.add(egui::Button::new(RichText::new(label).size(12.0).strong().color(color)).fill(fill).stroke(stroke))
}

pub fn compact_btn(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(label).size(11.5)).min_size(Vec2::new(0.0, 22.0)))
}

pub fn toggle_switch(ui: &mut egui::Ui, on: bool) -> egui::Response {
    let desired = Vec2::new(34.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(resp.id, on);
        let fill = if on {
            Color32::from_rgba_unmultiplied(56, 189, 248, 210)
        } else {
            Color32::from_rgb(45, 56, 78)
        };
        let stroke = if resp.hovered() { Stroke::new(1.0_f32, CYAN) } else { Stroke::new(1.0_f32, BORDER_STRONG) };
        let rad = rect.height() * 0.5;
        ui.painter().rect(rect, CornerRadius::same(rad as u8), fill, stroke, egui::StrokeKind::Inside);
        let knob_x = egui::lerp((rect.left() + rad)..=(rect.right() - rad), how_on);
        let center = egui::pos2(knob_x, rect.center().y);
        ui.painter().circle_filled(center, rad - 2.5, Color32::WHITE);
    }
    resp
}

pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
}
