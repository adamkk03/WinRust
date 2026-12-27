# Multi-Module Sync Workflow (`project/sync/`)

This local workflow keeps every feature/PR branch **completely separate** for clean upstream PRs to `HuhDept/WinRust`, while maintaining one **synced integration branch (`synced-main`)** in `C:\Users\Admin\Desktop\WinRust-BorderFx` that combines `upstream/main` + all enabled modules.

`synced-main` is rebuilt **in memory** using `git merge-tree --write-tree` + `git commit-tree` and applied atomically, so unchanged files never get rewritten on disk and Cargo incremental builds stay warm.

`project/` itself is tracked exclusively on the **`project`** branch (auto-synced into `synced-main`), so upstream PR branches stay 100% clean. `project/sync/modules.json` is gitignored (seeded automatically from `modules.default.json`) so toggling modules in **WinRust Dev Tools** never dirties `synced-main`.

## Layout

- **`C:\Users\Admin\Desktop\WinRust-BorderFx`** -> stays on **`synced-main`** (`pushRemote = no-push`, protected by `pre-commit` hook against accidental direct commits).
- **`main`** -> clean mirror of `upstream/main`.
- **`C:\Users\Admin\Desktop\WinRust-modules\<module>`** -> separate git worktree per module branch.
- **`project/sync/modules.json`** -> manifest of modules, enabled flags, and affected plugins.
- **`.git/hooks/{pre-commit,post-commit,post-merge,post-rewrite}`** -> guards `synced-main` and auto-syncs on module commits.
- **WinRust Dev Tools** -> standalone native Rust (`egui`) GUI on the Desktop (`WinRust Dev Tools.lnk`).

## Common Commands

```powershell
# Human-readable or machine-readable (-Json) status & diagnostics
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 status [-Json]
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 doctor [-Json]

# Rebuild synced-main in memory from upstream/main + enabled modules
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 sync [-Fetch] [-Check] [-Build] [-Fast] [-Json]

# Fast targeted build (only enabled modules' plugins -> payload\) or full build
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 build -Fast
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 build
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 build-devtools

# Install updated plugins for enabled modules (prompts UAC)
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 install

# Update one or all enabled modules against upstream/main (auto fast-forwards origin first)
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 update-module <name> -Fetch
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 update-all -Fetch

# Add / toggle / manage worktrees & hooks
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 add-module <name> -Plugins topbar -CreateBranch
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 worktrees
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 enable <name>
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 disable <name>
powershell -ExecutionPolicy Bypass -File project\sync\sync.ps1 install-hooks
```
