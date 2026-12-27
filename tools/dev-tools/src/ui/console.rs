use crate::actions::Action;
use crate::models::{JobSummary, LogEntry};
use crate::theme::{self, AMBER, BG_SURFACE, BORDER, CYAN, GREEN, RED, TEXT, TEXT_DIM, TEXT_MUTED};
use eframe::egui::{self, Margin, RichText, Stroke};

pub struct ConsoleState {
    pub open: bool,
    pub filter: String,
    pub auto_scroll: bool,
    pub logs: Vec<LogEntry>,
    pub active_job: Option<JobSummary>,
    pub recent_jobs: Vec<JobSummary>,
}

impl Default for ConsoleState {
    fn default() -> Self {
        Self {
            open: true,
            filter: String::new(),
            auto_scroll: true,
            logs: Vec::new(),
            active_job: None,
            recent_jobs: Vec::new(),
        }
    }
}

impl ConsoleState {
    pub fn push_log(&mut self, entry: LogEntry) {
        self.logs.push(entry);
        if self.logs.len() > 3000 {
            let drain = self.logs.len() - 2500;
            self.logs.drain(0..drain);
        }
    }
}

pub fn draw(ctx: &egui::Context, con: &mut ConsoleState, actions: &mut Vec<Action>) {
    let default_h = if con.open { 185.0 } else { 32.0 };
    egui::TopBottomPanel::bottom("console_panel")
        .resizable(con.open)
        .default_height(default_h)
        .min_height(32.0)
        .max_height(460.0)
        .frame(
            egui::Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER))
                .inner_margin(Margin::symmetric(10, 5)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let icon = if con.open { "v" } else { "^" };
                if ui.small_button(icon).clicked() {
                    con.open = !con.open;
                }
                ui.label(RichText::new("TASK RUNNER & CONSOLE").size(11.0).strong().color(TEXT_DIM));

                if let Some(job) = &con.active_job {
                    ui.spinner();
                    theme::pill(ui, &format!("RUNNING: {}", job.label), CYAN);
                    if theme::accent_button(ui, "Cancel", RED).clicked() {
                        actions.push(Action::CancelJob);
                    }
                } else if let Some(last) = con.recent_jobs.first() {
                    let ok = last.exit_code == Some(0);
                    let ms = last.duration_ms.unwrap_or(0);
                    let dur = if ms >= 1000 { format!("{:.1}s", ms as f64 / 1000.0) } else { format!("{ms}ms") };
                    theme::pill(
                        ui,
                        &format!("{} ({}, {})", last.label, if ok { "OK" } else { "FAIL" }, dur),
                        if ok { GREEN } else { RED },
                    );
                }

                // Compact recent history pills
                for j in con.recent_jobs.iter().skip(1).take(3) {
                    let ok = j.exit_code == Some(0);
                    theme::pill(ui, &j.label, if ok { TEXT_MUTED } else { RED });
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Clear").clicked() {
                        con.logs.clear();
                    }
                    if ui.small_button("Copy").clicked() {
                        let all: String = con.logs.iter().map(|e| e.line.as_str()).collect::<Vec<_>>().join("\n");
                        ui.ctx().copy_text(all);
                    }
                    ui.checkbox(&mut con.auto_scroll, "Auto-scroll");
                    ui.add(egui::TextEdit::singleline(&mut con.filter).hint_text("Filter output...").desired_width(140.0));
                });
            });

            if !con.open {
                return;
            }
            ui.add_space(4.0);

            let q = con.filter.trim().to_lowercase();
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(8, 11, 18))
                .stroke(Stroke::new(1.0_f32, BORDER))
                .corner_radius(egui::CornerRadius::same(4))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("console_log_scroll")
                        .stick_to_bottom(con.auto_scroll)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if con.logs.is_empty() {
                                ui.label(RichText::new("Ready. Run a sync, build, git op, or test to stream live output here.").monospace().size(11.0).color(TEXT_DIM));
                            }
                            for entry in &con.logs {
                                if !q.is_empty() && !entry.line.to_lowercase().contains(&q) {
                                    continue;
                                }
                                let col = line_color(entry);
                                ui.label(RichText::new(&entry.line).monospace().size(11.0).color(col));
                            }
                        });
                });
        });
}

fn line_color(entry: &LogEntry) -> egui::Color32 {
    let lower = entry.line.to_lowercase();
    if entry.line.starts_with("$ ") {
        CYAN
    } else if lower.contains("error") || lower.contains("failed") || lower.contains("conflict") {
        RED
    } else if lower.contains("warning") || lower.contains("warn") {
        AMBER
    } else if lower.contains("... ok") || lower.contains("check: ok") || lower.contains("refreshed") || entry.line.starts_with("[sync]") {
        GREEN
    } else if entry.is_err {
        TEXT_MUTED
    } else {
        TEXT
    }
}
