use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModulesConfig {
    pub base_ref: String,
    pub main_branch: String,
    pub synced_branch: String,
    pub worktrees_root: String,
    pub auto_sync: bool,
    pub modules: Vec<ModuleConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleConfig {
    pub name: String,
    pub branch: String,
    pub enabled: bool,
    #[serde(default)]
    pub plugins: Vec<String>,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStamp {
    pub synced_branch: String,
    pub synced_sha: String,
    pub base_ref: String,
    pub base_sha: String,
    pub updated_at: String,
    pub modules: Vec<SyncStampModule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStampModule {
    pub name: String,
    pub branch: String,
    pub sha: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub main_root: String,
    pub current_branch: String,
    pub main_clean: bool,
    pub main_in_git_op: bool,
    pub main_dirty_count: usize,
    pub base_ref: String,
    pub base_sha: String,
    pub main_branch: String,
    pub main_sha: String,
    pub synced_branch: String,
    pub synced_sha: String,
    pub synced_up_to_date: bool,
    pub synced_updated_at: Option<String>,
    pub auto_sync: bool,
    pub hooks_installed: usize,
    pub hooks_total: usize,
    pub worktrees_root: String,
    pub launcher_built: bool,
    pub payload_count: usize,
    pub rerere_enabled: bool,
    pub modules: Vec<ModuleState>,
    pub warnings: Vec<WarningItem>,
    pub plugins: Vec<PluginState>,
    pub graph_lines: Vec<String>,
    pub branches: Vec<BranchInfo>,
    pub active_job: Option<JobSummary>,
    pub recent_jobs: Vec<JobSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleState {
    pub name: String,
    pub branch: String,
    pub enabled: bool,
    pub plugins: Vec<String>,
    pub description: String,
    pub exists: bool,
    pub tip: String,
    pub behind_base: usize,
    pub ahead_base: usize,
    pub has_origin: bool,
    pub remote_gone: bool,
    pub behind_origin: usize,
    pub ahead_origin: usize,
    pub in_synced: bool,
    pub worktree: Option<String>,
    pub dirty_count: usize,
    pub conflicts_base: Vec<String>,
    pub conflicts_synced: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WarningItem {
    pub id: String,
    pub severity: String, // "error" | "warn" | "info"
    pub title: String,
    pub detail: String,
    pub module: Option<String>,
    pub action_label: Option<String>,
    pub action_cmd: Option<String>,
    pub action_target: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginState {
    pub id: String,
    pub exe_name: String,
    pub installable: bool,
    pub in_payload: bool,
    pub touched_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub sha: String,
    pub subject: String,
    pub upstream: String,
    pub is_head: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleDetail {
    pub name: String,
    pub branch: String,
    pub worktree: Option<String>,
    pub status_lines: Vec<String>,
    pub diff_stat: String,
    pub commits: Vec<CommitEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitEntry {
    pub sha: String,
    pub subject: String,
    pub age: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSummary {
    pub id: u64,
    pub label: String,
    pub command: String,
    pub running: bool,
    pub exit_code: Option<i32>,
    pub started_ms: u64,
    pub duration_ms: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct LogEntry {
    pub is_err: bool,
    pub line: String,
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    State(Box<AppState>),
    ModuleDetail(ModuleDetail),
    JobStart(JobSummary),
    JobLog(LogEntry),
    JobEnd(JobSummary),
    Toast { is_err: bool, message: String },
}
