# `project/` — WinRust Fork Workspace, Tooling & Scratch

Tracked exclusively on the **`project`** branch (and auto-synced into `synced-main`), keeping all fork-specific workflows, per-module notes, helper scripts, and scratch spaces organized in one place without ever leaking into upstream PR branches (`HuhDept/WinRust`).

## Directory Structure

| Path | Purpose | Tracked in Git? |
|---|---|---|
| [`sync/`](./sync/README.md) | Multi-module sync orchestrator (`sync.ps1`), defaults (`modules.default.json`), and workflow docs | Yes (`modules.json` is local/gitignored) |
| [`modules/`](./modules/README.md) | Per-module working directories (`modules/<module>/` for planning, scripts, memory, and local tools) | Yes |
| [`tools/`](./tools/README.md) | Shared cross-module developer tools, configs, and test harnesses | Yes |
| [`scripts/`](./scripts/README.md) | Shared cross-module utility scripts | Yes |
| [`memory/`](./memory/README.md) | Shared workspace notes, environment facts, and architectural decisions | Yes |
| [`scratch/`](./scratch/README.md) | Throwaway screenshots, probes, and quick experiments | Only `README.md` (files gitignored) |

## Rules & Conventions

1. **Edit `project/` inside its worktree (`C:\Users\Admin\Desktop\WinRust-modules\project`)** on branch `project`. Committing there automatically syncs changes into `synced-main` via `.git/hooks/post-commit`.
2. **Never commit `project/` files into feature PR branches** (`icon-scroll-fix`, `volume-control-fix`, `taskbar-search-taskview-icons`, `border-fx`, etc.) so upstream PRs stay clean.
3. **Keep module-specific working files scoped** under `project/modules/<module>/` rather than putting them in `project/` root.
4. **Keep local machine state untracked:** `project/sync/modules.json` is gitignored (seeded from `modules.default.json`) so toggling modules in **WinRust Dev Tools** never dirties `synced-main`. Update `sync/modules.default.json` whenever you want to snapshot new default modules for future clones.
5. **Throwaway captures belong in `project/scratch/`**, which is ignored by `project/.gitignore`.
