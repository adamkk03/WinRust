use crate::git::{self, CREATE_NO_WINDOW};
use crate::models::{AppEvent, AppState};
use crate::runner::{JobRunner, JobSpec, ps_spec};
use crate::state;
use eframe::egui;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::thread;

#[derive(Debug, Clone)]
pub enum Action {
    Refresh,
    FetchAll,
    SyncNow { fetch: bool, check: bool, build: bool },
    ToggleModule { name: String, enabled: bool },
    SetAutoSync(bool),
    CreateWorktree(String),
    CreateAllWorktrees,
    RemoveWorktree(String),
    UpdateModule { name: String, rebase: bool },
    UpdateAll,
    PushAll,
    AddModule { name: String, branch: String, plugins: Vec<String>, description: String, create_branch: bool },
    PromptDeleteModule(String),
    DeleteModule { name: String, force: bool, keep_branch: bool },
    AbortMainGitOp,
    UpdateModuleMeta { name: String, plugins: Vec<String>, description: String },
    RemoveModule(String),
    InstallHooks,
    UninstallHooks,
    GitCommit { name: String, message: String },
    GitPull(String),
    GitPush(String),
    GitForcePush(String),
    GitStash(String),
    PruneWorktrees,
    CheckPlugin(String),
    CheckAll,
    TestFilter { package: Option<String>, filter: String },
    AdrCheck,
    BuildFast,
    BuildPlugins,
    BuildAll,
    BuildLauncher,
    BuildDevTools,
    InstallPlugin(String),
    InstallEnabled,
    OpenFolder(PathBuf),
    OpenTerminal(PathBuf),
    InspectModule(String),
    CancelJob,
}

fn cmd_spec(label: impl Into<String>, program: &str, args: Vec<String>, cwd: PathBuf, display: impl Into<String>) -> JobSpec {
    JobSpec { label: label.into(), program: program.into(), args, cwd, display_cmd: display.into(), hide_window: true }
}

fn ps_cmd(label: impl Into<String>, script: String, cwd: PathBuf, display: impl Into<String>) -> JobSpec {
    cmd_spec(label, "powershell.exe", vec!["-NoProfile".into(), "-Command".into(), script], cwd, display)
}

pub fn dispatch(action: Action, root: &Path, st: Option<&AppState>, runner: &JobRunner, tx: &Sender<AppEvent>, ctx: &egui::Context) {
    let run = |spec: JobSpec| {
        if let Err(e) = runner.spawn(spec, root.to_path_buf()) {
            toast(tx, ctx, true, e);
        }
    };
    match action {
        Action::Refresh => runner.trigger_refresh(root.to_path_buf()),
        Action::CancelJob => { runner.cancel(); }
        Action::OpenFolder(p) => open_in_file_manager(root, &p),
        Action::OpenTerminal(p) => {
            let _ = Command::new("cmd.exe")
                .args(["/C", "start", "powershell.exe", "-NoExit", "-Command", &format!("Set-Location -LiteralPath '{}'", p.display())])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
        }
        Action::InspectModule(name) => fetch_module_detail(root, st, &name, tx, ctx),
        Action::ToggleModule { name, enabled } => apply_cfg(state::set_module_enabled(root, &name, enabled), format!("{name} {}", if enabled { "enabled" } else { "disabled" }), root, runner, tx, ctx),
        Action::SetAutoSync(v) => apply_cfg(state::set_auto_sync(root, v), format!("Auto-sync {}", if v { "enabled" } else { "disabled" }), root, runner, tx, ctx),
        Action::UpdateModuleMeta { name, plugins, description } => apply_cfg(state::update_module_meta(root, &name, plugins, description), format!("Updated metadata for {name}"), root, runner, tx, ctx),
        Action::RemoveModule(name) => apply_cfg(state::remove_module(root, &name), format!("Removed {name} from modules.json"), root, runner, tx, ctx),
        Action::FetchAll => run(ps_cmd(
            "Fetch upstream & origin (--prune)",
            "git fetch --prune upstream; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; git fetch --prune origin; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; Write-Output 'Fetch & prune complete.'".into(),
            root.to_path_buf(),
            "git fetch --prune upstream && git fetch --prune origin",
        )),
        Action::AbortMainGitOp => run(ps_cmd(
            "Abort stuck git op in main checkout",
            "git merge --abort 2>$null; git rebase --abort 2>$null; git cherry-pick --abort 2>$null; git status -sb".into(),
            root.to_path_buf(),
            "git merge/rebase --abort",
        )),
        Action::PromptDeleteModule(_) => {}
        Action::DeleteModule { name, force, keep_branch } => {
            let mut a = vec!["delete-module", name.as_str()];
            if force { a.push("-Force"); }
            if keep_branch { a.push("-KeepBranch"); }
            run(ps_spec(root, format!("Delete module {name}"), r"project\sync\sync.ps1", &a));
        }
        Action::SyncNow { fetch, check, build } => {
            let mut a = vec!["sync"];
            if fetch { a.push("-Fetch"); }
            if check { a.push("-Check"); }
            if build { a.push("-Build"); }
            run(ps_spec(root, "Sync synced-main", r"project\sync\sync.ps1", &a));
        }
        Action::CreateWorktree(n) => run(ps_spec(root, format!("Create worktree: {n}"), r"project\sync\sync.ps1", &["worktree", &n])),
        Action::CreateAllWorktrees => run(ps_spec(root, "Create all worktrees", r"project\sync\sync.ps1", &["worktrees"])),
        Action::RemoveWorktree(n) => run(ps_spec(root, format!("Remove worktree: {n}"), r"project\sync\sync.ps1", &["remove-worktree", &n])),
        Action::UpdateModule { name, rebase } => {
            let mut a = vec!["update-module", name.as_str(), "-Fetch"];
            if rebase { a.push("-Rebase"); }
            run(ps_spec(root, format!("Update {name}"), r"project\sync\sync.ps1", &a));
        }
        Action::AddModule { name, branch, plugins, description, create_branch } => {
            let script = crate::runner::resolve_script(root, r"project\sync\sync.ps1");
            let mut args = vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), script.display().to_string(), "add-module".into(), name.clone()];
            if !branch.is_empty() { args.extend(["-Branch".into(), branch]); }
            if !plugins.is_empty() { args.extend(["-Plugins".into(), plugins.join(",")]); }
            if !description.is_empty() { args.extend(["-Description".into(), description]); }
            if create_branch { args.push("-CreateBranch".into()); }
            run(cmd_spec(format!("Add module {name}"), "powershell.exe", args, root.to_path_buf(), format!("sync.ps1 add-module {name}")));
        }
        Action::InstallHooks => run(ps_spec(root, "Install auto-sync hooks", r"project\sync\sync.ps1", &["install-hooks"])),
        Action::UninstallHooks => run(ps_spec(root, "Uninstall auto-sync hooks", r"project\sync\sync.ps1", &["uninstall-hooks"])),
        Action::GitCommit { name, message } => {
            if message.trim().is_empty() { toast(tx, ctx, true, "Commit message cannot be empty.".into()); return; }
            let Some(wt) = find_worktree(st, &name) else { toast(tx, ctx, true, format!("Create a worktree for '{name}' first.")); return; };
            let esc = message.replace('\'', "''");
            run(ps_cmd(format!("Commit in {name}"), format!("git add -A; if ($LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}; git commit -m '{esc}'"), PathBuf::from(&wt), format!("git -C {name} add -A && git commit -m \"{message}\"")));
        }
        Action::GitPull(name) => {
            let Some(wt) = find_worktree(st, &name) else { toast(tx, ctx, true, format!("Create a worktree for '{name}' first.")); return; };
            run(cmd_spec(format!("Pull {name} from origin"), "git", vec!["pull".into(), "--no-edit".into()], PathBuf::from(&wt), format!("git -C {name} pull --no-edit")));
        }
        Action::GitPush(name) => {
            let br = find_branch(st, &name).unwrap_or(name);
            run(cmd_spec(format!("Push {br} -> origin"), "git", vec!["push".into(), "-u".into(), "origin".into(), br.clone()], root.to_path_buf(), format!("git push -u origin {br}")));
        }
        Action::GitForcePush(name) => {
            let br = find_branch(st, &name).unwrap_or(name);
            run(cmd_spec(format!("Force push {br} -> origin"), "git", vec!["push".into(), "--force-with-lease".into(), "-u".into(), "origin".into(), br.clone()], root.to_path_buf(), format!("git push --force-with-lease -u origin {br}")));
        }
        Action::GitStash(name) => {
            let Some(wt) = find_worktree(st, &name) else { toast(tx, ctx, true, format!("No worktree for '{name}'.")); return; };
            run(cmd_spec(format!("Stash {name}"), "git", vec!["stash".into(), "push".into(), "-u".into(), "-m".into(), format!("devtools-stash-{name}")], PathBuf::from(&wt), format!("git -C {name} stash push -u")));
        }
        Action::PruneWorktrees => run(cmd_spec("Prune stale worktrees", "git", vec!["worktree".into(), "prune".into(), "-v".into()], root.to_path_buf(), "git worktree prune -v")),
        Action::CheckPlugin(pkg) => {
            if pkg == "rust-search" {
                run(ps_cmd("Check rust-search", "cargo clippy --locked --all-targets -- -D warnings; if ($LASTEXITCODE -eq 0) { cargo test --locked }".into(), root.join(r"plugins\rust-search"), "cargo clippy + test (rust-search)"));
            } else {
                run(ps_spec(root, format!("Check {pkg}"), r"scripts\check.ps1", &["-p", &pkg]));
            }
        }
        Action::CheckAll => run(ps_spec(root, "Full workspace check", r"scripts\check.ps1", &[])),
        Action::TestFilter { package, filter } => {
            let mut args = vec!["test".into(), "--locked".into()];
            match package.as_deref() {
                Some(p) if !p.is_empty() && p != "all" => args.extend(["-p".into(), p.into()]),
                _ => args.push("--workspace".into()),
            }
            if !filter.trim().is_empty() { args.push(filter.trim().into()); }
            let disp = format!("cargo {}", args.join(" "));
            run(cmd_spec("Cargo test", "cargo", args, root.to_path_buf(), disp));
        }
        Action::AdrCheck => run(cmd_spec("ADR-0001 line check", "python", vec!["-X".into(), "utf8".into(), r"scripts\check-adr-lines.py".into()], root.to_path_buf(), "python -X utf8 scripts/check-adr-lines.py")),
        Action::UpdateAll => run(ps_spec(root, "Update all enabled modules", r"project\sync\sync.ps1", &["update-all", "-Fetch"])),
        Action::PushAll => {
            let Some(s) = st else {
                toast(tx, ctx, true, "Workspace state not loaded yet.".into());
                return;
            };
            let branches = push_all_candidates(s);
            if branches.is_empty() {
                toast(tx, ctx, false, "No enabled modules to push.".into());
                return;
            }
            let display = format!("git push -u origin ({})", branches.join(", "));
            run(ps_cmd("Push all enabled modules", build_push_all_script(&branches), root.to_path_buf(), display));
        }
        Action::BuildFast => run(ps_spec(root, "Fast build enabled plugins", r"project\sync\sync.ps1", &["build", "-Fast"])),
        Action::BuildPlugins => run(ps_spec(root, "Build all plugins (payload)", r"scripts\build-plugins.ps1", &[])),
        Action::BuildAll => run(ps_spec(root, "Full release build", r"scripts\build-all.ps1", &[])),
        Action::BuildLauncher => run(cmd_spec("Build plugin-launcher", "cargo", vec!["build".into(), "--release".into(), "--locked".into(), "-p".into(), "plugin-launcher".into()], root.to_path_buf(), "cargo build --release --locked -p plugin-launcher")),
        Action::BuildDevTools => run(cmd_spec("Build dev-tools", "cargo", vec!["build".into(), "--release".into()], root.join(r"tools\dev-tools"), "cargo build --release (tools/dev-tools)")),
        Action::InstallPlugin(pkg) => run(ps_spec(root, format!("Install {pkg} (UAC)"), r"scripts\update-plugin.ps1", &[&pkg])),
        Action::InstallEnabled => run(ps_spec(root, "Install enabled plugins (UAC)", r"project\sync\sync.ps1", &["install"])),
    }
}

fn apply_cfg(res: Result<(), String>, ok_msg: String, root: &Path, runner: &JobRunner, tx: &Sender<AppEvent>, ctx: &egui::Context) {
    match res {
        Ok(()) => {
            toast(tx, ctx, false, ok_msg);
            runner.trigger_refresh(root.to_path_buf());
        }
        Err(e) => toast(tx, ctx, true, e),
    }
}

fn toast(tx: &Sender<AppEvent>, ctx: &egui::Context, is_err: bool, message: String) {
    let _ = tx.send(AppEvent::Toast { is_err, message });
    ctx.request_repaint();
}

fn open_in_file_manager(root: &Path, target: &Path) {
    let mut candidates = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles") {
        candidates.push(PathBuf::from(pf).join("rust-explorer").join("rust-explorer.exe"));
    }
    candidates.push(root.join("payload").join("rust-explorer.exe"));
    candidates.push(root.join("target").join("release").join("rust-explorer.exe"));

    if let Some(rx) = candidates.into_iter().find(|p| p.is_file())
        && Command::new(rx).arg(target).spawn().is_ok()
    {
        return;
    }
    let _ = Command::new("explorer.exe").arg(target).spawn();
}

fn find_worktree(st: Option<&AppState>, name: &str) -> Option<String> {
    st?.modules.iter().find(|m| m.name == name).and_then(|m| m.worktree.clone())
}

fn find_branch(st: Option<&AppState>, name: &str) -> Option<String> {
    st?.modules.iter().find(|m| m.name == name).map(|m| m.branch.clone())
}

fn push_all_candidates(st: &AppState) -> Vec<String> {
    st.modules
        .iter()
        .filter(|m| {
            m.enabled
                && m.exists
                && !m.remote_gone
                && m.branch != st.synced_branch
                && m.branch != st.main_branch
        })
        .map(|m| m.branch.clone())
        .collect()
}

fn build_push_all_script(branches: &[String]) -> String {
    let list = branches
        .iter()
        .map(|b| format!("'{}'", b.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "$branches = @({list}); \
$pushed = 0; $skipped = 0; $failed = @(); \
foreach ($b in $branches) {{ \
  & git rev-parse --verify \"refs/heads/$b\" 2>$null | Out-Null; \
  if ($LASTEXITCODE -ne 0) {{ Write-Output \"[push-all] Skipping $($b): local branch missing\"; $skipped++; continue }}; \
  $hasOrigin = $true; \
  & git rev-parse --verify \"refs/remotes/origin/$b\" 2>$null | Out-Null; \
  if ($LASTEXITCODE -ne 0) {{ $hasOrigin = $false }}; \
  if (-not $hasOrigin) {{ \
    $tracked = (& git config --get \"branch.$b.remote\" 2>$null); \
    if (\"$tracked\".Trim() -eq 'origin') {{ Write-Output \"[push-all] Skipping $($b): remote branch deleted\"; $skipped++; continue }}; \
    $needsPush = $true; \
  }} else {{ \
    $ahead = (& git rev-list --count \"origin/$b..$b\" 2>$null); \
    $aheadStr = \"$ahead\".Trim(); \
    $needsPush = ($LASTEXITCODE -eq 0 -and $aheadStr -match '^\\d+$' -and [int]$aheadStr -gt 0); \
  }}; \
  if (-not $needsPush) {{ Write-Output \"[push-all] $($b): already up to date with origin\"; $skipped++; continue }}; \
  Write-Output \"[push-all] Pushing $b -> origin...\"; \
  & git push -u origin $b; \
  if ($LASTEXITCODE -eq 0) {{ $pushed++ }} else {{ Write-Error \"[push-all] Failed to push $b (exit $LASTEXITCODE)\"; $failed += $b }}; \
}}; \
Write-Output \"[push-all] Done: $pushed pushed, $skipped skipped/up-to-date, $($failed.Count) failed.\"; \
if ($failed.Count -gt 0) {{ Write-Error \"[push-all] Failed branches: $($failed -join ', ')\"; exit 1 }}"
    )
}

fn fetch_module_detail(root: &Path, st: Option<&AppState>, name: &str, tx: &Sender<AppEvent>, ctx: &egui::Context) {
    let Some(s) = st else { return };
    let Some(m) = s.modules.iter().find(|m| m.name == name) else { return };
    let (root, base, mname, branch, wt, tx, ctx) = (root.to_path_buf(), s.base_ref.clone(), m.name.clone(), m.branch.clone(), m.worktree.clone(), tx.clone(), ctx.clone());
    thread::spawn(move || {
        let detail = git::module_detail(&root, &base, &mname, &branch, wt);
        let _ = tx.send(AppEvent::ModuleDetail(detail));
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModuleState;

    fn sample_module(name: &str, enabled: bool, exists: bool, remote_gone: bool) -> ModuleState {
        ModuleState {
            name: name.into(),
            branch: name.into(),
            enabled,
            plugins: vec![],
            description: String::new(),
            exists,
            tip: "12345678".into(),
            behind_base: 0,
            ahead_base: 1,
            has_origin: !remote_gone,
            remote_gone,
            behind_origin: 0,
            ahead_origin: 1,
            in_synced: true,
            worktree: None,
            dirty_count: 0,
            conflicts_base: vec![],
            conflicts_synced: vec![],
        }
    }

    fn sample_state(modules: Vec<ModuleState>) -> AppState {
        AppState {
            main_root: r"C:\repo".into(),
            current_branch: "synced-main".into(),
            main_clean: true,
            main_in_git_op: false,
            main_dirty_count: 0,
            base_ref: "upstream/main".into(),
            base_sha: "aaaaaaaa".into(),
            main_branch: "main".into(),
            main_sha: "aaaaaaaa".into(),
            synced_branch: "synced-main".into(),
            synced_sha: "bbbbbbbb".into(),
            synced_up_to_date: true,
            synced_updated_at: None,
            auto_sync: true,
            hooks_installed: 4,
            hooks_total: 4,
            worktrees_root: r"C:\wt".into(),
            launcher_built: true,
            payload_count: 1,
            rerere_enabled: true,
            modules,
            warnings: vec![],
            plugins: vec![],
            graph_lines: vec![],
            branches: vec![],
            active_job: None,
            recent_jobs: vec![],
        }
    }

    #[test]
    fn push_all_candidates_excludes_disabled_missing_remote_gone_and_protected() {
        let st = sample_state(vec![
            sample_module("dev-tools", true, true, false),
            sample_module("disabled-mod", false, true, false),
            sample_module("missing-mod", true, false, false),
            sample_module("merged-pr", true, true, true),
            sample_module("synced-main", true, true, false),
            sample_module("main", true, true, false),
            sample_module("project", true, true, false),
        ]);
        assert_eq!(push_all_candidates(&st), vec!["dev-tools", "project"]);
    }

    #[test]
    fn build_push_all_script_escapes_branch_names() {
        let script = build_push_all_script(&["feat/a".into(), "o'b".into()]);
        assert!(script.contains("$branches = @('feat/a', 'o''b');"));
        assert!(script.contains("& git push -u origin $b;"));
        assert!(script.contains("exit 1"));
    }
}
