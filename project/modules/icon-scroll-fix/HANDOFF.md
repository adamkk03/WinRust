# Handoff: `topbar` Freeze on App-Icon Clicks (`icon-scroll-fix`)

Date: 2026-12-27  
Target branch / worktree: `icon-scroll-fix` -> `C:\Users\Admin\Desktop\WinRust-modules\icon-scroll-fix` (PR #3480)

## Symptom & Reproduction
- **Condition:** Clicking taskbar **app icons** a few times (any app icon triggers it). Clicking system icons (Calendar, etc.) does **not** freeze `topbar`.
- **Observed failure state (when reproduced on PID `28148`):**
  - `topbar.exe` becomes `Responding: False`.
  - Main UI thread (`5572`) is stuck in kernel `Wait / Unknown` while background threads keep ticking slowly (`CPU` ticks ~0.03s / 30s).
  - No crash / panic log (it is a live hang/deadlock, not an abort).
  - Note: WinRust's `rtaskmgr-win32` does not have "Create memory dump file" and classic Task Manager is disabled.

## Clean Bisect Result (100% Isolated to `icon-scroll-fix`)
- **Reproduced freeze:** `synced-main @ f0af097f` (`upstream/main @ beaaad32` + `project` + `icon-scroll-fix @ 4d96eda9` + `taskbar-search-taskview-icons @ c7ad094a` + `dev-tools @ 7801d05a`).
- **Freeze completely gone:** `synced-main @ 015c4d94` (same stack with **`icon-scroll-fix` disabled**; `upstream/main` moved only by `9aada6c2` CI + `98a6334c` `rust-explorer`—neither touched `topbar`).
- **Currently installed & running:** `topbar` without `icon-scroll-fix` (`icon-scroll-fix` is currently `enabled: false` in `project/sync/modules.json` so the user's desktop stays usable).

## Narrowed Commit Scope on `icon-scroll-fix`
Only 3 non-merge commits exist on `icon-scroll-fix` (`upstream/main..icon-scroll-fix`):
1. `f9c4171b` — `topbar, rust-settings: add Minimize / Original mode to wheel-over-button option` (worked on 2026-12-26)
2. `ba756e14` — `topbar, rust-settings: handle wheel cancel race, owned dialogs, secondary previews, and choice round-trip tests` (worked on 2026-12-26)
3. **`2cbe80e0` (PRIME SUSPECT)** — `topbar: scope wheel-down restore cancel per window and handle in-flight restores` (added 2026-12-27 16:59)

Files touched by `2cbe80e0`:
- `plugins/topbar/src/activate/switch.rs` (new, 270 lines — `Mutex<SwitchState>`, `SwitchGuard`, `run_restore_on`)
- `plugins/topbar/src/activate/focus.rs` (replaces `SWITCH_GEN: AtomicU64` with `switch::begin/on_minimize/is_active/run_restore`, `set_maximized`, `undo_cancelled_restore`)
- `plugins/topbar/src/activate/here.rs` (`carry()` holds `Option<SwitchGuard>` and calls `bring(w)` before `drop(guard)`)
- `plugins/topbar/src/activate/mod.rs`
- `plugins/topbar/src/activate/wheel.rs`

## What to Check First in the Next Session
1. **Confirm `2cbe80e0` vs `ba756e14`:**
   - First inspect every interaction between `switch::STATE` (`Mutex<SwitchState>`), `WAS_MAX`, `here::BUSY`, and Win32 thread/window message flow in `2cbe80e0` (`git show 2cbe80e0`).
   - Note what `2cbe80e0` changed on the **click path** (not just wheel!):
     - `toggle_window` -> `minimize` now calls `switch::on_minimize()` (locks `switch::STATE`) and `note_minimize` -> `set_maximized` (locks `WAS_MAX`).
     - `toggle_window` -> `here::bring_here` -> `bring` -> `switch_to` calls `switch::begin(w as usize)` (locks `switch::STATE`, pushes to `in_flight`, moves `SwitchGuard` into the `"switch"` thread).
     - `switch_to` when `pid == GetCurrentProcessId()` runs `bring_ex(w, fast, 0)` on the UI thread; `bring_ex` calls `switch::run_restore(0, ...)` (locks `switch::STATE` before/after restore).
     - `here::carry` holds `guard` while calling `bring(w)` (which spawns a `"switch"` thread and calls `switch::begin(w)` again) and drops `guard` after.
     - Check whether a **re-entrant or poisoned lock**, **hung `"switch"` thread holding/not dropping something**, **unbounded `in_flight` growth**, **window-handle / `SetWindowPlacement` / `ShowWindow` / `AttachThreadInput` ordering difference** (e.g. `take_maximized(w)` moved after `is_active(epoch)` + `set_maximized` restore-on-cancel + `undo_cancelled_restore`), or **`WM_LBUTTONDOWN` / `WM_LBUTTONUP` + `bar_input.rs` / `bar_click.rs` interaction** with `icon-scroll-fix` is what stalls the UI thread.
2. **Fastest way to capture the EXACT frozen stack trace without classic Task Manager:**
   - Add a temporary lightweight breadcrumb logger (writing step names + thread IDs to `%TEMP%\topbar-click-trace.log` flushed on every `bar_click` / `toggle_window` / `switch::*` / `focus::*` entry & exit) OR capture a minidump via a tiny elevated PowerShell one-liner calling `DbgHelp!MiniDumpWriteDump` (or `procdump` / `cdb` / `createdump`) when `topbar` hangs—this immediately shows the exact blocked call on the UI thread.
   - Alternatively, test `ba756e14` (reverting `2cbe80e0` locally) to confirm 100% whether `2cbe80e0` alone introduced the freeze.

## Multi-Module Workflow Reminders
- Edit `icon-scroll-fix` strictly in `C:\Users\Admin\Desktop\WinRust-modules\icon-scroll-fix` (never directly on `synced-main`).
- Re-enable for testing: `project\sync\sync.ps1 enable icon-scroll-fix` -> `project\sync\sync.ps1 sync` -> `scripts\update-plugin.ps1 topbar` (only when the user asks to install / test live).
- Check `project\sync\sync.ps1 status -Json` at the start of the session.
