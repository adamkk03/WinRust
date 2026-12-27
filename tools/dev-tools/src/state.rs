use crate::git;
use crate::models::{
    AppState, JobSummary, ModuleConfig, ModuleState, ModulesConfig, PluginState, SyncStamp,
};
use crate::warnings;
use std::fs;
use std::path::{Path, PathBuf};

const HOOK_NAMES: [&str; 4] = ["pre-commit", "post-commit", "post-merge", "post-rewrite"];
const HOOK_MARKER: &str = "# winrust-multi-module-sync-hook";

const KNOWN_PLUGINS: [(&str, &str, bool); 11] = [
    ("topbar", "topbar.exe", true),
    ("rust-settings", "rust-settings.exe", true),
    ("rust-explorer", "rust-explorer.exe", true),
    ("rtaskmgr-win32", "Task manager.exe", true),
    ("rust-search", "rs.exe", true),
    ("wintools", "wintools.exe", true),
    ("wiztree", "wiztree.exe", true),
    ("photoview", "photoview.exe", true),
    ("rust-shortcuts", "rust-shortcuts.exe", true),
    ("debloat", "debloat.exe", true),
    ("plugin-launcher", "plugin-launcher.exe", false),
];

pub fn config_path(root: &Path) -> PathBuf {
    root.join("project").join("sync").join("modules.json")
}

pub fn load_config(root: &Path) -> Result<ModulesConfig, String> {
    let raw = fs::read_to_string(config_path(root)).map_err(|e| format!("Failed to read modules.json: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("Invalid modules.json: {e}"))
}

pub fn save_config(root: &Path, cfg: &ModulesConfig) -> Result<(), String> {
    let text = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())? + "\n";
    fs::write(config_path(root), text).map_err(|e| format!("Failed to write modules.json: {e}"))
}

pub fn set_module_enabled(root: &Path, name: &str, enabled: bool) -> Result<(), String> {
    let mut cfg = load_config(root)?;
    let m = cfg.modules.iter_mut().find(|m| m.name == name).ok_or_else(|| format!("Unknown module: {name}"))?;
    m.enabled = enabled;
    save_config(root, &cfg)
}

pub fn set_auto_sync(root: &Path, enabled: bool) -> Result<(), String> {
    let mut cfg = load_config(root)?;
    cfg.auto_sync = enabled;
    save_config(root, &cfg)
}

pub fn update_module_meta(root: &Path, name: &str, plugins: Vec<String>, description: String) -> Result<(), String> {
    let mut cfg = load_config(root)?;
    let m = cfg.modules.iter_mut().find(|m| m.name == name).ok_or_else(|| format!("Unknown module: {name}"))?;
    m.plugins = plugins;
    m.description = description;
    save_config(root, &cfg)
}

pub fn remove_module(root: &Path, name: &str) -> Result<(), String> {
    let mut cfg = load_config(root)?;
    let before = cfg.modules.len();
    cfg.modules.retain(|m| m.name != name);
    if cfg.modules.len() == before {
        return Err(format!("Unknown module: {name}"));
    }
    save_config(root, &cfg)
}

pub fn build_state(root: &Path, active_job: Option<JobSummary>, recent_jobs: Vec<JobSummary>) -> Result<AppState, String> {
    let cfg = load_config(root)?;
    let common_dir = git::git_common_dir(root);
    let wt_map = git::worktree_map(root);

    let current_branch = git::current_branch(root);
    let main_dirty_count = git::tracked_dirty_count(root);
    let main_in_git_op = git::in_progress_git_op(root);
    let main_clean = main_dirty_count == 0 && !main_in_git_op;

    let base_full = git::rev_parse_full(root, &cfg.base_ref).unwrap_or_default();
    let main_full = git::rev_parse_full(root, &format!("refs/heads/{}", cfg.main_branch)).unwrap_or_default();
    let synced_full = git::rev_parse_full(root, &format!("refs/heads/{}", cfg.synced_branch)).unwrap_or_default();

    let stamp: Option<SyncStamp> = fs::read_to_string(common_dir.join("winrust-sync-state.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());

    let hooks_installed = HOOK_NAMES
        .iter()
        .filter(|h| {
            fs::read_to_string(common_dir.join("hooks").join(h))
                .map(|c| c.contains(HOOK_MARKER))
                .unwrap_or(false)
        })
        .count();

    let rerere_enabled = git::git_run(root, &["config", "--get", "rerere.enabled"]).1.eq_ignore_ascii_case("true");
    let launcher_built = root.join("target").join("release").join("plugin-launcher.exe").is_file();
    let payload_dir = root.join("payload");
    let payload_count = fs::read_dir(&payload_dir)
        .map(|rd| rd.flatten().filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("exe")).count())
        .unwrap_or(0);

    let mut modules = Vec::with_capacity(cfg.modules.len());
    for m in &cfg.modules {
        modules.push(inspect_module(root, &cfg, m, &base_full, &synced_full, &wt_map));
    }

    let synced_up_to_date = check_stamp_matches(&cfg, &base_full, &synced_full, &modules, stamp.as_ref());
    let warnings = warnings::compute(&cfg, &current_branch, main_clean, main_in_git_op, main_dirty_count, synced_up_to_date, hooks_installed, HOOK_NAMES.len(), launcher_built, payload_count, &modules, &recent_jobs);

    let plugins = KNOWN_PLUGINS
        .iter()
        .map(|(id, exe, installable)| {
            let in_payload = if *installable { payload_dir.join(exe).is_file() } else { launcher_built };
            let touched_by = modules
                .iter()
                .filter(|m| m.enabled && m.plugins.iter().any(|p| p == id))
                .map(|m| m.name.clone())
                .collect();
            PluginState { id: (*id).into(), exe_name: (*exe).into(), installable: *installable, in_payload, touched_by }
        })
        .collect();

    let graph_ref = if synced_full.is_empty() { cfg.base_ref.as_str() } else { cfg.synced_branch.as_str() };
    let graph_lines = git::graph_log(root, graph_ref, 22);
    let branches = git::list_branches(root);

    Ok(AppState {
        main_root: root.display().to_string(),
        current_branch,
        main_clean,
        main_in_git_op,
        main_dirty_count,
        base_ref: cfg.base_ref,
        base_sha: git::short_sha(&base_full),
        main_branch: cfg.main_branch,
        main_sha: git::short_sha(&main_full),
        synced_branch: cfg.synced_branch,
        synced_sha: git::short_sha(&synced_full),
        synced_up_to_date,
        synced_updated_at: stamp.map(|s| s.updated_at),
        auto_sync: cfg.auto_sync,
        hooks_installed,
        hooks_total: HOOK_NAMES.len(),
        worktrees_root: cfg.worktrees_root,
        launcher_built,
        payload_count,
        rerere_enabled,
        modules,
        warnings,
        plugins,
        graph_lines,
        branches,
        active_job,
        recent_jobs,
    })
}

fn inspect_module(
    root: &Path,
    cfg: &ModulesConfig,
    m: &ModuleConfig,
    base_full: &str,
    synced_full: &str,
    wt_map: &std::collections::HashMap<String, String>,
) -> ModuleState {
    let tip_full = git::rev_parse_full(root, &format!("refs/heads/{}", m.branch));
    let exists = tip_full.is_some();
    let tip = tip_full.as_deref().map(git::short_sha).unwrap_or_default();
    let (behind_base, ahead_base) = if exists && !base_full.is_empty() {
        git::ahead_behind(root, &cfg.base_ref, &m.branch)
    } else {
        (0, 0)
    };
    let origin_ref = format!("refs/remotes/origin/{}", m.branch);
    let has_origin = git::rev_parse_full(root, &origin_ref).is_some();
    let tracked_remote = git::git_run(root, &["config", "--get", &format!("branch.{}.remote", m.branch)]).1;
    let remote_gone = !has_origin && tracked_remote == "origin";
    let (behind_origin, ahead_origin) = if exists && has_origin {
        git::ahead_behind(root, &format!("origin/{}", m.branch), &m.branch)
    } else {
        (0, 0)
    };
    let in_synced = match (tip_full.as_deref(), synced_full.is_empty()) {
        (Some(t), false) => git::is_ancestor(root, t, synced_full),
        _ => false,
    };
    let worktree = wt_map.get(&m.branch).cloned();
    let dirty_count = worktree.as_deref().map(|w| git::dirty_lines(Path::new(w)).len()).unwrap_or(0);
    let conflicts_base = if exists && behind_base > 0 && ahead_base > 0 {
        git::predict_conflicts(root, &cfg.base_ref, &m.branch)
    } else {
        Vec::new()
    };
    let conflicts_synced = if exists && m.enabled && !in_synced && !synced_full.is_empty() {
        git::predict_conflicts(root, &cfg.synced_branch, &m.branch)
    } else {
        Vec::new()
    };

    ModuleState {
        name: m.name.clone(),
        branch: m.branch.clone(),
        enabled: m.enabled,
        plugins: m.plugins.clone(),
        description: m.description.clone(),
        exists,
        tip,
        behind_base,
        ahead_base,
        has_origin,
        remote_gone,
        behind_origin,
        ahead_origin,
        in_synced,
        worktree,
        dirty_count,
        conflicts_base,
        conflicts_synced,
    }
}

fn check_stamp_matches(
    cfg: &ModulesConfig,
    base_full: &str,
    synced_full: &str,
    modules: &[ModuleState],
    stamp: Option<&SyncStamp>,
) -> bool {
    let Some(st) = stamp else { return false };
    if st.synced_sha != synced_full || st.base_sha != base_full {
        return false;
    }
    let enabled: Vec<&ModuleState> = modules.iter().filter(|m| m.enabled).collect();
    if enabled.len() != st.modules.len() {
        return false;
    }
    enabled.iter().all(|m| {
        m.in_synced
            && !m.tip.is_empty()
            && st.modules.iter().any(|s| s.branch == m.branch && s.sha.starts_with(&m.tip))
    }) && cfg.synced_branch == st.synced_branch
}
