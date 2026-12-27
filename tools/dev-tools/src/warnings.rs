use crate::models::{JobSummary, ModuleState, ModulesConfig, WarningItem};

#[allow(clippy::too_many_arguments)]
pub fn compute(
    cfg: &ModulesConfig,
    current_branch: &str,
    main_clean: bool,
    main_in_git_op: bool,
    main_dirty_count: usize,
    synced_up_to_date: bool,
    hooks_installed: usize,
    hooks_total: usize,
    launcher_built: bool,
    payload_count: usize,
    modules: &[ModuleState],
    recent_jobs: &[JobSummary],
) -> Vec<WarningItem> {
    let mut w = Vec::new();
    if main_in_git_op {
        w.push(item(
            "main-git-op", "error", "Main checkout has an in-progress merge or rebase",
            "Abort the stuck git operation in WinRust-BorderFx to unlock syncing.".into(),
            None, Some(("Abort Git Op", "abort_main_git_op", "")),
        ));
    } else if !main_clean {
        w.push(item(
            "main-dirty", "error", "Main checkout has uncommitted changes",
            format!("{main_dirty_count} modified tracked file(s) in main checkout. Sync is blocked until clean."),
            None, Some(("Open Folder", "open_folder", &cfg.synced_branch)),
        ));
    }
    if current_branch != cfg.synced_branch {
        w.push(item(
            "wrong-branch", "warn", format!("Main checkout is on '{current_branch}', not '{}'", cfg.synced_branch),
            "Keep main checkout on the synced branch so auto-sync hooks and builds target the combined tree.".into(),
            None, Some(("Sync & Switch", "sync_now", "")),
        ));
    }
    if !synced_up_to_date {
        w.push(item(
            "needs-sync", "warn", format!("'{}' is out of sync with enabled modules or {}", cfg.synced_branch, cfg.base_ref),
            "Rebuild the synced branch to include all current module tips.".into(),
            None, Some(("Sync Now", "sync_now", "")),
        ));
    }
    for m in modules {
        if m.remote_gone {
            w.push(item(
                &format!("remote-gone-{}", m.name), "info", format!("{}: remote branch deleted (PR merged?)", m.name),
                format!("origin/{} no longer exists. You can safely delete its worktree and local branch.", m.branch),
                Some(&m.name), Some(("Delete Module", "delete_module", &m.name)),
            ));
        }
    }
    for m in modules.iter().filter(|m| m.enabled) {
        if !m.conflicts_base.is_empty() {
            w.push(item(
                &format!("conflict-base-{}", m.name), "error", format!("{}: merge conflict with {}", m.name, cfg.base_ref),
                format!("Conflicting files: {}", m.conflicts_base.join(", ")),
                Some(&m.name), Some(("Update Module", "update_module", &m.name)),
            ));
        }
        if !m.conflicts_synced.is_empty() {
            w.push(item(
                &format!("conflict-sync-{}", m.name), "error", format!("{}: conflict merging into {}", m.name, cfg.synced_branch),
                format!("Conflicting files: {}", m.conflicts_synced.join(", ")),
                Some(&m.name), Some(("Try Sync", "sync_now", "")),
            ));
        }
        if m.behind_base > 0 {
            w.push(item(
                &format!("behind-{}", m.name), "warn", format!("{} is {} commit(s) behind {}", m.name, m.behind_base, cfg.base_ref),
                "Update this module branch from upstream/main to keep its PR fresh.".into(),
                Some(&m.name), Some(("Update Module", "update_module", &m.name)),
            ));
        }
        if m.dirty_count > 0 {
            w.push(item(
                &format!("dirty-{}", m.name), "info", format!("{} worktree has {} uncommitted change(s)", m.name, m.dirty_count),
                "Commit inside the module worktree to auto-sync into the build branch.".into(),
                Some(&m.name), Some(("Open Worktree", "open_folder", &m.name)),
            ));
        }
        if m.ahead_origin > 0 {
            w.push(item(
                &format!("unpushed-{}", m.name), "info", format!("{} has {} unpushed commit(s)", m.name, m.ahead_origin),
                format!("Push {} to origin to update its remote PR branch.", m.branch),
                Some(&m.name), Some(("Push Branch", "git_push", &m.name)),
            ));
        }
        if m.worktree.is_none() {
            w.push(item(
                &format!("no-wt-{}", m.name), "info", format!("No separate worktree for enabled module '{}'", m.name),
                "Create a dedicated worktree so work on this module stays isolated.".into(),
                Some(&m.name), Some(("Create Worktree", "create_worktree", &m.name)),
            ));
        }
    }
    if hooks_installed < hooks_total {
        w.push(item(
            "hooks-missing", "warn", format!("Auto-sync git hooks incomplete ({hooks_installed}/{hooks_total})"),
            "Install hooks so commits in module worktrees automatically rebuild synced-main.".into(),
            None, Some(("Install Hooks", "install_hooks", "")),
        ));
    }
    if !launcher_built {
        w.push(item(
            "no-launcher", "warn", "plugin-launcher.exe is not built",
            "Installing/updating live plugins requires target/release/plugin-launcher.exe.".into(),
            None, Some(("Build Launcher", "build_launcher", "")),
        ));
    }
    if payload_count == 0 {
        w.push(item(
            "empty-payload", "warn", "payload\\ directory has no built plugins",
            "Run Build Plugins to compile and stage executables into payload\\.".into(),
            None, Some(("Build Plugins", "build_plugins", "")),
        ));
    }
    if let Some(last) = recent_jobs.first()
        && let Some(code) = last.exit_code
        && code != 0
    {
        w.push(item(
            "last-job-failed", "error", format!("Last job failed: {} (exit {code})", last.label),
            format!("Command: {}", last.command), None, None,
        ));
    }
    w
}

fn item(
    id: &str,
    severity: &str,
    title: impl Into<String>,
    detail: String,
    module: Option<&str>,
    action: Option<(&str, &str, &str)>,
) -> WarningItem {
    WarningItem {
        id: id.into(),
        severity: severity.into(),
        title: title.into(),
        detail,
        module: module.map(Into::into),
        action_label: action.map(|a| a.0.into()),
        action_cmd: action.map(|a| a.1.into()),
        action_target: action.and_then(|a| (!a.2.is_empty()).then(|| a.2.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warnings_flag_conflicts_dirty_and_stale_sync() {
        let cfg = ModulesConfig {
            base_ref: "upstream/main".into(),
            main_branch: "main".into(),
            synced_branch: "synced-main".into(),
            worktrees_root: r"C:\wt".into(),
            auto_sync: true,
            modules: vec![],
        };
        let mods = vec![ModuleState {
            name: "mod-a".into(),
            branch: "mod-a".into(),
            enabled: true,
            plugins: vec!["topbar".into()],
            description: String::new(),
            exists: true,
            tip: "12345678".into(),
            behind_base: 2,
            ahead_base: 1,
            has_origin: true,
            remote_gone: false,
            behind_origin: 0,
            ahead_origin: 1,
            in_synced: false,
            worktree: None,
            dirty_count: 0,
            conflicts_base: vec!["a.rs".into()],
            conflicts_synced: vec![],
        }];
        let ws = compute(&cfg, "main", false, false, 2, false, 0, 3, false, 0, &mods, &[]);
        let ids: Vec<&str> = ws.iter().map(|w| w.id.as_str()).collect();
        assert!(ids.contains(&"main-dirty"));
        assert!(ids.contains(&"needs-sync"));
        assert!(ids.contains(&"conflict-base-mod-a"));
        assert!(ids.contains(&"behind-mod-a"));
        assert!(ids.contains(&"unpushed-mod-a"));
        assert!(ids.contains(&"hooks-missing"));
    }
}
