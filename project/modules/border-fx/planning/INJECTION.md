# BorderFX — optional per-app DLL injection for perfect resize glue (M3.8)

Written 2026-12-24. After M3.2–M3.x the DComp border is "way better but still a little laggy" on a fast drag. The
residual lag is structural: `SetWinEventHook(..., WINEVENT_OUTOFCONTEXT)` delivers the move/resize notification
asynchronously, a frame behind the window. The only way to be told *in the same frame the window moves* is to run code
inside the app's own resize loop — i.e. a DLL in the target process that subclasses its window. This is the Windhawk
model. It is powerful and it breaks WinRust's "no injection" default, so it is **strictly opt-in, off by default,
per-app, with a deny-list and a single-exe test mode**, and it is **never** injected into dwm.exe or a protected
process.

## Honest scope: how much of a rewrite?

**Not a rewrite — additive.** The M3.1 `DecorEngine` seam and the M3.2 `DCompEngine` do the rendering already; injection
only delivers the window rect *faster and synchronously*. The engine is reused unchanged. New pieces:

| Piece | New? | ~Lines | Risk |
|-------|------|--------|------|
| `border-fx-hook` — a `cdylib` DLL crate: subclass the target window, forward rect on `WM_WINDOWPOSCHANGING/CHANGED/SIZE/MOVE` | new crate | 150–250 | medium (dual-arch build) |
| `inject.rs` — OpenProcess + VirtualAllocEx + WriteProcessMemory + CreateRemoteThread(LoadLibraryW); uninject on disable/exit | new | ~150 | medium (UIPI/elevation edges) |
| IPC receiver — a registered window message / `WM_COPYDATA` into border-fx's message loop carrying (hwnd, rect) | new | ~80 | low |
| Tracker: a second geometry source (injected rect preferred, WinEvent fallback) per window | edit | ~40 | low |
| Config/settings: `inject_enabled`, `inject_allow_exe`, `inject_test_exe`, reuse `deny_exe` | edit | ~60 | low |
| Dual-arch DLL packaging (x64 + x86; cannot inject x64 DLL into a 32-bit app) | build | — | medium |

Total ≈ 500–700 new lines, almost all isolated in a new crate + two new modules. Existing border rendering is
untouched. This is why building the engine seam first (M3.1) paid off.

## Safety model (what the user asked for)

1. **Off by default.** `inject_enabled = false`. With it off, border-fx behaves exactly as now (DComp overlay).
2. **Deny-list first, always.** Anti-cheat and games never injected: reuse `Filters::deny_exe`
   (easyanticheat.exe, valorant.exe, …) plus a hard built-in list of protected/system processes. The deny-list is
   checked before any allow/test logic and cannot be overridden per-app.
3. **Per-app enable.** `inject_allow_exe`: only these lower-cased exe names are injected (empty + enabled = none, so
   the user must name apps explicitly — safer than "all").
4. **Single-exe test mode.** `inject_test_exe = "notepad.exe"`: inject ONLY this one process, ignore everything else.
   The intended first step — prove it on one safe app before widening.
5. **Never elevated/protected.** Skip any process we cannot open with the needed rights, any higher-integrity process
   (UIPI), and a hard-coded protected set (dwm.exe, csrss.exe, winlogon.exe, services.exe, lsass.exe, the shell, …).
6. **Clean uninject.** On disable, on exe exit, and on border-fx exit: unsubclass + `FreeLibrary` via a remote thread,
   so the target returns exactly to how it was. Fully reversible, like the rest of WinRust.
7. **Fallback.** If injection fails or is refused for a window, that window silently uses the existing WinEvent/DComp
   path — never worse than today.

## IPC design

Injected DLL (in the app) → main border-fx process. Each relevant window message posts the new frame to border-fx:
- `RegisterWindowMessage("WinRustBorderFXFrame")` as the channel id; `WM_COPYDATA` carries `{ hwnd, RECT }` to a
  hidden receiver window border-fx owns.
- border-fx's existing message loop handles it on the UI thread and calls the SAME `Tracker::update`/`DCompEngine`
  path, just with a rect that arrived in-frame instead of a frame late.
- The DLL does NOT draw anything or load Direct2D — it only measures and forwards. Minimal footprint in the host.

## Optional by construction (user requirement, 2026-12-24)

The whole feature must be omittable from a PR. Two layers of isolation:
- **Cargo feature `inject` on border-fx, default OFF.** Everything under `src/inject/` and `Config::inject` /
  `should_inject` is `#[cfg(feature = "inject")]`. A default `cargo build -p border-fx` compiles ZERO injection code
  (verified: 36 tests default, 42 with `--features inject`).
- **A separate crate `plugins/border-fx-hook`, EXCLUDED from the workspace.** It is the injected DLL. Excluded because
  a DLL loaded into other apps must `panic = "unwind"` so the FFI `catch_unwind` guards actually catch (the workspace
  profile is `panic = "abort"`, which would kill the host app on a panic). A PR drops the feature and the crate and
  border-fx is unchanged.

## Milestones (M3.8.x, each check.ps1 green, ADR <=300/file; all local on border-fx)

- **[x] M3.8.1** Config gates behind `feature = "inject"`: `Inject { enabled=false, allow_exe, test_exe }`,
  `Config::should_inject` (deny/protected first, then test, then allow), `inject/protected.rs` hard deny-list (dwm,
  lsass, csrss, winlogon, services, smss, svchost, explorer, taskmgr, self). Pure, 6 unit tests. **No injection yet.**
  — commit 24173c4 (then gated behind the feature).
### M3.8.3 finding (2026-12-24): switch the injection mechanism to a thread hook

The first M3.8.3 attempt used manual injection: `OpenProcess` + `VirtualAllocEx` + remote `LoadLibraryW` +
`CreateRemoteThread(BorderFxHookInstall)`. Two bugs surfaced on the live wintools test, one fixed, one fatal to this
mechanism:
- **x64 truncated base (fixed):** a `CreateRemoteThread` exit code is 32-bit, so the remote `LoadLibraryW` HMODULE was
  truncated on x64 and the install thread ran at a garbage address. Fixed by resolving the DLL's real 64-bit base with
  a toolhelp module snapshot (`remote_module_base`). After this, the DLL verifiably loads in the target (confirmed with
  `tasklist /m`).
- **`SetWindowSubclass` returns false (fatal to this mechanism):** `SetWindowSubclass` must run ON THE WINDOW'S OWNING
  (UI) THREAD. The `CreateRemoteThread` worker is a *new* thread in the target, not its UI thread, so the subclass call
  fails and no frames are ever forwarded. Confirmed via DLL-side logging: `install hwnd=... -> false` every time.

**The correct mechanism: `SetWindowsHookExW(WH_CALLWNDPROC, hookproc, hook_dll, target_thread_id)`.** Windows then:
(1) auto-injects the DLL into the target (no manual VirtualAllocEx/LoadLibrary/CreateRemoteThread), and (2) calls
`hookproc` ON THE WINDOW'S THREAD for every message it processes -- which is exactly where `SetWindowSubclass` (or just
reading the frame on `WM_WINDOWPOSCHANGED`) is valid. This is how most border/decoration mods actually inject. It also
makes the injector much smaller: border-fx calls `SetWindowsHookExW` with the thread id from
`GetWindowThreadProcessId`, and unhooks with `UnhookWindowsHookEx`. The deny-list/test/allow gates (M3.8.1) and the
`WM_COPYDATA` receiver (works) are unchanged; only `injector.rs` is rewritten and `border-fx-hook` gains a
`CallWndProc` export instead of the CreateRemoteThread entry points.

- **[x] M3.8.2** `border-fx-hook` cdylib (excluded crate, `panic=unwind`): `DllMain` (DisableThreadLibraryCalls),
  exports `BorderFxHookInstall`/`BorderFxHookUninstall` (LPTHREAD_START_ROUTINE shape, for CreateRemoteThread), a
  window subclass (`SetWindowSubclass`) that on `WM_WINDOWPOSCHANGED`/`WM_SIZE`/`WM_EXITSIZEMOVE` reads the DWM frame
  and `WM_COPYDATA`s a `FramePacket{hwnd,ltrb}` to border-fx's receiver (found by class `WinRustBorderFXRecv`); removes
  itself on `WM_DESTROY`/uninstall. Every FFI boundary is `catch_unwind`-guarded. Builds x64; exports verified. The IPC
  contract lives in `ipc.rs` (border-fx mirrors it in M3.8.3). x86 build + injector come next.
- **M3.8.3** `inject.rs`: inject into one `inject_test_exe` process, receiver window in border-fx consumes the frames,
  the DComp border follows them. Prove perfect glue on that one app. Uninject on exit.
### M3.8.3 live findings round 2 (2026-12-24)

Tested injected (wintools notepad) vs non-injected (Notepad++, Firefox): injection is clearly faster. Notepad++ (async
WinEvent path) lags most; Firefox (GPU, fast repaint) is close but still slightly behind; injected wintools is tight.
Two issues then surfaced, both fixed in the DLL hook:
- **Stray borders around child controls (fixed):** the `WH_CALLWNDPROCRET` hook forwarded a frame for EVERY window on
  the thread that got `WM_SIZE`/`WM_WINDOWPOSCHANGED`, including the toolbar/status/editor child controls -> border-fx
  drew orphaned boxes around them that did not follow the window. Fixed with an `is_top_level` guard in the DLL
  (`GetAncestor(GA_ROOT) == hwnd && !WS_CHILD`): only the app's real frame is forwarded.
- **Border "leads" the window on a custom-painted app (inherent limit):** we read the frame right after the window
  proc applies the move, but a heavily custom-painted app (wintools paints its own titlebar + client) repaints its
  CONTENT on a later `WM_PAINT`, a frame after the move. Our GPU border tracks the geometry; the app's content tracks
  its paint. So the border can look a frame ahead of slow custom content. There is no external fix -- we cannot observe
  another process's paint completion from outside without injecting into its render path (far beyond a border). On
  normal/fast-repaint apps (Firefox-class) the sync is tight; the lead is only visible on slow-custom-paint chrome.

- **M3.8.4** Widen to `inject_allow_exe`; enumerate + inject matching live windows + newly-created ones; per-window
  fallback to WinEvent when injection is refused; clean uninject on disable.
- **M3.8.5** Dual-arch (x86 DLL for 32-bit apps), packaging in payload, tray/settings toggles, README note. Safety
  audit: deny-list precedence, elevation skip, reversibility.

## Decision taken with the user (2026-12-24)

Resize is "still a little laggy but way better" on the overlay path. User wants injection as an **optional feature**:
blacklist anti-cheat/games, enable/disable per app, test on one app first. Proceeding with the gated, off-by-default
design above; first concrete code is M3.8.1 (the gates) so nothing can inject until explicitly turned on for a named
exe.

## True see-through / glass title bars (implemented 2026-12-25 — commit daeef29)

- **Non-injected path:** live/static wallpaper-sampled Mica (`mica/`, `TitleVisual` world-locked GPU transform) +
  modern Liquid Glass frost & directional 1 px specular rim (`bar_paint.rs`, `ring_paint.rs`).
- **Injected path (`border-fx-hook/src/glass.rs` + `engine/dcomp/glass_strip.rs`):** when `inject_enabled` and
  `inject_true_glass` are ON, `border-fx-hook` clips ONLY the native Win32 caption strip (`0..cut_y`) via
  `SetWindowRgn` on the app's own UI thread (keeping client area/menu bar 100% intact & opaque, 100% restored on
  disable/uninject/exit) while `GlassStrip` runs real-time DWM `ACCENT_ENABLE_BLURBEHIND` behind `Host` and forwards
  drag/double-click/top-resize/system-menu back to the owner window.

### Background analysis (2026-12-25)

### Why semi-transparent title bars bleed through on overlay-only
Standard Win32 apps (`WS_CAPTION`) let DWM paint an **opaque** native title bar (background, icon, title, min/max/close)
inside the non-client strip (`frame.top .. client_top`). Any semi-transparent overlay sitting above it blends over that
opaque native bar rather than over what is behind the window.

### Without DLL injection
- **`SetWindowRgn` cross-process:** breaks `WM_NCHITTEST` (`HTCAPTION` drag, double-click, Aero Snap), forces non-DWM
  frame fallbacks, and gets reset on resize — not viable.
- **`SetWindowCompositionAttribute` (Acrylic) cross-process:** makes opaque GDI client areas glitch transparent (alpha=0)
  and triggers Win10's SWCA resize stall — not viable.
- **Viable non-injected path — Mica / Wallpaper-sampled glass (like Win11 Mica & `plugins/topbar`):**
  Keep the title-bar overlay **100% opaque** (`alpha = 1.0`, completely hiding the native title bar underneath), but
  sample a **pre-blurred cached copy of the desktop wallpaper** (one GPU texture in `Devices`, rebuilt only on wallpaper
  change) shifted by `(-bar.left, -bar.top)` on the GPU, then composite tint + specular glass sheen on top.
  - Pros: 0% idle CPU, zero `BeginDraw` on resize (pure GPU UV/offset shift), works on every standard Win32 app without
    injection, completely hides native buttons/text.
  - Limit: shows blurred wallpaper (Mica), not live moving windows behind the app (Acrylic), unless combined with
    periodic desktop capture.

### With DLL injection (`border-fx-hook`) — native transparent top frame
Because the injected hook already runs inside the target process's WndProc (for standard `want_caption` windows only):
1. **Subclass `WM_NCCALCSIZE` (`wParam == TRUE`):** keep `rgrc[0].top` offset by the original `titlebar_h` so the app's
   menu bar and client area do **not** shift up (zero layout breakage), while taking over NC painting of that top band.
2. **Suppress native caption paint:** intercept `WM_NCPAINT` / `WM_NCACTIVATE` for the top strip (skip `DefWindowProc`
   caption draw) and call `DwmExtendFrameIntoClientArea(hwnd, MARGINS { cyTopHeight: titlebar_h, .. })` so DWM leaves
   the top strip as **true transparent glass** (`alpha = 0` sheet-of-glass) showing the real desktop & windows behind it.
3. **Preserve native drag/snap:** keep `WM_NCHITTEST` returning `HTCAPTION` across the top strip (except over buttons).
4. BorderFX's DComp overlay then renders true translucent glass, icon, title, and buttons cleanly over that empty glass
   band with zero native title bar bleeding through.
- Caveats: opt-in only (still skips protected/anti-cheat/mismatched-elevation apps); only apply to standard `WS_CAPTION`
  windows, never custom-chrome apps that already handle `WM_NCCALCSIZE` themselves.
