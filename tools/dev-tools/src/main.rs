#![windows_subsystem = "windows"]

mod actions;
mod git;
mod models;
mod runner;
mod state;
mod theme;
mod ui;
mod warnings;

use actions::Action;
use eframe::egui;
use models::{AppEvent, AppState, ModuleDetail};
use runner::JobRunner;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use ui::{MainTab, console::ConsoleState, inspector::InspectorState, modal::{AddModuleModal, DeleteModuleModal}};

const ICON_RGBA: &[u8] = include_bytes!("../assets/icon-64.rgba");

struct Toast {
    is_err: bool,
    message: String,
    until: Instant,
}

struct DevToolsApp {
    main_root: PathBuf,
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
    runner: JobRunner,
    state: Option<AppState>,
    selected_module: Option<String>,
    module_detail: Option<ModuleDetail>,
    active_tab: MainTab,
    module_filter: String,
    test_pkg: String,
    test_filter: String,
    warnings_expanded: bool,
    inspector: InspectorState,
    console: ConsoleState,
    add_modal: AddModuleModal,
    delete_modal: DeleteModuleModal,
    toast: Option<Toast>,
    last_auto_refresh: Instant,
}

impl DevToolsApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let main_root = git::resolve_main_root();
        let (tx, rx) = mpsc::channel();
        let runner = JobRunner::new(tx.clone(), cc.egui_ctx.clone());
        runner.trigger_refresh(main_root.clone());
        Self {
            main_root,
            tx,
            rx,
            runner,
            state: None,
            selected_module: None,
            module_detail: None,
            active_tab: MainTab::Modules,
            module_filter: String::new(),
            test_pkg: "all".into(),
            test_filter: String::new(),
            warnings_expanded: false,
            inspector: InspectorState::default(),
            console: ConsoleState::default(),
            add_modal: AddModuleModal::default(),
            delete_modal: DeleteModuleModal::default(),
            toast: None,
            last_auto_refresh: Instant::now(),
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::State(st) => {
                    if self.selected_module.is_none() {
                        self.selected_module = st.modules.first().map(|m| m.name.clone());
                        if let Some(name) = self.selected_module.clone() {
                            actions::dispatch(Action::InspectModule(name), &self.main_root, Some(&st), &self.runner, &self.tx, ctx);
                        }
                    } else if let Some(name) = self.selected_module.clone() {
                        actions::dispatch(Action::InspectModule(name), &self.main_root, Some(&st), &self.runner, &self.tx, ctx);
                    }
                    self.state = Some(*st);
                }
                AppEvent::ModuleDetail(d) => self.module_detail = Some(d),
                AppEvent::JobStart(j) => {
                    self.console.open = true;
                    self.console.active_job = Some(j);
                }
                AppEvent::JobLog(entry) => self.console.push_log(entry),
                AppEvent::JobEnd(j) => {
                    let ok = j.exit_code == Some(0);
                    self.toast = Some(Toast {
                        is_err: !ok,
                        message: format!("{} {}", j.label, if ok { "succeeded" } else { "failed" }),
                        until: Instant::now() + Duration::from_secs(4),
                    });
                    self.console.active_job = None;
                    self.console.recent_jobs.insert(0, j);
                    self.console.recent_jobs.truncate(16);
                }
                AppEvent::Toast { is_err, message } => {
                    self.toast = Some(Toast { is_err, message, until: Instant::now() + Duration::from_secs(4) });
                }
            }
        }
        if let Some(t) = &self.toast
            && Instant::now() >= t.until
        {
            self.toast = None;
        }
    }
}

impl eframe::App for DevToolsApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);

        // Keyboard shortcuts: F5 refresh
        if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
            self.runner.trigger_refresh(self.main_root.clone());
        }
        // Gentle background poll every 20s when idle so external commits appear automatically
        if !self.runner.is_busy() && self.last_auto_refresh.elapsed() >= Duration::from_secs(20) {
            self.last_auto_refresh = Instant::now();
            self.runner.trigger_refresh(self.main_root.clone());
        }

        let mut pending_actions = Vec::new();
        let busy = self.runner.is_busy();

        let mut open_modal_req = false;
        ui::topbar::draw(ctx, self.state.as_ref(), &mut self.active_tab, &mut open_modal_req, busy, &mut pending_actions);
        if open_modal_req {
            self.add_modal.reset_open();
        }

        if let Some(st) = &self.state {
            ui::warnings::draw_banner(ctx, st, &mut self.warnings_expanded, busy, &mut pending_actions);
        }

        ui::console::draw(ctx, &mut self.console, &mut pending_actions);

        if let Some(st) = &self.state {
            ui::inspector::draw(
                ctx,
                st,
                self.selected_module.as_deref(),
                self.module_detail.as_ref(),
                &mut self.inspector,
                busy,
                &mut pending_actions,
            );
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_BASE).inner_margin(egui::Margin::same(10)))
            .show(ctx, |ui| {
                if let Some(st) = &self.state {
                    match self.active_tab {
                        MainTab::Modules => ui::modules::draw(ui, st, &mut self.selected_module, &mut self.module_filter, busy, &mut pending_actions),
                        MainTab::Plugins => ui::plugins::draw(ui, st, &mut self.test_pkg, &mut self.test_filter, busy, &mut pending_actions),
                        MainTab::GitGraph => ui::plugins::draw_git_graph(ui, st, busy, &mut pending_actions),
                    }
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Loading WinRust workspace state...");
                        });
                    });
                }
            });

        ui::modal::draw(ctx, &mut self.add_modal, &mut pending_actions);
        ui::modal::draw_delete(ctx, &mut self.delete_modal, &mut pending_actions);

        // Floating toast notification
        if let Some(t) = &self.toast {
            let col = if t.is_err { theme::RED } else { theme::GREEN };
            egui::Area::new(egui::Id::new("toast_area"))
                .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -44.0])
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::BG_ELEVATED)
                        .stroke(egui::Stroke::new(1.0_f32, col))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(12, 7))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new(&t.message).size(12.0).strong().color(col));
                        });
                });
        }

        for act in pending_actions {
            if let Action::PromptDeleteModule(name) = act {
                if let Some(m) = self.state.as_ref().and_then(|s| s.modules.iter().find(|m| m.name == name)) {
                    self.delete_modal.open_for(m);
                }
                continue;
            }
            actions::dispatch(act, &self.main_root, self.state.as_ref(), &self.runner, &self.tx, ctx);
        }
    }
}

fn main() -> eframe::Result<()> {
    let icon = egui::IconData { rgba: ICON_RGBA.to_vec(), width: 64, height: 64 };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WinRust Dev Tools")
            .with_inner_size([1240.0, 760.0])
            .with_min_inner_size([920.0, 560.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native("WinRust Dev Tools", opts, Box::new(|cc| Ok(Box::new(DevToolsApp::new(cc)))))
}
