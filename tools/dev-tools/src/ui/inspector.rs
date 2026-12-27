use crate::actions::Action;
use crate::models::{AppState, ModuleDetail};
use crate::theme::{self, AMBER, BG_CARD, BG_SURFACE, BORDER, CYAN, GREEN, ORANGE, RED, TEXT, TEXT_DIM, TEXT_MUTED};
use crate::ui::{InspectorTab, warnings};
use eframe::egui::{self, Margin, RichText, Stroke};

#[derive(Default)]
pub struct InspectorState {
    pub tab: InspectorTab,
    pub commit_msg: String,
    pub edit_plugins: String,
    pub edit_desc: String,
    pub edit_for: Option<String>,
    pub use_rebase: bool,
}

pub fn draw(
    ctx: &egui::Context,
    st: &AppState,
    selected: Option<&str>,
    detail: Option<&ModuleDetail>,
    ins: &mut InspectorState,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    egui::SidePanel::right("inspector")
        .resizable(true)
        .default_width(370.0)
        .min_width(310.0)
        .max_width(540.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .inner_margin(Margin::same(10)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                itab(ui, &mut ins.tab, InspectorTab::ModuleGit, "Module & Git");
                itab(ui, &mut ins.tab, InspectorTab::Warnings, &format!("Warnings ({})", st.warnings.len()));
                itab(ui, &mut ins.tab, InspectorTab::RepoOps, "Sync & Hooks");
            });
            ui.separator();

            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match ins.tab {
                InspectorTab::ModuleGit => draw_module_tab(ui, st, selected, detail, ins, busy, actions),
                InspectorTab::Warnings => draw_warnings_tab(ui, st, busy, actions),
                InspectorTab::RepoOps => draw_repo_ops_tab(ui, st, busy, actions),
            });
        });
}

fn draw_module_tab(
    ui: &mut egui::Ui,
    st: &AppState,
    selected: Option<&str>,
    detail: Option<&ModuleDetail>,
    ins: &mut InspectorState,
    busy: bool,
    actions: &mut Vec<Action>,
) {
    let Some(name) = selected else {
        ui.label(RichText::new("Select a module on the left to inspect Git status, commits, worktree, and targeted actions.").color(TEXT_MUTED));
        return;
    };
    let Some(m) = st.modules.iter().find(|x| x.name == name) else { return };

    if ins.edit_for.as_deref() != Some(name) {
        ins.edit_plugins = m.plugins.join(", ");
        ins.edit_desc = m.description.clone();
        ins.edit_for = Some(name.into());
    }

    ui.horizontal(|ui| {
        ui.label(RichText::new(&m.name).size(14.0).strong().color(CYAN));
        theme::pill(ui, &m.tip, TEXT_MUTED);
        if m.enabled { theme::pill(ui, "ENABLED", GREEN); } else { theme::pill(ui, "DISABLED", TEXT_DIM); }
    });
    ui.label(RichText::new(format!("Branch: {}", m.branch)).monospace().size(11.5).color(TEXT_MUTED));
    if let Some(wt) = &m.worktree {
        ui.label(RichText::new(wt).monospace().size(10.5).color(TEXT_DIM));
    }

    ui.add_space(6.0);
    // Worktree & Git actions
    theme::card_frame().show(ui, |ui| {
        ui.label(RichText::new("GIT & WORKTREE").size(11.0).strong().color(TEXT_DIM));
        ui.horizontal_wrapped(|ui| {
            if let Some(wt) = &m.worktree {
                if theme::compact_btn(ui, "Folder").on_hover_text("Open worktree in rust-explorer").clicked() { actions.push(Action::OpenFolder(wt.into())); }
                if theme::compact_btn(ui, "Term").on_hover_text("Open PowerShell in worktree").clicked() { actions.push(Action::OpenTerminal(wt.into())); }
                ui.add_enabled_ui(!busy, |ui| {
                    if theme::compact_btn(ui, "Drop WT").on_hover_text("Remove worktree (keeps branch)").clicked() { actions.push(Action::RemoveWorktree(m.name.clone())); }
                });
            } else {
                ui.add_enabled_ui(!busy, |ui| {
                    if theme::accent_button(ui, "Create WT", CYAN).clicked() { actions.push(Action::CreateWorktree(m.name.clone())); }
                });
            }
            if theme::compact_btn(ui, "Reload").clicked() { actions.push(Action::InspectModule(m.name.clone())); }
        });

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut ins.use_rebase, "Rebase");
            ui.add_enabled_ui(!busy, |ui| {
                if theme::accent_button(ui, "Update", AMBER).on_hover_text("Merge (or rebase) upstream/main into this module and re-sync").clicked() {
                    actions.push(Action::UpdateModule { name: m.name.clone(), rebase: ins.use_rebase });
                }
                if m.behind_origin > 0 && m.worktree.is_some()
                    && theme::accent_button(ui, "Pull", AMBER).on_hover_text("git pull --no-edit from origin").clicked()
                {
                    actions.push(Action::GitPull(m.name.clone()));
                }
                if theme::accent_button(ui, "Push", CYAN).on_hover_text("git push -u origin <branch>").clicked() {
                    actions.push(Action::GitPush(m.name.clone()));
                }
                if m.behind_origin > 0 && m.ahead_origin > 0
                    && theme::accent_button(ui, "Force Push", RED).on_hover_text("git push --force-with-lease -u origin <branch>").clicked()
                {
                    actions.push(Action::GitForcePush(m.name.clone()));
                }
                if m.dirty_count > 0 && theme::compact_btn(ui, "Stash").clicked() {
                    actions.push(Action::GitStash(m.name.clone()));
                }
            });
        });

        if m.worktree.is_some() {
            ui.add_space(6.0);
            ui.label(RichText::new("Stage all & commit in worktree (auto-syncs):").size(11.0).color(TEXT_MUTED));
            ui.horizontal(|ui| {
                let w = (ui.available_width() - 74.0).max(120.0);
                ui.add(egui::TextEdit::singleline(&mut ins.commit_msg).hint_text("Commit message...").desired_width(w));
                ui.add_enabled_ui(!busy && !ins.commit_msg.trim().is_empty(), |ui| {
                    if theme::accent_button(ui, "Commit", GREEN).clicked() {
                        let msg = std::mem::take(&mut ins.commit_msg);
                        actions.push(Action::GitCommit { name: m.name.clone(), message: msg });
                    }
                });
            });
        }
    });

    // Conflicts if any
    if !m.conflicts_base.is_empty() || !m.conflicts_synced.is_empty() {
        ui.add_space(6.0);
        egui::Frame::new().fill(egui::Color32::from_rgba_unmultiplied(248, 113, 113, 25)).stroke(Stroke::new(1.0_f32, RED)).corner_radius(egui::CornerRadius::same(5)).inner_margin(Margin::same(8)).show(ui, |ui| {
            ui.label(RichText::new("PREDICTED MERGE CONFLICTS").size(11.0).strong().color(RED));
            for f in m.conflicts_base.iter().chain(&m.conflicts_synced) {
                ui.label(RichText::new(f).monospace().size(11.0).color(TEXT));
            }
        });
    }

    // Working tree status + diff stat + recent commits
    if let Some(d) = detail.filter(|d| d.name == m.name) {
        ui.add_space(6.0);
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new(format!("WORKTREE CHANGES ({})", d.status_lines.len())).size(11.0).strong().color(TEXT_DIM));
            if d.status_lines.is_empty() {
                ui.label(RichText::new("Clean working tree").size(11.5).color(GREEN));
            } else {
                for l in d.status_lines.iter().take(25) {
                    ui.label(RichText::new(l).monospace().size(11.0).color(ORANGE));
                }
            }
        });

        if !d.diff_stat.is_empty() {
            ui.add_space(6.0);
            theme::card_frame().show(ui, |ui| {
                ui.label(RichText::new("DIFF STAT VS UPSTREAM").size(11.0).strong().color(TEXT_DIM));
                egui::ScrollArea::horizontal().id_salt("diff_stat_h").max_height(130.0).show(ui, |ui| {
                    ui.label(RichText::new(&d.diff_stat).monospace().size(10.5).color(TEXT_MUTED));
                });
            });
        }

        ui.add_space(6.0);
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new("RECENT COMMITS").size(11.0).strong().color(TEXT_DIM));
            for c in &d.commits {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&c.sha).monospace().size(11.0).color(CYAN));
                    ui.label(RichText::new(&c.subject).size(11.5).color(TEXT));
                });
            }
        });
    }

    // Metadata editor
    ui.add_space(6.0);
    theme::card_frame().show(ui, |ui| {
        ui.label(RichText::new("MODULE METADATA").size(11.0).strong().color(TEXT_DIM));
        ui.horizontal(|ui| {
            ui.label(RichText::new("Plugins:").size(11.5).color(TEXT_MUTED));
            ui.add(egui::TextEdit::singleline(&mut ins.edit_plugins).hint_text("topbar, rust-settings").desired_width(210.0));
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Desc:").size(11.5).color(TEXT_MUTED));
            ui.add(egui::TextEdit::singleline(&mut ins.edit_desc).desired_width(225.0));
        });
        ui.horizontal_wrapped(|ui| {
            if theme::compact_btn(ui, "Save Metadata").clicked() {
                let plugs = ins.edit_plugins.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                actions.push(Action::UpdateModuleMeta { name: m.name.clone(), plugins: plugs, description: ins.edit_desc.clone() });
            }
            if m.name != "project" {
                if theme::compact_btn(ui, "Unregister").on_hover_text("Remove from modules.json only (keeps worktree & branch)").clicked() {
                    actions.push(Action::RemoveModule(m.name.clone()));
                }
                if theme::accent_button(ui, "Delete...", RED).on_hover_text("Delete worktree, local branch & manifest entry").clicked() {
                    actions.push(Action::PromptDeleteModule(m.name.clone()));
                }
            }
        });
    });
}

fn draw_warnings_tab(ui: &mut egui::Ui, st: &AppState, busy: bool, actions: &mut Vec<Action>) {
    if st.warnings.is_empty() {
        theme::pill(ui, "ALL CHECKS CLEAR", GREEN);
        ui.add_space(4.0);
        ui.label(RichText::new("No warnings, conflicts, or sync drift detected.").color(TEXT_MUTED));
        return;
    }
    for w in &st.warnings {
        warnings::draw_warning_row(ui, w, st, busy, actions);
    }
}

fn draw_repo_ops_tab(ui: &mut egui::Ui, st: &AppState, busy: bool, actions: &mut Vec<Action>) {
    theme::card_frame().show(ui, |ui| {
        ui.label(RichText::new("AUTO-SYNC & HOOKS").size(11.0).strong().color(TEXT_DIM));
        ui.horizontal(|ui| {
            ui.label("Auto-sync on module commit:");
            if theme::toggle_switch(ui, st.auto_sync).clicked() {
                actions.push(Action::SetAutoSync(!st.auto_sync));
            }
        });
        ui.label(RichText::new(format!("Hooks installed: {}/{}", st.hooks_installed, st.hooks_total)).size(11.5).color(TEXT_MUTED));
        ui.label(RichText::new(format!("git rerere: {}", if st.rerere_enabled { "enabled" } else { "disabled" })).size(11.5).color(TEXT_MUTED));
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                if theme::accent_button(ui, "Install Hooks", GREEN).clicked() { actions.push(Action::InstallHooks); }
                if theme::compact_btn(ui, "Uninstall Hooks").clicked() { actions.push(Action::UninstallHooks); }
            });
        });
    });

    ui.add_space(6.0);
    theme::card_frame().show(ui, |ui| {
        ui.label(RichText::new("SYNC PIPELINES").size(11.0).strong().color(TEXT_DIM));
        ui.add_enabled_ui(!busy, |ui| {
            if theme::accent_button(ui, "Sync Only (rebuild synced-main)", CYAN).clicked() {
                actions.push(Action::SyncNow { fetch: false, check: false, build: false });
            }
            if theme::compact_btn(ui, "Fetch + Sync").clicked() {
                actions.push(Action::SyncNow { fetch: true, check: false, build: false });
            }
            if theme::compact_btn(ui, "Fetch + Sync + Check").clicked() {
                actions.push(Action::SyncNow { fetch: true, check: true, build: false });
            }
            if theme::accent_button(ui, "Fetch + Sync + Check + Build payload\\", GREEN).clicked() {
                actions.push(Action::SyncNow { fetch: true, check: true, build: true });
            }
            if theme::accent_button(ui, "Install Enabled Plugins (UAC)", ORANGE).clicked() {
                actions.push(Action::InstallEnabled);
            }
        });
    });

    ui.add_space(6.0);
    theme::card_frame().show(ui, |ui| {
        ui.label(RichText::new("PATHS & STATE").size(11.0).strong().color(TEXT_DIM));
        ui.label(RichText::new(format!("Main repo: {}", st.main_root)).monospace().size(10.5).color(TEXT_MUTED));
        ui.label(RichText::new(format!("Worktrees: {}", st.worktrees_root)).monospace().size(10.5).color(TEXT_MUTED));
        if let Some(ts) = &st.synced_updated_at {
            ui.label(RichText::new(format!("Last sync: {ts}")).monospace().size(10.5).color(TEXT_DIM));
        }
    });
}

fn itab(ui: &mut egui::Ui, cur: &mut InspectorTab, tab: InspectorTab, label: &str) {
    let sel = *cur == tab;
    let col = if sel { CYAN } else { TEXT_MUTED };
    let fill = if sel { BG_CARD } else { egui::Color32::TRANSPARENT };
    let stroke = if sel { Stroke::new(1.0_f32, CYAN) } else { Stroke::new(1.0_f32, BORDER) };
    if ui.add(egui::Button::new(RichText::new(label).size(11.5).strong().color(col)).fill(fill).stroke(stroke)).clicked() {
        *cur = tab;
    }
}
