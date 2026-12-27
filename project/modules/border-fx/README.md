# `project/modules/border-fx/` — BorderFX Working Files

Private working files for the `border-fx` plugin (the Rust crates themselves live on branch `border-fx` at `plugins/border-fx` and `plugins/border-fx-hook`).

## Contents

- `planning/` — Living architecture & milestone docs (`IMPLEMENTATION.md`, `DCOMP-REWRITE.md`, `INJECTION.md`, `RESIZE-ARCHITECTURE.md`, `M3.3-HANDOFF.md`).
- `scripts/` — Local build/run/test scripts:
  - `project\modules\border-fx\scripts\run.ps1` — Build and launch `border-fx` (`-Dbg`, `-NoRun`, `-Check`).
  - `project\modules\border-fx\scripts\run-inject.ps1` — Build and launch `border-fx --features inject` + `border_fx_hook.dll`.
  - `project\modules\border-fx\scripts\stop.ps1` — Stop running `border-fx`.
  - `project\modules\border-fx\scripts\sandbox.ps1` — Run automated visual/z-order tests inside Windows Sandbox (results land in `project\sandbox\out`).
  - `project\modules\border-fx\scripts\shot-top.ps1` — Capture titlebar strips into `project\scratch\border-fx\`.
  - `project\modules\border-fx\scripts\probe-caption.ps1`, `testwin.ps1`, `zorder.ps1` — Diagnostic & probe helpers.
- `tools/sandbox/` — Guest scripts (`inside.ps1`, `shoot.ps1`) copied into Windows Sandbox by `sandbox.ps1`.
- `memory/` — Environment notes and decisions (`ENV.md`).
- `sandbox-enable.txt` — Quick note on enabling Windows Sandbox.
