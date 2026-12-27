use crate::git::CREATE_NO_WINDOW;
use crate::models::{AppEvent, JobSummary, LogEntry};
use eframe::egui;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc::Sender};
use std::thread;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const CLEAN_GIT_ENV: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

#[derive(Clone)]
pub struct JobRunner {
    next_id: Arc<AtomicU64>,
    active_pid: Arc<AtomicU32>,
    active_job: Arc<Mutex<Option<JobSummary>>>,
    recent_jobs: Arc<Mutex<Vec<JobSummary>>>,
    tx: Sender<AppEvent>,
    ctx: egui::Context,
}

#[derive(Debug, Clone)]
pub struct JobSpec {
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub display_cmd: String,
    pub hide_window: bool,
}

impl JobRunner {
    pub fn new(tx: Sender<AppEvent>, ctx: egui::Context) -> Self {
        Self {
            next_id: Arc::new(AtomicU64::new(1)),
            active_pid: Arc::new(AtomicU32::new(0)),
            active_job: Arc::new(Mutex::new(None)),
            recent_jobs: Arc::new(Mutex::new(Vec::new())),
            tx,
            ctx,
        }
    }

    pub fn active_snapshot(&self) -> Option<JobSummary> {
        self.active_job.lock().ok().and_then(|g| g.clone())
    }

    pub fn recent_snapshot(&self) -> Vec<JobSummary> {
        self.recent_jobs.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn is_busy(&self) -> bool {
        self.active_pid.load(Ordering::SeqCst) != 0
    }

    pub fn cancel(&self) -> bool {
        let pid = self.active_pid.load(Ordering::SeqCst);
        if pid == 0 {
            return false;
        }
        let mut kill = Command::new("taskkill");
        kill.args(["/F", "/T", "/PID", &pid.to_string()]);
        kill.creation_flags(CREATE_NO_WINDOW);
        let _ = kill.status();
        let _ = self.tx.send(AppEvent::JobLog(LogEntry {
            is_err: true,
            line: format!("[devtools] Cancelled process tree (PID {pid})"),
        }));
        self.ctx.request_repaint();
        true
    }

    pub fn spawn(&self, spec: JobSpec, main_root: PathBuf) -> Result<u64, String> {
        if self.is_busy() {
            return Err("Another task is already running. Wait or cancel it first.".into());
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let summary = JobSummary {
            id,
            label: spec.label.clone(),
            command: spec.display_cmd.clone(),
            running: true,
            exit_code: None,
            started_ms: now_ms,
            duration_ms: None,
        };
        if let Ok(mut g) = self.active_job.lock() {
            *g = Some(summary.clone());
        }
        let _ = self.tx.send(AppEvent::JobStart(summary.clone()));
        let _ = self.tx.send(AppEvent::JobLog(LogEntry {
            is_err: false,
            line: format!("$ {}", spec.display_cmd),
        }));
        self.ctx.request_repaint();

        let runner = self.clone();
        thread::spawn(move || {
            let started = Instant::now();
            let exit_code = run_process(&runner, &spec);
            runner.active_pid.store(0, Ordering::SeqCst);
            let done = JobSummary {
                running: false,
                exit_code: Some(exit_code),
                duration_ms: Some(started.elapsed().as_millis() as u64),
                ..summary
            };
            if let Ok(mut g) = runner.active_job.lock() {
                *g = None;
            }
            if let Ok(mut hist) = runner.recent_jobs.lock() {
                hist.insert(0, done.clone());
                hist.truncate(16);
            }
            let _ = runner.tx.send(AppEvent::JobEnd(done));
            runner.trigger_refresh(main_root);
        });
        Ok(id)
    }

    pub fn trigger_refresh(&self, root: PathBuf) {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let active = self.active_snapshot();
        let recent = self.recent_snapshot();
        thread::spawn(move || {
            match crate::state::build_state(&root, active, recent) {
                Ok(st) => {
                    let _ = tx.send(AppEvent::State(Box::new(st)));
                }
                Err(e) => {
                    let _ = tx.send(AppEvent::Toast { is_err: true, message: e });
                }
            }
            ctx.request_repaint();
        });
    }
}

fn run_process(runner: &JobRunner, spec: &JobSpec) -> i32 {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .current_dir(&spec.cwd)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for key in CLEAN_GIT_ENV {
        cmd.env_remove(key);
    }
    if spec.hide_window {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = runner.tx.send(AppEvent::JobLog(LogEntry {
                is_err: true,
                line: format!("Failed to start '{}': {e}", spec.program),
            }));
            runner.ctx.request_repaint();
            return -1;
        }
    };
    runner.active_pid.store(child.id(), Ordering::SeqCst);

    let out_handle = child.stdout.take().map(|stdout| {
        let tx = runner.tx.clone();
        let ctx = runner.ctx.clone();
        thread::spawn(move || stream_pipe(stdout, false, tx, ctx))
    });
    let err_handle = child.stderr.take().map(|stderr| {
        let tx = runner.tx.clone();
        let ctx = runner.ctx.clone();
        thread::spawn(move || stream_pipe(stderr, true, tx, ctx))
    });

    let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
    if let Some(h) = out_handle { let _ = h.join(); }
    if let Some(h) = err_handle { let _ = h.join(); }
    code
}

fn stream_pipe<R: std::io::Read>(reader: R, is_err: bool, tx: Sender<AppEvent>, ctx: egui::Context) {
    let buf = BufReader::new(reader);
    for line in buf.lines().map_while(Result::ok) {
        let _ = tx.send(AppEvent::JobLog(LogEntry { is_err, line }));
        ctx.request_repaint();
    }
}

pub fn resolve_script(root: &Path, script_rel: &str) -> PathBuf {
    let direct = root.join(script_rel);
    if direct.is_file() {
        return direct;
    }
    if script_rel.starts_with("project\\") || script_rel.starts_with("project/") {
        if let Ok(cfg) = crate::state::load_config(root) {
            let wt = PathBuf::from(&cfg.worktrees_root).join("project").join(script_rel);
            if wt.is_file() {
                return wt;
            }
        }
        if let Some(parent) = root.parent() {
            let sibling = parent.join("WinRust-modules").join("project").join(script_rel);
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    direct
}

pub fn ps_spec(root: &Path, label: impl Into<String>, script_rel: &str, extra_args: &[&str]) -> JobSpec {
    let script = resolve_script(root, script_rel);
    let mut args = vec![
        "-NoProfile".into(),
        "-ExecutionPolicy".into(),
        "Bypass".into(),
        "-File".into(),
        script.display().to_string(),
    ];
    for a in extra_args {
        args.push((*a).into());
    }
    let display_cmd = format!("powershell -File {script_rel} {}", extra_args.join(" ")).trim().to_string();
    JobSpec {
        label: label.into(),
        program: "powershell.exe".into(),
        args,
        cwd: root.to_path_buf(),
        display_cmd,
        hide_window: true,
    }
}
