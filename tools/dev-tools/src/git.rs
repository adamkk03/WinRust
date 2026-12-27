use crate::models::{BranchInfo, CommitEntry, ModuleDetail};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CLEAN_GIT_ENV: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_PREFIX",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
];

pub fn clean_git_cmd(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
    for key in CLEAN_GIT_ENV {
        cmd.env_remove(key);
    }
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

pub fn git_run(dir: &Path, args: &[&str]) -> (bool, String) {
    match clean_git_cmd(dir).args(args).output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            if text.trim().is_empty() && !out.stderr.is_empty() {
                text = String::from_utf8_lossy(&out.stderr).into_owned();
            }
            (out.status.success(), text.trim().to_string())
        }
        Err(e) => (false, e.to_string()),
    }
}

pub fn resolve_main_root() -> PathBuf {
    if let Ok(env_root) = std::env::var("WINRUST_ROOT") {
        let p = PathBuf::from(env_root);
        if p.join("project").join("sync").join("modules.json").exists() {
            return p;
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            candidates.push(anc.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for anc in cwd.ancestors() {
            candidates.push(anc.to_path_buf());
        }
    }
    candidates.push(PathBuf::from(r"C:\Users\Admin\Desktop\WinRust-BorderFx"));

    for c in candidates {
        if c.join("project").join("sync").join("modules.json").exists() {
            return c;
        }
        if c.join(".git").exists() {
            let (ok, common) = git_run(&c, &["rev-parse", "--git-common-dir"]);
            if ok && !common.is_empty() {
                let gpath = PathBuf::from(&common);
                let resolved = if gpath.is_absolute() { gpath } else { c.join(gpath) };
                if let Some(parent) = resolved.parent()
                    && parent.join("project").join("sync").join("modules.json").exists()
                {
                    return parent.to_path_buf();
                }
            }
        }
    }
    PathBuf::from(r"C:\Users\Admin\Desktop\WinRust-BorderFx")
}

pub fn git_common_dir(root: &Path) -> PathBuf {
    let (ok, out) = git_run(root, &["rev-parse", "--git-common-dir"]);
    if ok && !out.is_empty() {
        let p = PathBuf::from(&out);
        if p.is_absolute() { p } else { root.join(p) }
    } else {
        root.join(".git")
    }
}

pub fn rev_parse_full(root: &Path, r: &str) -> Option<String> {
    let (ok, out) = git_run(root, &["rev-parse", "--verify", r]);
    if ok && !out.is_empty() { Some(out) } else { None }
}

pub fn short_sha(sha: &str) -> String {
    sha.chars().take(8).collect()
}

pub fn current_branch(dir: &Path) -> String {
    let (ok, out) = git_run(dir, &["symbolic-ref", "--short", "HEAD"]);
    if ok && !out.is_empty() {
        out
    } else {
        git_run(dir, &["rev-parse", "--short", "HEAD"]).1
    }
}

pub fn dirty_lines(dir: &Path) -> Vec<String> {
    let (ok, out) = git_run(dir, &["status", "--porcelain", "--untracked-files=normal"]);
    if !ok || out.is_empty() {
        return Vec::new();
    }
    out.lines().map(|l| l.to_string()).collect()
}

pub fn tracked_dirty_count(dir: &Path) -> usize {
    let (ok, out) = git_run(dir, &["status", "--porcelain", "--untracked-files=no"]);
    if !ok || out.is_empty() { 0 } else { out.lines().count() }
}

pub fn in_progress_git_op(dir: &Path) -> bool {
    let (ok, gd) = git_run(dir, &["rev-parse", "--git-dir"]);
    if !ok || gd.is_empty() {
        return false;
    }
    let p = PathBuf::from(&gd);
    let git_dir = if p.is_absolute() { p } else { dir.join(p) };
    ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD", "rebase-merge", "rebase-apply"]
        .iter()
        .any(|m| git_dir.join(m).exists())
}

pub fn worktree_map(root: &Path) -> HashMap<String, String> {
    let (ok, out) = git_run(root, &["worktree", "list", "--porcelain"]);
    if !ok {
        return HashMap::new();
    }
    parse_worktree_porcelain(&out)
}

pub fn parse_worktree_porcelain(out: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut cur_path: Option<String> = None;
    for line in out.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            cur_path = Some(p.trim().replace('/', "\\"));
        } else if let Some(b) = line.strip_prefix("branch refs/heads/") {
            if let Some(path) = &cur_path {
                map.insert(b.trim().to_string(), path.clone());
            }
        } else if line.trim().is_empty() {
            cur_path = None;
        }
    }
    map
}

pub fn ahead_behind(root: &Path, left: &str, right: &str) -> (usize, usize) {
    let range = format!("{left}...{right}");
    let (ok, out) = git_run(root, &["rev-list", "--left-right", "--count", &range]);
    if !ok {
        return (0, 0);
    }
    parse_ahead_behind(&out)
}

pub fn parse_ahead_behind(out: &str) -> (usize, usize) {
    let mut parts = out.split_whitespace();
    let l = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let r = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    (l, r)
}

pub fn is_ancestor(root: &Path, anc: &str, desc: &str) -> bool {
    git_run(root, &["merge-base", "--is-ancestor", anc, desc]).0
}

pub fn predict_conflicts(root: &Path, target: &str, source: &str) -> Vec<String> {
    let (ok, out) = git_run(root, &["merge-tree", "--write-tree", target, source]);
    if ok {
        return Vec::new();
    }
    parse_merge_tree_conflicts(&out)
}

pub fn parse_merge_tree_conflicts(out: &str) -> Vec<String> {
    let mut files = Vec::new();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("CONFLICT ")
            && let Some(idx) = rest.rfind(" in ")
        {
            let f = rest[idx + 4..].trim().to_string();
            if !f.is_empty() && !files.contains(&f) {
                files.push(f);
            }
        }
    }
    files
}

pub fn graph_log(root: &Path, target: &str, limit: usize) -> Vec<String> {
    let lim = format!("-n{limit}");
    let (ok, out) = git_run(root, &["log", "--oneline", "--graph", "--decorate=short", &lim, target]);
    if !ok || out.is_empty() { Vec::new() } else { out.lines().map(|l| l.to_string()).collect() }
}

pub fn list_branches(root: &Path) -> Vec<BranchInfo> {
    let fmt = "%(HEAD)|%(refname:short)|%(objectname:short)|%(upstream:short)|%(subject)";
    let (ok, out) = git_run(root, &["for-each-ref", "--sort=-committerdate", &format!("--format={fmt}"), "refs/heads"]);
    if !ok {
        return Vec::new();
    }
    out.lines()
        .filter_map(|line| {
            let mut p = line.splitn(5, '|');
            let head = p.next()?;
            let name = p.next()?.to_string();
            let sha = p.next()?.to_string();
            let upstream = p.next()?.to_string();
            let subject = p.next().unwrap_or("").to_string();
            Some(BranchInfo { name, sha, subject, upstream, is_head: head.trim() == "*" })
        })
        .collect()
}

pub fn module_detail(root: &Path, base_ref: &str, name: &str, branch: &str, wt: Option<String>) -> ModuleDetail {
    let status_lines = wt.as_deref().map(|w| dirty_lines(Path::new(w))).unwrap_or_default();
    let range = format!("{base_ref}...{branch}");
    let (_, diff_stat) = git_run(root, &["diff", "--stat", &range]);
    let (_, log_out) = git_run(root, &["log", "-n12", "--format=%h|%cr|%s", branch]);
    let commits = log_out
        .lines()
        .filter_map(|l| {
            let mut p = l.splitn(3, '|');
            Some(CommitEntry {
                sha: p.next()?.to_string(),
                age: p.next()?.to_string(),
                subject: p.next()?.to_string(),
            })
        })
        .collect();
    ModuleDetail { name: name.to_string(), branch: branch.to_string(), worktree: wt, status_lines, diff_stat, commits }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_worktree_porcelain_entries() {
        let sample = "worktree C:/Users/Admin/Desktop/WinRust-BorderFx\nHEAD abc\nbranch refs/heads/synced-main\n\nworktree C:/Users/Admin/Desktop/WinRust-modules/dev-tools\nHEAD def\nbranch refs/heads/dev-tools\n";
        let map = parse_worktree_porcelain(sample);
        assert_eq!(map.get("synced-main").map(String::as_str), Some(r"C:\Users\Admin\Desktop\WinRust-BorderFx"));
        assert_eq!(map.get("dev-tools").map(String::as_str), Some(r"C:\Users\Admin\Desktop\WinRust-modules\dev-tools"));
    }

    #[test]
    fn parses_ahead_behind_and_merge_tree_conflicts() {
        assert_eq!(parse_ahead_behind("12\t3"), (12, 3));
        let mt = "deadbeef\nAuto-merging foo.rs\nCONFLICT (content): Merge conflict in plugins/topbar/src/power/paint.rs\nCONFLICT (modify/delete): Merge conflict in src/main.rs\n";
        assert_eq!(
            parse_merge_tree_conflicts(mt),
            vec!["plugins/topbar/src/power/paint.rs", "src/main.rs"]
        );
    }
}
