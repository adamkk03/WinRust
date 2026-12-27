use crate::actions::Action;
use crate::theme::{self, CYAN, GREEN, TEXT_MUTED};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct AddModuleModal {
    pub open: bool,
    pub name: String,
    pub branch: String,
    pub plugins: String,
    pub description: String,
    pub create_branch: bool,
    pub create_worktree: bool,
}

impl AddModuleModal {
    pub fn reset_open(&mut self) {
        self.open = true;
        self.name.clear();
        self.branch.clear();
        self.plugins.clear();
        self.description.clear();
        self.create_branch = true;
        self.create_worktree = true;
    }
}

pub fn draw(ctx: &egui::Context, m: &mut AddModuleModal, actions: &mut Vec<Action>) {
    if !m.open {
        return;
    }
    let mut keep_open = m.open;
    egui::Window::new("Add New Module")
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .open(&mut keep_open)
        .show(ctx, |ui| {
            ui.set_min_width(380.0);
            egui::Grid::new("add_mod_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label(RichText::new("Module name:").color(TEXT_MUTED));
                ui.add(egui::TextEdit::singleline(&mut m.name).hint_text("e.g. my-feature").desired_width(240.0));
                ui.end_row();

                ui.label(RichText::new("Branch name:").color(TEXT_MUTED));
                ui.add(egui::TextEdit::singleline(&mut m.branch).hint_text("(defaults to module name)").desired_width(240.0));
                ui.end_row();

                ui.label(RichText::new("Plugins:").color(TEXT_MUTED));
                ui.add(egui::TextEdit::singleline(&mut m.plugins).hint_text("topbar, rust-settings").desired_width(240.0));
                ui.end_row();

                ui.label(RichText::new("Description:").color(TEXT_MUTED));
                ui.add(egui::TextEdit::singleline(&mut m.description).hint_text("Short summary").desired_width(240.0));
                ui.end_row();
            });

            ui.add_space(6.0);
            ui.checkbox(&mut m.create_branch, "Create new branch off upstream/main");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let valid = !m.name.trim().is_empty() && !m.name.contains(' ');
                ui.add_enabled_ui(valid, |ui| {
                    if theme::accent_button(ui, "Register Module", GREEN).clicked() {
                        let name = m.name.trim().to_string();
                        let branch = if m.branch.trim().is_empty() { name.clone() } else { m.branch.trim().to_string() };
                        let plugins = m.plugins.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                        actions.push(Action::AddModule {
                            name,
                            branch,
                            plugins,
                            description: m.description.trim().to_string(),
                            create_branch: m.create_branch,
                        });
                        m.open = false;
                    }
                });
                if theme::accent_button(ui, "Cancel", CYAN).clicked() {
                    m.open = false;
                }
            });
        });
    if !keep_open {
        m.open = false;
    }
}
