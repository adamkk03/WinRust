use crate::actions::Action;
use crate::models::{AppState, ModuleState};
use crate::theme::{self, AMBER, BG_CARD, BG_ROW_ALT, BG_ROW_SEL, BORDER, CYAN, GREEN, ORANGE, RED, TEXT, TEXT_DIM, TEXT_MUTED, VIOLET};
use eframe::egui::{self, Margin, RichText, Stroke};

pub fn draw(
    ui: &mut egui::Ui,
    st: &AppState,
    selected: &mut Option<String>,
    filter: &mut String,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    // Summary bar
    ui.horizontal(|ui| {
        let enabled_n = st.modules.iter().filter(|m| m.enabled).count();
        let synced_n = st.modules.iter().filter(|m| m.enabled && m.in_synced).count();
        let wt_n = st.modules.iter().filter(|m| m.worktree.is_some()).count();
        let conflict_n = st.modules.iter().filter(|m| !m.conflicts_base.is_empty() || !m.conflicts_synced.is_empty()).count();

        ui.label(RichText::new("MODULES").size(11.0).strong().color(TEXT_DIM));
        theme::pill(ui, &format!("{enabled_n}/{} enabled", st.modules.len()), CYAN);
        theme::pill(ui, &format!("{synced_n}/{enabled_n} in synced"), if synced_n == enabled_n { GREEN } else { AMBER });
        theme::pill(ui, &format!("{wt_n} worktrees"), VIOLET);
        if conflict_n > 0 {
            theme::pill(ui, &format!("{conflict_n} conflict(s)"), RED);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add(egui::TextEdit::singleline(filter).hint_text("Filter modules...").desired_width(160.0));
        });
    });

    ui.add_space(4.0);
    // Bulk module actions bar
    ui.horizontal_wrapped(|ui| {
        let behind_n = st.modules.iter().filter(|m| m.enabled && m.exists && m.behind_base > 0).count();
        let push_n = st
            .modules
            .iter()
            .filter(|m| m.enabled && m.exists && !m.remote_gone && (m.ahead_origin > 0 || !m.has_origin))
            .count();
        let update_lbl = if behind_n > 0 { format!("Update All ({behind_n})") } else { "Update All".into() };
        let push_lbl = if push_n > 0 { format!("Push All ({push_n})") } else { "Push All".into() };

        ui.add_enabled_ui(!busy, |ui| {
            if theme::accent_button(ui, &update_lbl, AMBER)
                .on_hover_text("Fetch upstream/origin, merge upstream/main into all enabled modules, and rebuild synced-main")
                .clicked()
            {
                actions.push(Action::UpdateAll);
            }
            if theme::accent_button(ui, &push_lbl, CYAN)
                .on_hover_text("Push all enabled modules with unpushed commits (or new local branches) to origin")
                .clicked()
            {
                actions.push(Action::PushAll);
            }
            if theme::compact_btn(ui, "Create All Worktrees").clicked() {
                actions.push(Action::CreateAllWorktrees);
            }
            if theme::compact_btn(ui, "Sync + Check + Build")
                .on_hover_text("Fetch, rebuild synced-main, run check.ps1, refresh payload\\")
                .clicked()
            {
                actions.push(Action::SyncNow { fetch: true, check: true, build: true });
            }
        });
    });

    ui.add_space(6.0);

    let q = filter.trim().to_lowercase();
    let visible: Vec<&ModuleState> = st
        .modules
        .iter()
        .filter(|m| q.is_empty() || m.name.to_lowercase().contains(&q) || m.branch.to_lowercase().contains(&q) || m.description.to_lowercase().contains(&q))
        .collect();

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (idx, m) in visible.iter().enumerate() {
            let is_sel = selected.as_deref() == Some(m.name.as_str());
            let fill = if is_sel {
                BG_ROW_SEL
            } else if idx % 2 == 0 {
                BG_CARD
            } else {
                BG_ROW_ALT
            };
            let stroke = if is_sel { Stroke::new(1.0_f32, CYAN) } else { Stroke::new(1.0_f32, BORDER) };
            let mut control_rects: Vec<egui::Rect> = Vec::new();

            let card = egui::Frame::new()
                .fill(fill)
                .stroke(stroke)
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Toggle switch
                        let tog = theme::toggle_switch(ui, m.enabled)
                            .on_hover_text(if m.enabled { "Disable in synced-main" } else { "Enable in synced-main" });
                        control_rects.push(tog.rect);
                        if tog.clicked() {
                            actions.push(Action::ToggleModule { name: m.name.clone(), enabled: !m.enabled });
                        }

                        ui.add_space(4.0);

                        // Module title + branch + description
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                let name_col = if m.enabled { TEXT } else { TEXT_MUTED };
                                ui.label(RichText::new(&m.name).size(13.0).strong().color(name_col));
                                if m.branch != m.name {
                                    ui.label(RichText::new(format!("({})", m.branch)).monospace().size(11.0).color(TEXT_DIM));
                                }
                                if !m.tip.is_empty() {
                                    ui.label(RichText::new(&m.tip).monospace().size(11.0).color(CYAN));
                                } else {
                                    theme::pill(ui, "MISSING BRANCH", RED);
                                }
                            });
                            if !m.description.is_empty() {
                                ui.label(RichText::new(&m.description).size(11.0).color(TEXT_MUTED));
                            }
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                if m.remote_gone && m.name != "project" {
                                    let r = theme::accent_button(ui, "Delete", RED).on_hover_text("Remote branch deleted — clean up worktree, local branch & manifest");
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::PromptDeleteModule(m.name.clone()));
                                    }
                                }
                                if !m.plugins.is_empty() {
                                    let p = m.plugins[0].clone();
                                    let r = theme::compact_btn(ui, "Check").on_hover_text(format!("Run scripts/check.ps1 -p {p}"));
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::CheckPlugin(p));
                                    }
                                }
                                if m.behind_origin > 0 && m.worktree.is_some() {
                                    let r = theme::accent_button(ui, "Pull", AMBER).on_hover_text("git pull --no-edit from origin");
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::GitPull(m.name.clone()));
                                    }
                                }
                                if m.ahead_origin > 0 || !m.has_origin {
                                    let r = theme::accent_button(ui, "Push", CYAN).on_hover_text("git push -u origin <branch>");
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::GitPush(m.name.clone()));
                                    }
                                }
                                if m.behind_base > 0 {
                                    let r = theme::accent_button(ui, "Update", AMBER).on_hover_text("Merge upstream/main into this module and re-sync");
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::UpdateModule { name: m.name.clone(), rebase: false });
                                    }
                                }
                                if let Some(wt) = &m.worktree {
                                    let r = theme::compact_btn(ui, "Open WT").on_hover_text(wt);
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::OpenFolder(wt.into()));
                                    }
                                } else {
                                    let r = theme::compact_btn(ui, "+ Worktree");
                                    control_rects.push(r.rect);
                                    if r.clicked() {
                                        actions.push(Action::CreateWorktree(m.name.clone()));
                                    }
                                }
                            });
                        });
                    });

                    ui.add_space(4.0);
                    // Dense telemetry strip
                    ui.horizontal_wrapped(|ui| {
                        if m.enabled {
                            if m.in_synced {
                                theme::pill(ui, "Synced", GREEN);
                            } else {
                                theme::pill(ui, "Pending Sync", AMBER);
                            }
                        } else {
                            theme::pill(ui, "Disabled", TEXT_DIM);
                        }

                        let up_col = if m.behind_base > 0 { AMBER } else { TEXT_MUTED };
                        theme::pill(ui, &format!("upstream +{} / -{}", m.ahead_base, m.behind_base), up_col);

                        if m.has_origin {
                            let orig_col = if m.ahead_origin > 0 { CYAN } else if m.behind_origin > 0 { AMBER } else { TEXT_DIM };
                            theme::pill(ui, &format!("origin ^{} v{}", m.ahead_origin, m.behind_origin), orig_col);
                        } else if m.remote_gone {
                            theme::pill(ui, "remote deleted (merged?)", VIOLET);
                        } else {
                            theme::pill(ui, "local only", VIOLET);
                        }

                        if !m.conflicts_base.is_empty() {
                            theme::pill(ui, &format!("CONFLICT vs base ({})", m.conflicts_base.len()), RED);
                        } else if !m.conflicts_synced.is_empty() {
                            theme::pill(ui, &format!("CONFLICT vs synced ({})", m.conflicts_synced.len()), RED);
                        } else {
                            theme::pill(ui, "No conflicts", GREEN);
                        }

                        if m.worktree.is_some() {
                            if m.dirty_count > 0 {
                                theme::pill(ui, &format!("WT {} dirty", m.dirty_count), ORANGE);
                            } else {
                                theme::pill(ui, "WT clean", TEXT_MUTED);
                            }
                        } else {
                            theme::pill(ui, "No WT", TEXT_DIM);
                        }

                        for p in &m.plugins {
                            theme::pill(ui, &format!("pkg:{p}"), ORANGE);
                        }
                    });
                });

            let card_rect = card.response.rect;
            if ui.rect_contains_pointer(card_rect) {
                let over_ctrl = ui.ctx().pointer_hover_pos().is_some_and(|p| control_rects.iter().any(|r| r.contains(p)));
                if !over_ctrl {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if !is_sel {
                        ui.painter().rect_stroke(card_rect, egui::CornerRadius::same(6), Stroke::new(1.0_f32, theme::BORDER_STRONG), egui::StrokeKind::Inside);
                    }
                    if ui.ctx().input(|i| i.pointer.primary_clicked()) {
                        *selected = Some(m.name.clone());
                        actions.push(Action::InspectModule(m.name.clone()));
                    }
                }
            }
            ui.add_space(5.0);
        }
    });
}
