# `project/modules/` — Per-Module Working Files

Each feature branch that needs private planning docs, prototype notes, local test scripts, or sandbox harnesses gets its own subdirectory here (`project/modules/<module-name>/`).

## Current Modules

- [`border-fx/`](./border-fx/README.md) — BorderFX DComp/glass overlay planning docs, dev/injection scripts, Windows Sandbox harness, and environment notes.
- [`icon-scroll-fix/`](./icon-scroll-fix/HANDOFF.md) — Handoff & investigation notes for the `topbar` app-icon click freeze bisect.

## Adding a New Module Workspace

Create `project/modules/<name>/` with whichever subfolders you need:

```text
project/modules/<name>/
├── README.md     # Short overview + entry points
├── planning/     # Design docs, handoffs, architecture notes
├── scripts/      # Local build/run/probe helper scripts
├── tools/        # Module-specific test harnesses or configs
└── memory/       # Persistent session notes & quirks
```
