use crate::actions::Action;
use crate::models::AppState;
use crate::theme::{self, AMBER, BG_SURFACE, BORDER, CYAN, GREEN, ORANGE, RED, TEXT_MUTED};
use crate::ui::MainTab;
use eframe::egui::{self, Margin, RichText, Stroke};

pub fn draw(
    ctx: &egui::Context,
    st: Option<&AppState>,
    active_tab: &mut MainTab,
    open_add_modal: &mut bool,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    egui::TopBottomPanel::top("topbar")
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .inner_margin(Margin::symmetric(12, 8)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("WinRust Dev Tools").size(15.0).strong().color(theme::TEXT));
                ui.add_space(6.0);

                if let Some(s) = st {
                    let sync_col = if !s.main_clean {
                        RED
                    } else if s.synced_up_to_date {
                        GREEN
                    } else {
                        AMBER
                    };
                    let sync_txt = if !s.main_clean {
                        format!("{} DIRTY ({})", s.current_branch, s.main_dirty_count)
                    } else if s.synced_up_to_date {
                        format!("{} @ {} OK", s.synced_branch, s.synced_sha)
                    } else {
                        format!("{} NEEDS SYNC", s.synced_branch)
                    };
                    theme::pill(ui, &sync_txt, sync_col);
                    theme::pill(ui, &format!("{} @ {}", s.base_ref, s.base_sha), CYAN);

                    let hook_col = if s.hooks_installed == s.hooks_total && s.auto_sync { GREEN } else { AMBER };
                    theme::pill(ui, &format!("Hooks {}/{}", s.hooks_installed, s.hooks_total), hook_col);

                    let err_n = s.warnings.iter().filter(|w| w.severity == "error").count();
                    let warn_n = s.warnings.iter().filter(|w| w.severity == "warn").count();
                    if err_n > 0 {
                        theme::pill(ui, &format!("{err_n} ERR"), RED);
                    }
                    if warn_n > 0 {
                        theme::pill(ui, &format!("{warn_n} WARN"), AMBER);
                    }
                } else {
                    ui.spinner();
                    ui.label(RichText::new("Inspecting workspace...").size(12.0).color(TEXT_MUTED));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if busy {
                        if theme::accent_button(ui, "Cancel Job", RED).clicked() {
                            actions.push(Action::CancelJob);
                        }
                        ui.spinner();
                    }
                    if theme::accent_button(ui, "+ Module", CYAN).on_hover_text("Create & register a new module branch").clicked() {
                        *open_add_modal = true;
                    }
                    ui.add_enabled_ui(!busy, |ui| {
                        if theme::accent_button(ui, "Install Enabled", ORANGE)
                            .on_hover_text("Update installed plugins for all enabled modules (prompts UAC)")
                            .clicked()
                        {
                            actions.push(Action::InstallEnabled);
                        }
                        if ui.button("Build Plugins").on_hover_text("Run scripts/build-plugins.ps1 to refresh payload\\").clicked() {
                            actions.push(Action::BuildPlugins);
                        }
                        if ui.button("Check All").on_hover_text("Run full scripts/check.ps1 (clippy + tests)").clicked() {
                            actions.push(Action::CheckAll);
                        }
                        if theme::accent_button(ui, "Sync Now", GREEN)
                            .on_hover_text("Rebuild synced-main from upstream/main + all enabled modules")
                            .clicked()
                        {
                            actions.push(Action::SyncNow { fetch: false, check: false, build: false });
                        }
                        if ui.button("Fetch").on_hover_text("git fetch upstream && git fetch origin").clicked() {
                            actions.push(Action::FetchAll);
                        }
                    });
                    if ui.button("Refresh").on_hover_text("Reload git, modules, and warnings (F5)").clicked() {
                        actions.push(Action::Refresh);
                    }
                });
            });

            ui.add_space(5.0);
            ui.horizontal(|ui| {
                tab_btn(ui, active_tab, MainTab::Modules, "Modules & Submodules");
                tab_btn(ui, active_tab, MainTab::Plugins, "Plugins, Build & Tests");
                tab_btn(ui, active_tab, MainTab::GitGraph, "Git Graph & Branches");

                if let Some(s) = st {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(&s.main_root).monospace().size(11.0).color(theme::TEXT_DIM));
                        if ui.small_button("Folder").on_hover_text("Open main repo folder in Explorer").clicked() {
                            actions.push(Action::OpenFolder(s.main_root.clone().into()));
                        }
                        if ui.small_button("Term").on_hover_text("Open PowerShell in main repo folder").clicked() {
                            actions.push(Action::OpenTerminal(s.main_root.clone().into()));
                        }
                    });
                }
            });
        });
}

fn tab_btn(ui: &mut egui::Ui, current: &mut MainTab, tab: MainTab, label: &str) {
    let selected = *current == tab;
    let text = RichText::new(label)
        .size(12.0)
        .strong()
        .color(if selected { CYAN } else { TEXT_MUTED });
    let fill = if selected {
        egui::Color32::from_rgba_unmultiplied(56, 189, 248, 30)
    } else {
        egui::Color32::TRANSPARENT
    };
    let stroke = if selected { Stroke::new(1.0_f32, CYAN) } else { Stroke::new(1.0_f32, BORDER) };
    if ui.add(egui::Button::new(text).fill(fill).stroke(stroke)).clicked() {
        *current = tab;
    }
}
