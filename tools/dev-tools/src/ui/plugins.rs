use crate::actions::Action;
use crate::models::AppState;
use crate::theme::{self, AMBER, BG_CARD, BG_ROW_ALT, BORDER, CYAN, GREEN, ORANGE, TEXT, TEXT_DIM, TEXT_MUTED};
use eframe::egui::{self, Margin, RichText, Stroke};

pub fn draw(
    ui: &mut egui::Ui,
    st: &AppState,
    test_pkg: &mut String,
    test_filter: &mut String,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    // Whole-project build & test toolbar
    theme::card_frame().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("WHOLE PROJECT").size(11.0).strong().color(TEXT_DIM));
            ui.add_enabled_ui(!busy, |ui| {
                if theme::accent_button(ui, "Check Workspace (check.ps1)", CYAN).clicked() {
                    actions.push(Action::CheckAll);
                }
                if theme::accent_button(ui, "ADR-0001 Line Check", CYAN).clicked() {
                    actions.push(Action::AdrCheck);
                }
                if theme::accent_button(ui, "Fast Build Enabled", GREEN).on_hover_text("Compile only enabled modules' plugins and refresh payload\\").clicked() {
                    actions.push(Action::BuildFast);
                }
                if ui.button("Build All Plugins").clicked() {
                    actions.push(Action::BuildPlugins);
                }
                if theme::accent_button(ui, "Update All Modules", AMBER)
                    .on_hover_text("Fetch & update every enabled module from upstream/main, then sync")
                    .clicked()
                {
                    actions.push(Action::UpdateAll);
                }
                if theme::accent_button(ui, "Push All Modules", CYAN)
                    .on_hover_text("Push all enabled modules with unpushed commits (or new local branches) to origin")
                    .clicked()
                {
                    actions.push(Action::PushAll);
                }
                if ui.button("Build Launcher").clicked() {
                    actions.push(Action::BuildLauncher);
                }
                if ui.button("Full Release Build (build-all.ps1)").clicked() {
                    actions.push(Action::BuildAll);
                }
                if ui.button("Rebuild Dev Tools").clicked() {
                    actions.push(Action::BuildDevTools);
                }
                if theme::accent_button(ui, "Install Enabled Plugins (UAC)", ORANGE).clicked() {
                    actions.push(Action::InstallEnabled);
                }
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Quick Test Runner:").size(12.0).color(TEXT_MUTED));
            egui::ComboBox::from_id_salt("test_pkg_combo")
                .selected_text(if test_pkg.is_empty() { "all (--workspace)" } else { test_pkg.as_str() })
                .width(150.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(test_pkg, "all".into(), "all (--workspace)");
                    for p in &st.plugins {
                        if p.id != "rust-search" {
                            ui.selectable_value(test_pkg, p.id.clone(), &p.id);
                        }
                    }
                });
            ui.add(egui::TextEdit::singleline(test_filter).hint_text("Test name filter (optional)...").desired_width(240.0));
            ui.add_enabled_ui(!busy, |ui| {
                if theme::accent_button(ui, "Run Tests", GREEN).clicked() {
                    let pkg = if test_pkg.is_empty() || test_pkg == "all" { None } else { Some(test_pkg.clone()) };
                    actions.push(Action::TestFilter { package: pkg, filter: test_filter.clone() });
                }
            });
        });
    });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("PLUGINS & PACKAGES").size(11.0).strong().color(TEXT_DIM));
        theme::pill(ui, &format!("payload\\: {} exes", st.payload_count), if st.payload_count > 0 { GREEN } else { AMBER });
        theme::pill(ui, if st.launcher_built { "launcher: built" } else { "launcher: missing" }, if st.launcher_built { GREEN } else { AMBER });
    });
    ui.add_space(5.0);

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (idx, p) in st.plugins.iter().enumerate() {
            let fill = if idx % 2 == 0 { BG_CARD } else { BG_ROW_ALT };
            egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(egui::CornerRadius::same(5))
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&p.id).size(12.5).strong().color(TEXT));
                        ui.label(RichText::new(&p.exe_name).monospace().size(11.0).color(TEXT_DIM));
                        theme::pill(ui, if p.in_payload { "packaged" } else { "not built" }, if p.in_payload { GREEN } else { AMBER });
                        for m in &p.touched_by {
                            theme::pill(ui, &format!("mod:{m}"), CYAN);
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                if p.installable {
                                    if theme::accent_button(ui, "Install (UAC)", ORANGE).clicked() {
                                        actions.push(Action::InstallPlugin(p.id.clone()));
                                    }
                                } else if theme::compact_btn(ui, "Build").clicked() {
                                    actions.push(Action::BuildLauncher);
                                }
                                if theme::compact_btn(ui, "Check + Test").clicked() {
                                    actions.push(Action::CheckPlugin(p.id.clone()));
                                }
                            });
                        });
                    });
                });
            ui.add_space(4.0);
        }
    });
}

pub fn draw_git_graph(ui: &mut egui::Ui, st: &AppState, busy: bool, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("COMMIT GRAPH ({})", st.synced_branch)).size(11.0).strong().color(TEXT_DIM));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if theme::compact_btn(ui, "Prune Worktrees").clicked() {
                    actions.push(Action::PruneWorktrees);
                }
                if theme::compact_btn(ui, "Fetch All").clicked() {
                    actions.push(Action::FetchAll);
                }
                if theme::accent_button(ui, "Rebuild synced-main", GREEN).clicked() {
                    actions.push(Action::SyncNow { fetch: false, check: false, build: false });
                }
            });
        });
    });
    ui.add_space(5.0);

    egui::ScrollArea::vertical().id_salt("graph_scroll").max_height(260.0).show(ui, |ui| {
        theme::card_frame().show(ui, |ui| {
            for line in &st.graph_lines {
                let col = if line.contains("sync: merge") {
                    CYAN
                } else if line.contains("Merge ") {
                    ORANGE
                } else {
                    TEXT
                };
                ui.label(RichText::new(line).monospace().size(11.5).color(col));
            }
        });
    });

    ui.add_space(10.0);
    ui.label(RichText::new("LOCAL BRANCHES").size(11.0).strong().color(TEXT_DIM));
    ui.add_space(4.0);

    egui::ScrollArea::vertical().id_salt("branches_scroll").auto_shrink([false, false]).show(ui, |ui| {
        for (idx, b) in st.branches.iter().enumerate() {
            let fill = if idx % 2 == 0 { BG_CARD } else { BG_ROW_ALT };
            egui::Frame::new()
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if b.is_head {
                            theme::pill(ui, "HEAD", GREEN);
                        }
                        ui.label(RichText::new(&b.name).monospace().strong().size(12.0).color(if b.is_head { CYAN } else { TEXT }));
                        ui.label(RichText::new(&b.sha).monospace().size(11.0).color(TEXT_MUTED));
                        if !b.upstream.is_empty() {
                            theme::pill(ui, &b.upstream, TEXT_DIM);
                        }
                        ui.label(RichText::new(&b.subject).size(11.5).color(TEXT_MUTED));
                    });
                });
            ui.add_space(3.0);
        }
    });
}
