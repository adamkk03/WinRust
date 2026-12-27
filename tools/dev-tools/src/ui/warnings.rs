use crate::actions::Action;
use crate::models::{AppState, WarningItem};
use crate::theme::{self, AMBER, BG_CARD, BORDER, CYAN, RED, TEXT_MUTED};
use eframe::egui::{self, Margin, RichText, Stroke};

pub fn draw_banner(
    ctx: &egui::Context,
    st: &AppState,
    expanded: &mut bool,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    if st.warnings.is_empty() {
        return;
    }
    let errs = st.warnings.iter().filter(|w| w.severity == "error").count();
    let warns = st.warnings.iter().filter(|w| w.severity == "warn").count();
    let infos = st.warnings.len() - errs - warns;
    let accent = if errs > 0 { RED } else if warns > 0 { AMBER } else { CYAN };
    let tint = egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 18);

    egui::TopBottomPanel::top("warnings_strip")
        .frame(
            egui::Frame::new()
                .fill(tint)
                .stroke(Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 70)))
                .inner_margin(Margin::symmetric(12, 5)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let arrow = if *expanded { "v" } else { ">" };
                if ui.small_button(arrow).clicked() {
                    *expanded = !*expanded;
                }
                ui.label(RichText::new("Diagnostics:").size(12.0).strong().color(accent));
                if errs > 0 { theme::pill(ui, &format!("{errs} error"), RED); }
                if warns > 0 { theme::pill(ui, &format!("{warns} warning"), AMBER); }
                if infos > 0 { theme::pill(ui, &format!("{infos} info"), CYAN); }

                if !*expanded
                    && let Some(first) = st.warnings.first()
                {
                    ui.label(RichText::new(&first.title).size(12.0).color(theme::TEXT));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        draw_action_btn(ui, first, st, busy, actions);
                    });
                }
            });

            if *expanded {
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                    for w in &st.warnings {
                        draw_warning_row(ui, w, st, busy, actions);
                    }
                });
            }
        });
}

pub fn draw_warning_row(
    ui: &mut egui::Ui,
    w: &WarningItem,
    st: &AppState,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let col = theme::severity_color(&w.severity);
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                theme::pill(ui, &w.severity.to_uppercase(), col);
                ui.vertical(|ui| {
                    ui.label(RichText::new(&w.title).size(12.0).strong().color(theme::TEXT));
                    ui.label(RichText::new(&w.detail).size(11.0).color(TEXT_MUTED));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    draw_action_btn(ui, w, st, busy, actions);
                });
            });
        });
    ui.add_space(3.0);
}

fn draw_action_btn(ui: &mut egui::Ui, w: &WarningItem, st: &AppState, busy: bool, actions: &mut Vec<Action>) {
    let (Some(label), Some(cmd)) = (&w.action_label, &w.action_cmd) else { return };
    let target = w.action_target.clone().unwrap_or_default();
    ui.add_enabled_ui(!busy || cmd == "open_folder", |ui| {
        if theme::accent_button(ui, label, theme::severity_color(&w.severity)).clicked()
            && let Some(act) = map_warning_action(cmd, &target, st)
        {
            actions.push(act);
        }
    });
}

fn map_warning_action(cmd: &str, target: &str, st: &AppState) -> Option<Action> {
    match cmd {
        "abort_main_git_op" => Some(Action::AbortMainGitOp),
        "delete_module" => Some(Action::PromptDeleteModule(target.into())),
        "sync_now" => Some(Action::SyncNow { fetch: false, check: false, build: false }),
        "install_hooks" => Some(Action::InstallHooks),
        "build_launcher" => Some(Action::BuildLauncher),
        "build_plugins" => Some(Action::BuildPlugins),
        "update_module" => Some(Action::UpdateModule { name: target.into(), rebase: false }),
        "git_push" => Some(Action::GitPush(target.into())),
        "create_worktree" => Some(Action::CreateWorktree(target.into())),
        "open_folder" => {
            if let Some(m) = st.modules.iter().find(|m| m.name == target) {
                m.worktree.as_ref().map(|p| Action::OpenFolder(p.into()))
            } else {
                Some(Action::OpenFolder(st.main_root.clone().into()))
            }
        }
        _ => None,
    }
}
