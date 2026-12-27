# BorderFX — environment & build facts (for future sessions)

Repo clone: `C:\Users\Admin\Desktop\WinRust-BorderFx` (fork base: `HuhDept/WinRust`, branch `main`
@ 7de7bc7). Code lives on branch `border-fx`; private working files live in `project/modules/border-fx/` (tracked on branch `project`, never in PR branches).

## Toolchain
- Rust installed via winget `Rustlang.Rustup`. Stable **1.100.1**, host `x86_64-pc-windows-msvc`.
- cargo/rustc/rustup live in `C:\Users\Admin\.cargo\bin` — **not on the global PATH**. Every shell:
  `$env:Path = "$env:USERPROFILE\.cargo\bin;$env:Path"` before cargo.
- MSVC linker + Windows SDK come from **Visual Studio Community 2026** (already installed).
- Python 3.12 is on PATH (used by `scripts/check-adr-lines.py`).

## Build quirks
- Build/test **our crate alone**: `cargo build -p border-fx` / `cargo test -p border-fx`. Clean.
- `cargo build --workspace` FAILS in `plugin-launcher`'s `build.rs`:
  "payload\rs.exe is missing: run scripts\build-all.ps1". That is the installer bundling step,
  unrelated to border-fx. Run `scripts\build-all.ps1` (or `build-plugins.ps1`) first for a full build.

## Repo conventions (enforced)
- Commit style: Conventional Commits, `type(scope): imperative`, e.g. `feat(border-fx): ...`.
- **ADR-0001**: every `.rs` file <= 300 lines (inline `#[cfg(test)]` blocks excluded). CI runs
  `python -X utf8 scripts/check-adr-lines.py`. Keep modules small.
- One feature/fix per PR; `cargo test --workspace` must be green.

## Status
- M0 (scaffold) + M1 (hook/overlay/tracker) committed, built, tested green (10 tests).
- Next: M2 Direct2D themed paint (re-add the `windows` crate then).

## Dev scripts (project/modules/border-fx/scripts/)
- `_env.ps1` — resolves cargo from `%USERPROFILE%\.cargo\bin` directly (this agent session's shells
  have a STALE in-memory PATH from before the install; the persistent User PATH is already correct,
  so any terminal opened AFTER the install sees cargo fine). Scripts never rely on PATH.
- `run.ps1 [-Dbg] [-NoRun] [-Check]` — stop running copy, build (`-p border-fx`), launch the exe.
  `-Dbg` debug build, `-NoRun` build only, `-Check` runs scripts\check.ps1 first.
- `stop.ps1 [-Quiet]` — kill all border-fx; overlays vanish, nothing left behind.
- PowerShell 5.1 gotcha: with `$ErrorActionPreference='Stop'`, piping a native tool's merged stderr
  (`2>&1 | ...`) THROWS on cargo's normal progress even on success. Fix: no redirect/pipe on the
  native call; set EAP=Continue around it and judge by `$LASTEXITCODE`. Also `-Debug` is reserved
  under `[CmdletBinding()]` — the switch is `-Dbg`.
- Verified: build-only, full run (PID shown), single-instance (2nd launch exits), stop, and -Check
  gate all green. Exe idles ~6.6 MB.

## Win32 lessons from M2 (keep)
- `ShowWindow(SW_SHOWNA)` on a hidden window lifts it to the top of its z band. Show + stack in one
  `SetWindowPos(after, ..., SWP_SHOWWINDOW)`.
- EVENT range must start at EVENT_OBJECT_DESTROY (0x8001); SHOW is 0x8002.
- Each `execute_pwsh` call is a fresh process: Add-Type types do not survive between calls. Use
  `project/modules/border-fx/scripts/zorder.ps1` for z-order checks.
- For pixel checks, screenshot from a DPI-aware process (`SetProcessDPIAware`), else 1536x960 scaled.
- Status M2 done (commit fed35f5). Next M3 effects.

## Testing without disturbing the user (2026-12-24)
- User asked for tests on a separate desktop. Windows Sandbox enabled (UAC) but needs a RESTART. Then run
  `project\modules\border-fx\scripts\sandbox.ps1` (results in project\sandbox\out). Only one Sandbox can run at a time.
- Do not put topmost test windows on the user's desktop. testwin.ps1 has -Top for Sandbox use.
- Never filter processes by CommandLine -like '*testwin.ps1*' to kill them: it matches the killing shell itself.
- Cross-process DWM: dark mode attr 20 works but needs WM_NCACTIVATE to repaint; caption colour attr 35 is Win11 only.
- WM_GETTITLEBARINFOEX cbSize = 140, TITLEBARINFO cbSize = 44 (wrong sizes fail silently).
## 2026-12-24 05:25 - admin + D2D nesting
- Elevated windows (admin Task Manager, topbar) can't be decorated by a NORMAL border-fx: Windows UIPI blocks a normal process from a higher-IL window. Run border-fx elevated (RunAs) to decorate them. drivable() already skips them when we can't. Check elevation: OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION) then GetTokenInformation(TokenElevation).
- D2D DC render target nesting bug: never call common::dwrite::draw_text (which does its OWN BindDC/BeginDraw/EndDraw) INSIDE a paint::draw closure (between our BeginDraw/EndDraw on the same DC). The nested text pass is lost. Draw shapes in the closure, text AFTER paint::draw returns. This was why settings labels were invisible.

## 2026-12-24 05:55 - elevated dev loop
- Once border-fx runs ELEVATED, a normal shell can't Stop-Process it and cargo can't overwrite the locked exe (os error 5). stop.ps1 now falls back to an elevated taskkill (UAC). Rebuild loop while testing admin windows: stop.ps1 (approve UAC) -> cargo build -p border-fx --release -> Start-Process ... -Verb RunAs (approve UAC).
- Settings file keys now: enabled, follow_style, replace_titlebars, dark_native, skip_fullscreen, mac_colored_buttons, mac_always_colored, width, radius. Unknown keys ignored. Live-reload via WinRustStyleChanged broadcast -> tray -> Tracker::reload().

## 2026-12-24 - NEXT SESSION: DirectComposition rewrite (M7)
- Plan: project/modules/border-fx/planning/DCOMP-REWRITE.md. Goal: smooth resize (GPU-composited, no per-event CPU paint)
  + liquid-glass look. Tiered DecorEngine: NativeEngine (Win11 DWMWA_BORDER_COLOR), DCompEngine (Win10
  D3D11+DirectComposition), LayeredEngine (fallback = today's code).
- Keep config/settings/rule/look/capgeo/theme/winfacts/chrome as-is; rewrite only layer.rs + overlay.rs
  + the layered paths in caption.rs/buttons.rs. paint.rs (Direct2D) renders INTO DComp surfaces.
- Spike first: D2D-onto-DComp-surface interop with `windows` crate 0.62. Start border-only (M7.2).
- Current HEAD: 10313ac on branch border-fx. Running elevated. All work local; fork origin=adamkk03/WinRust,
  do not push until user says.