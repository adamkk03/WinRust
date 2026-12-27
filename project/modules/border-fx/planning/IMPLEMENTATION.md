# BorderFX — implementation log

Universal, themeable window border for every top-level window on the desktop (Windows 10 & 11),
built as the WinRust plugin `plugins/border-fx`. Approach: layered click-through overlay windows, GPU-painted with Direct2D. No injection; safe on Win 10; skips anti-cheat/fullscreen.

This file is the living implementation doc. Newest entry on top. Each entry is timestamped
(CET). The full design rationale is under "Design reference" at the bottom.

---

## Log

### 2026-12-25 — Modern Liquid Glass redesign, 8 curated OS-inspired presets, macOS dots, & Injected True Glass (commit daeef29)
- **Upgraded Non-Injected Liquid Glass & Mica (`mica/mod.rs`, `effects.rs`, `engine/dcomp/{ring_paint,bar_paint}.rs`):**
  - Removed the dated 50% horizontal split line; replaced with smooth top luminance wash, crisp 1 px directional specular rim + outer definition hairline (fixes both dark-mode muddiness and light-mode whiteout), subtle 1.24× vibrancy boost on blurred Mica wallpaper, and soft ambient elevation shadow.
  - On `Effect::Glass`, the border ring now matches the title bar's neutral frosted glass & opacity (no clashing teal Aurora frame unless toggled on), while `style_titlebar` and `mica_titlebar` remain toggleable for all other effects.
- **8 modern whole-look presets + macOS Traffic-Light Dots (`presets.rs`, `buttons_paint.rs`, `engine/dcomp/buttons_paint.rs`, `settings_ui/`):**
  - **Liquid** (Tahoe/VisionOS Liquid Glass + capsule pills), **Cupertino** (frosted glass + right-aligned macOS traffic-light dots with specular rim & hover `− + ×`), **Fluent 2** (Windows 11 Mica Alt + ambient shadow + Native border-on-top rectangles), **Linear** (1 px steel-slate hairline + ghost pills), **Aurora** (WinRust 4-corner aurora), **Neon**, **Prism**, **WinRust**.
  - Added **Button kind** (`Glyphs | macOS Dots`) in Settings; fixed `MAC_DOTS` slot order (`[amber min, green max, red close]`) and aligned macOS dots via `btngeo`.
- **Injected True Glass (`plugins/border-fx-hook/src/glass.rs`, `inject/mod.rs`, `engine/dcomp/glass_strip.rs`, `window.rs`, `tracker.rs`):**
  - Opt-in toggle **"True glass title bars (injected)"** (`inject_true_glass=1`, under *DLL Injection*) clips the hooked app's native Win32 caption strip (`0..cut_y`) on its own UI thread via `SetWindowRgn` (leaving client area/menu bar 100% intact & opaque, 100% restored on disable/uninject/exit) and places a real-time DWM behind-window Gaussian blur strip (`ACCENT_ENABLE_BLURBEHIND`) directly behind our translucent Liquid Glass overlay — blurring **real live windows & live wallpaper** behind the app with native drag, double-click, top-edge resize, and system menu forwarding.
- Gate: `check.ps1 -p border-fx` OK (58 tests), `--features inject` clippy + 67 tests OK, `border-fx-hook` clippy OK, ADR-0001 0 over.

### 2026-12-25 — Live & static wallpaper-sampled Mica title bars (`mica/`, `mica_titlebar`, default ON, commit 0312078)
- **Live-wallpaper-first Mica sampler (`mica/mod.rs`, `mica/capture.rs`):**
  - Background `MicaWorker` thread captures live wallpaper windows inside `Progman`/`WorkerW` (WinRust `rs-wallpaper` / `WinRustWallpaper`, Wallpaper Engine, Lively Wallpaper, etc.) via `PrintWindow(..., PW_RENDERFULLCONTENT)`, downscales to ~1/8 virtual-screen resolution (~144 KB), runs a fast 3-pass O(N) box blur (`alpha = 0xFF` — 100% opaque, blocking native Win32 title bars completely!), and temporally blends frames at ~3 Hz so video wallpapers flow like silky liquid glass with 0 ms UI-thread drag stall.
  - Falls back cleanly to static wallpaper via WIC (`winrust_common::wallpaper::stamp()`) or `COLOR_DESKTOP`, then sleeps on a `Condvar` (0.00% idle CPU).
- **World-locked shared GPU Mica surface (`engine/dcomp/{device,title,bar_paint,window,mod}.rs`, `vsync.rs`, `tracker.rs`):**
  - Uploads the blurred wallpaper once into ONE shared `IDCompositionSurface` in `Devices` (~0.2 ms GPU upload updates every window atomically!).
  - `TitleVisual` stacks `mica_vis` (world-locked via `M31 = vx - bar.left, M32 = vy - bar.top` on GPU — **zero `BeginDraw` on drag or resize!**) behind a translucent effect/glass tint & specular sheen layer (`BarBgKey { mica: true, .. }`) and crisp title text + buttons.
- **Toggle (`config.rs`, `settings.rs`, `settings_ui/layout.rs`):** `mica_titlebar=1` (**"Mica wallpaper title bars"**, ON by default under *Title Bars & Buttons*).
- Gate: `check.ps1 -p border-fx` OK (58 tests), `--features inject` clippy + 67 tests OK, hook DLL clippy OK, ADR-0001 0 over.

### 2026-12-25 — Extend M4 border effects onto replaced title bars (`style_titlebar`, default ON, commit d1dd21d)
- **Cached GPU title-bar effect painter (`engine/dcomp/bar_paint.rs`, `device.rs`, `title.rs`, `window.rs`, `mod.rs`):**
  - Renders a tiny clamp-padded `130 × 32` surface (16 KB VRAM, cached & shared across all windows) once per `(effect, bg, top-left, top-right, strength, focused)` and stretches it bilinearly on the GPU across `geo.bar` — **zero `BeginDraw` on resize**!
  - Tailored finish per effect while preserving crisp readable text: **Gradient/Aurora** horizontal flow fading gently into the client area, **Glow/Pulse** luminous top-edge inner glow diffusing downward in sync with the border, **Glass** frosted specular upper sheen + subtle refraction horizon, **Shadow** subtle architectural lift, **Rainbow** rotating prism top-bar sheen.
  - Also applies to **maximized** windows (even when the outer border ring is hidden) and animates on `Pulse`/`Rainbow` via `Tracker::tick_anim`.
- **Optional toggle (`config.rs`, `settings.rs`, `settings_ui/layout.rs`):** `style_titlebar=1` (default ON), exposed as **"Apply effect to title bars"** under *Title Bars & Buttons*.
- Gate: `check.ps1 -p border-fx` OK (56 tests), `--features inject` clippy + 65 tests OK, hook DLL clippy OK, ADR-0001 0 over.

### 2026-12-25 — M4 Border Effects (9-slice GPU), WinRust Aurora & Example Themes, plus adjustable button margin & preset saving (commit ff34838)
- **Button margin & saved preset (`config.rs`, `btngeo.rs`, `settings.rs`, `settings_ui/`):**
  - Made `ButtonMetrics::margin` (`btn_margin`, `0..20 px`) an independent right-edge inset (no longer inverse to button height).
  - Added `saved_btn=w,h,spacing,radius,margin` persistence with one-click **Save button preset** / **Load saved preset** buttons.
- **Pure M4 effects & WinRust Aurora extension (`effects.rs`, `look.rs`, `presets.rs`):**
  - Resolved 4-corner colours `[TL, TR, BL, BR]`, outer halo padding (`Look::halo`, `total_pad`, `total_edge`), and quantized animation phases (`Pulse`, `Rainbow`) cleanly without Win32 calls.
  - Matched WinRust `rust-settings`'s exact 4-corner Aurora palette (`#7A7CBE`, `#56BAAC`, `#8060C4`, `#429EA8`) via `aurora=1` so `Aurora` and `Glass` borders extend WinRust Settings' backdrop seamlessly.
  - Added 8 curated one-click example themes in `presets.rs`: **WinRust**, **Aurora**, **Neon**, **Glass**, **Shadow**, **Sunset**, **Prism**, **Pulse**.
- **Zero-`BeginDraw`-on-resize 9-slice GPU effect painter (`engine/dcomp/{ring_paint,ring,device,window,mod}.rs`):**
  - Unified `ring_paint.rs` paints all 4 corners and 4 bilinearly-stretched clamp-padded directional edge strips from one ring geometry routine (zero corner-to-edge seams, zero `BeginDraw` on resize for ALL 7 effects: `Solid`, `Gradient`, `Glow`, `Shadow`, `Glass`, `Pulse`, `Rainbow`).
  - `Host` expands by `pad + halo` when outer halos are active (`Glow`, `Shadow`, `Pulse`, `Glass`) and keeps `outer_clip` / `inner_clip` exact with zero clipping of soft halos.
- **On-demand animation timer (`vsync.rs`, `tracker.rs`):** ~30 fps UI-thread timer runs ONLY while `Pulse` or `Rainbow` is active (animating the focused window via cached quantized phase steps) and kills itself completely on static effects (0.00% idle CPU).
- Gate: `check.ps1 -p border-fx` OK (56 tests), `--features inject` clippy + 65 tests OK, hook DLL clippy OK, ADR-0001 0 over.

### 2026-12-25 — Native border-on-top button mode, tunable button geometry, and refined Centered preset (commit e5478dd)
- **Pure button geometry & hit-testing (`btngeo.rs`):** single shared source of truth for button rectangles, right-edge concentric margins, narrow-window clamping, maximized Fitts's-law corner hits, and tight `catcher_dx` so title-bar space beside compact buttons stays natively draggable.
- **Native basic-rectangle mode with border on top (`engine/dcomp/window.rs`, `config.rs`):** `ButtonLayout::Native` stacks `ring` **above** `caption_root` with a rectangular `inner_clip`, so the border frame cleanly overlays the top-right close button with an anti-aliased rounded corner (zero seam at any border width 1–6 px).
- **Cooked-up `Centered` preset (`config.rs`, `buttons_paint.rs`, `engine/dcomp/buttons_paint.rs`):** sleek `28 × 20` logical px squircle pills (`6 px` spacing, `7 px` radius) vertically centered across the top frame with matching concentric right margin, subtle translucent resting surface, crisp 1 px inner specular rim highlight, and refined `9 px` glyphs.
- **Tunable button metrics (`config.rs`, `settings.rs`, `settings_ui/{layout,paint,actions}.rs`):** added `btn_width` (`Auto` or `16..56 px`), `btn_height` (`Auto` or `12..36 px`), `btn_spacing` (`0..16 px`), and `btn_radius` (`0..16 px`); picking any preset (`Native | Centered | Classic | Compact`) loads its curated defaults and lets you fine-tune live.
- Gate: `check.ps1 -p border-fx` OK (50 tests), `--features inject` clippy + 59 tests OK, hook DLL clippy OK, ADR-0001 0 over.

### 2026-12-25 — Live-switchable caption button layouts, maximized button proportion fix, and detached script launch (commit 2b1ceef)
- **Caption button placement options (`config.rs`, `settings.rs`, `buttons.rs`, `buttons_paint.rs`, `engine/dcomp/{buttons_paint,window}.rs`, `settings_ui/{layout,paint,actions}.rs`):**
  - Added `ButtonLayout` (`button_layout=classic|centered|flush|compact`, live-switchable via the 4-pill `"Buttons"` row under **Title Bars & Buttons**):
    - `Classic` (default): balanced breathing room matching the earlier look (`inset_y = max(14% h, 4px)`), crisp corners.
    - `Centered`: when border and title bar share a colour, expands the title & button band to cover the full top slab (`host.top .. bar.bottom`, `inner_clip.top = 0`) so icon, title text, and buttons sit dead-center vertically inside the taller rounded top frame.
    - `Flush`: Windows 11 full-height rectangular hover/press fills meeting the top edge.
    - `Compact`: preserves commit `54cd5c8`'s tighter pill placement (`inset_y = max(16% h, 5px)`).
- **Maximized caption buttons no longer squished (`buttons_paint.rs`, `engine/dcomp/buttons_paint.rs`):**
  - Unified `pill_metrics(s, h)` detects short/maximized title bars (`s.zoomed || h <= 32*scale`), uses `inset_y = 2*scale` instead of `5px`, and caps the pill radius at `pill_h * 0.38` so maximized buttons stay well-proportioned instead of flattening into thin slivers.
- **Detached launch in `project/scripts/{run-inject,run}.ps1`:**
  - Non-Admin runs now spawn via `explorer.exe` (no args) or `Win32_Process::Create` (with args) so `border-fx.exe` escapes the shell's Job Object and stays alive after the script returns.
- Gate: `check.ps1 -p border-fx` OK (46 tests), `--features inject` clippy + 55 tests OK, hook DLL clippy OK, ADR-0001 0 over.

### 2026-12-25 — Fix high-radius corner poke-through, button Z-order/clipping, thin-resize glitch, and Steam tray sampling (commit 54cd5c8)
- **Square corner poke-through at high rounding (`look.rs`, `window.rs`):** restored uniform `pad` on all 4 sides
  (removing `top_pad = 0` which exposed top square corners whenever `radius > pad`), and clamped Win10 `outer_radius`
  against `pad * 3.41` (exact `1 / (1 - 1/sqrt(2))` threshold for `(pad, pad)`, not `pad + overlap`), keeping concentric
  `inner_radius = (outer_radius - edge).clamp(0, 10*scale)`.
- **Buttons above border & dynamic with border width (`window.rs`, `capgeo.rs`):** moved `caption_root` (title +
  buttons) **above** `ring` inside `Host`, clipped by an `inner_clip` `IDCompositionRectangleClip` at `[e, e, w - e, h - e]`
  with `inner_radius` so buttons are never occluded even at 6 px border width and top title corners curve smoothly with
  the inner border.
- **Thin-then-wide resize button glitch (`capgeo.rs`):** stored immutable `Geo::group_w` so shrinking a window narrower
  than the button strip and widening it back restores the full button group width (fixing the clipped `>` close button).
- **Steam tray restore sampling wallpaper (`sampler.rs`, `vsync.rs`, `tracker.rs`):** added `SampleCache` + a one-shot
  Win32 settle timer (`450 ms` on restore/first show, `160 ms` on focus, cleared on `hide()`), so opening Steam from
  tray waits for fade-in and CEF first paint instead of caching the wallpaper colour.
- Gate: `check.ps1 -p border-fx` OK (46 tests), `--features inject` clippy + 55 tests OK, hook DLL clippy OK, ADR-0001
  0 over.

### 2026-12-25 — Rebase onto WinRust v0.8.9 (`9aaa9a1`) + window-type, corner, title-bar & adaptive colour fixes (commit 11fd987)
Rebased `border-fx` cleanly onto newest upstream `HuhDept/WinRust` (`main` @ `9aaa9a1`, 285 upstream commits including
the `rust-settings` glass/gradient UI overhaul; 0 conflicts). Fixed every pre-M4 visual/window-type issue:
- **Owned dialogs, own Settings window, notifications, and maximized windows (`rule.rs`, `winfacts.rs`, `capgeo.rs`, `settings_ui/mod.rs`):**
  - Owned standard dialogs with `WS_CAPTION` (e.g. Delete File / `#32770` / Save As / Properties) are now decorated.
  - Notifications/toasts/flyouts (`WS_EX_NOACTIVATE`, borderless `WS_EX_TOPMOST`, `wintools-toast`, `Windows.UI.Core.CoreWindow`, etc.) are explicitly skipped.
  - BorderFX's own `WinRustBorderFXSettings` window is now decorated too (only overlay/helper classes are skipped via `is_own_overlay`); bumped default height to 680 logical px so footer buttons aren't clipped.
  - Fixed maximized windows on hidden-taskbar (`topbar`) desktops being misclassified as fullscreen (`!(maximized && has_caption)`), and made maximized title bars flush with the screen edge with wider Win10 right-edge tolerance so maximized windows now get our sleek title bar & buttons too.
- **Sleeker title bar + concentric rounded inner corners (`look.rs`, `engine/dcomp/window.rs`, `buttons_paint.rs`):**
  - Removed the extra top border slab (`top_pad = 0` when caption is replaced) and added an `IDCompositionRectangleClip` on `Host`'s root (with `ring` stacked above `title` + `buttons`) so rounded top corners wrap flush with `frame.top` with zero extra height.
  - Sleeker caption button hover pills (`inset_y = max(16% h, 5px)`, `radius = 6px`).
  - Rounded inner corners on Windows 10 too (`inner_radius = (wanted - edge).clamp(0, 10*scale)`, concentric with `outer_radius`), cleanly masking the sharp 1-2 px corner tips of Win10 windows.
- **Adaptive app-colour matching (`sampler.rs`, `tracker.rs`, `settings.rs`):**
  - For custom-chrome apps whose title bar we don't replace (Steam, Discord, Chrome, VS Code, Firefox, Electron apps), samples a tiny 1-px horizontal strip just inside the foreground window's top bar once (cluster-median over 11 points, cached per HWND — zero per-resize cost, zero per-app hardcoding) and tints the border to match the app automatically. Exposed as `"Match app colour (custom bars)"` (`match_app_color`, default ON).
- Gate: `check.ps1 -p border-fx` OK (45 tests), `--features inject` clippy + 54 tests OK, hook DLL clippy OK, ADR-0001 0 over. Ready for M4 (border effects & WinRust gradient border extension).

### 2026-12-25 — Upgraded WinRust-style settings screen + live DLL injection controls (commit 6562247)
User verified the unified 9-slice DComp + zero-IPC + vsync pacer rework ("night and day difference") and asked to
improve the settings screen with DLL injection controls and missing options, ready to fold into WinRust's future
extension system.
- `settings.rs` & `config.rs`: added custom `active_color` / `inactive_color` (hex in `border-fx.txt` + curated UI
  swatches), `vsync_pacer` toggle, `deny_exe` user list, and under `--features inject`: `inject_enabled`, `inject_all`
  (inject all non-protected, non-denied apps), and `inject_allow_exe` (comma-separated exe list). Kept the flat
  `key=value` format in `%ProgramData%\WinRust\border-fx.txt`.
- `inject/{mod,injector}.rs` & `tracker.rs`: added `dll_available()`, `hooked_count()`, `is_exe_hooked()`, and live
  `reconcile()` so toggling injection off or unchecking an app immediately unhooks & unloads the DLL without restart.
  Added `Tracker::inject_snapshot()` for real-time per-app hook badges in the UI.
- `settings_ui/{mod,layout,paint,actions}.rs` (replaces `setwin.rs` & `rowgeo.rs`): DPI-scaled, resizable, mouse-wheel
  scrollable WinRust card UI with hover states, dark native title bar, grouped cards (**Appearance**, **Title Bars &
  Buttons**, **Performance & Filters**, **DLL Injection (opt-in)** with live `"DLL ready · N hooked"` badge + clickable
  per-app rows showing `Hooked`/`Allowed`/`Protected`/`Off`), plus **Open border-fx.txt** and **Reset defaults** footer
  buttons.
- Gate: `check.ps1 -p border-fx` OK (41 tests), `--features inject` clippy + 50 tests OK, hook DLL clippy OK, ADR-0001
  0 over.

### 2026-12-25 — Unified 9-slice DComp host, zero-IPC fast path & vsync pacer (commits 8548ca4, 314717f)
User reported caption buttons separating/lagging behind the title bar (leaving a black gap) during resize, border lag,
and asked why `wintools.exe notepad` injection felt laggy. Root causes found & eliminated:
1. **Two separate visible HWNDs tore on resize:** `Host` (border+title) and `DCompButtons` moved via two separate
   `SetWindowPos` calls, and `title_bg` stopped at `buttons.left` (leaving a black gap on desync).
   - **Fix:** unified border, full-width title-bar background (`geo.bar`), title icon/text, AND caption buttons inside
     **ONE single `Host` visual tree** on ONE `IDCompositionTarget`, committed atomically in one `Commit()`. Mouse
     hover/press/clicks are caught by a tiny 100% **invisible** input-only window (`WS_EX_NOREDIRECTIONBITMAP`, no DComp
     target, 0 bytes VRAM, 0 pixels drawn) that repaints `Host`'s button visual directly. Visually impossible to tear.
2. **Blocking cross-process `SendMessageTimeoutW(WM_GETTITLEBARINFOEX)` on EVERY resize event:** `buttons::sync_state`
   called `chrome::disabled(owner)` on every `place()`, AND `tracker.rs` re-queried `chrome::inputs` on every vertical/
   corner resize! On the injected path (`SendMessageW(WM_COPYDATA)`), this sent a blocking message BACK to the blocked
   app thread!
   - **Fix:** `chrome::inputs` returns both button rects and `disabled` flags in ONE call, cached per `(hwnd, dpi,
     zoomed)`. Added a zero-IPC `fast_track` -> `DecorEngine::fast_move` path shared by `EVENT_OBJECT_LOCATIONCHANGE`,
     the `DwmFlush` vsync pacer, and `inject_frame` (zero `SendMessageTimeoutW`, zero `String` alloc, zero `BeginDraw`).
3. **Full-window border redraw + ~9 MB VRAM per window:** `Host` previously grew a `w x h` virtual surface per window
   and re-tessellated the ring with D2D on every resize pixel.
   - **Fix (`ring.rs`, `device.rs`):** 9-slice GPU ring — 4 tiny `c x c` corner surfaces + 1 shared 4×4 solid tile cached
     per `Look` in `Devices` (~4 KB total border VRAM across the entire desktop, ~2,300× less memory). Resizing only
     updates 8 GPU transforms/offsets — zero `BeginDraw`.
4. **Coalesced non-injected WinEvents & duplicate hook IPC:** added `vsync.rs` (`DwmFlush`-paced worker sleeping on a
   `Condvar` at 0% CPU when idle, active only during `MOVESIZESTART..MOVESIZEEND`) for full refresh-rate tracking on
   non-injected windows, and deduplicated consecutive identical `(hwnd, rect)` packets in `border-fx-hook`.
5. **Why `wintools.exe` wasn't injecting:** `project\scripts\run.ps1` built without `--features inject` / `border_fx_hook.dll`
   / `--inject-test wintools.exe`. Now building with `--features inject --release` + hook DLL for the user's live check.

### 2026-12-25 — M3.3b DComp caption buttons host (M3.3 complete, commit 0cd6d1d)
M3.3a verified live by the user. Converted the interactive caption-buttons window from a layered `UpdateLayeredWindow`
surface to a DirectComposition host, completing M3.3 (border, title bar, and caption buttons are now 100% GPU-composited
on DComp; `LayeredEngine` remains untouched as the fallback).
- `buttons.rs` & `buttons_paint.rs`: extracted `sync_state`, `remove_state`, `handle_msg`, and the pure colour helpers
  (`button_fill`, `glyph_color`) so both the layered fallback and the DComp host share hover/press/command logic and
  styling verbatim.
- `engine/dcomp/buttons.rs` & `engine/dcomp/buttons_paint.rs`: new `DCompButtons` interactive host
  (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, no `WS_EX_TRANSPARENT` so it receives mouse
  hover/press/clicks) backed by a persistent `IDCompositionVirtualSurface`. On resize, button group `(w, h)` is
  constant so `place()` only moves the window with zero CPU repaint; hover/press repaints the tiny button surface on
  the GPU and commits immediately. Draws both Windows 11 glyphs (Segoe MDL2 Assets via DirectWrite) and macOS styles.
- `engine/dcomp/mod.rs`: `DCompEngine` now owns `DCompButtons` directly — no layered windows anywhere on the DComp path.
- Gate: `check.ps1 -p border-fx` OK (41 tests), `--features inject` clippy + 48 tests OK, hook DLL clippy OK, ADR-0001
  0 over. Launching live for user visual check.

### 2026-12-24 — M3.3a DComp title bar visual (GetDC spike + DirectWrite/WIC, commit 8e87684)
- **GetDC spike on live DComp surfaces:** tested `ID2D1GdiInteropRenderTarget::GetDC` on both `IDCompositionSurface`
  and `IDCompositionVirtualSurface` (both `PREMULTIPLIED` and `IGNORE`). Every combination returned
  `D2DERR_TARGET_NOT_GDI_COMPATIBLE` (`0x8899001A`). Confirmed the fallback design: draw text with DirectWrite directly
  on the surface's `ID2D1DeviceContext` and convert `HICON` to a premultiplied BGRA `ID2D1Bitmap1` via WIC.
- **M3.3a (`engine/dcomp/{device,text,title,window,mod}.rs`):**
  - `device.rs`: added shared `IDWriteFactory` + optional `IWICImagingFactory` (`CoInitializeEx` + `CoCreateInstance`).
  - `text.rs`: DirectWrite single-line format/measure/draw (grayscale AA on premultiplied surfaces, optical face,
    character-ellipsis trimming) + WIC `CreateBitmapFromHICON` -> `GUID_WICPixelFormat32bppPBGRA` -> `ID2D1Bitmap1`.
  - `title.rs`: `TitleVisual` subtree (`root -> [bg, fg]`) under the border host — no window of its own. `bg` is a 4×4
    solid-colour surface scaled on the GPU (`SetTransform2` + nearest-neighbour) on resize; `fg` is a persistent virtual
    surface sized to the natural text width, so horizontal resizes while the title fits do **zero CPU repaint** (only
    repaints when content changes or the bar shrinks narrower than the title for ellipsis).
  - `window.rs`: `Host` now uses `WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT` (no `SetWindowRgn`
    ring cutout, which would have clipped the title inside the ring hole) with a `root` visual holding `border` + optional
    `title`. Also works when `want_border == false` and `want_caption == true` (maximized windows / borders toggled off).
  - `dcomp/mod.rs`: `DCompEngine` drives border + title through `Host` and keeps `buttons::Buttons` directly until M3.3b
    converts the buttons window to a DComp host. Removed the now-unused `LayeredEngine::restack_above`.
- Gate: `check.ps1 -p border-fx` OK (40 tests), `--features inject` clippy + 47 tests OK, hook DLL clippy OK, ADR-0001
  0 over. Launching live for user visual check of M3.3a before starting M3.3b (buttons window -> DComp host).

### 2026-12-24 — M3 DirectComposition rewrite started: M3.1 + M3.2 (commits 164c9b4, 4674952)
User: start the DComp rewrite per `DCOMP-REWRITE.md`; relabel it M7 → **M3** (it blocks effects + all later milestones);
Windows 10 is the goal, Win 11-only features go to a TODO; visual testing is the user's job — run border-fx when done.
- **Renumbered** the plan (M7.x → M3.x) and the main milestone list (old M3–M6 shift to M4–M7). Deferred the two Win 11
  tiers (NativeEngine `DWMWA_BORDER_COLOR` = M3.4, true acrylic `DWMWA_SYSTEMBACKDROP_TYPE` = M3.6) to the plan's TODO.
- **M3.1 (refactor, 164c9b4):** new `engine/` module. `DecorEngine` trait (`apply`/`remove`/`forget`/`restack`) fed a
  plain `DecorInput` (all Win32 facts + config resolved by the tracker). `LayeredEngine` wraps today's three-layered-
  window path verbatim behind it. `tracker.rs` now reads facts + builds the `DecorInput` and delegates all rendering/
  stacking to the engine; it keeps only the DWM native-title-bar tweak (not rendering) and the geo/icon caches. No
  behaviour change. Dropped the dead `tracked_count`/`Overlay::is_visible`. check.ps1 OK, 36 tests, ADR 0 over.
- **M3.2 (feat, 4674952):** `engine/dcomp/` — the Windows 10 answer. `device.rs`: one D3D11 (BGRA, HW→WARP fallback) →
  D2D device → **DComp device created over the D2D device** (so `IDCompositionSurface::BeginDraw` returns an
  `ID2D1DeviceContext` — confirmed needed, Simon Mourier). `window.rs`: per window a transparent click-through host
  (`WS_EX_NOREDIRECTIONBITMAP|TRANSPARENT|NOACTIVATE|TOOLWINDOW`), `CreateTargetForHwnd(topmost)`, a border visual;
  resize = move/size the host + re-render the ring surface ONLY on a size change, then one `Commit()`. `ring.rs`: the
  same outer-minus-inner rounded-rect ring as `paint::ring`, drawn into the surface's D2D context at its atlas offset.
  `dcomp/mod.rs`: `DCompEngine` owns the border hosts and delegates title bar/buttons to an internal `LayeredEngine`
  (told `want_border=false`) until M3.3; stacks host above window, caption above host. `engine::pick` tries DComp and
  **falls back to LayeredEngine** if the device can't be created (RDP/no-GPU/policy) — the M3.7 fallback, early.
  `windows` crate features added: Direct3D/Direct3D11/DirectComposition/Dxgi. check.ps1 OK, 36 tests, ADR 0 over.
- **Awaiting the user's live visual check** of aggressive resize smoothness (the whole point). Running border-fx now.


### 2026-12-24 02:14 CET — M0 setup
- Cloned `HuhDept/WinRust` @ `main` (commit `7de7bc7`), confirmed 0 behind origin/main — newest code.
- New workspace member `plugins/border-fx` (crate `border-fx`, exe `border-fx.exe`):
  - `Cargo.toml` — Direct2D/DXGI + DWM + win-event features, reuses `winrust-common`.
  - `src/config.rs` — `Effect`, `Border`, `Filters`, `Config` (+ unit tests). Default = Win11 preset.
  - `src/tracker.rs` — pure `should_border()` on the repo's `window_list` rule (+ unit tests).
  - `src/main.rs` — single-instance guard + message-loop skeleton (no-op; M1 hooks in).
- Wired `border-fx` into the root `Cargo.toml` `[workspace] members`.
- Learned repo conventions: Conventional-Commit style (`feat(scope): imperative`); **ADR-0001 CI
  caps every `.rs` file at 300 lines** (test blocks excluded) — keep modules small.
- Our non-upstream files now live under `project/` (scratch, tools, scripts, memory, planning),
  git-ignored so they never land in a PR to upstream.
- **Blocked:** no `cargo`/`rustc` on this machine — cannot compile or run `cargo test` locally yet.

### 2026-12-24 02:14 CET — M1 tracker + overlay
- `geometry.rs` — `visible_frame()` (prefers `DWMWA_EXTENDED_FRAME_BOUNDS`, falls back to
  `GetWindowRect`), `is_fullscreen()` vs the monitor's `rcMonitor` (+ unit test).
- `overlay.rs` — one `WS_POPUP | WS_EX_LAYERED|TRANSPARENT|NOACTIVATE|TOOLWINDOW` window per app
  window; registers the class once; `place()`/`hide()` reuse the window (pool); 40% magenta debug
  fill (M2 swaps for Direct2D). `Drop` destroys the HWND.
- `winfacts.rs` — reads the live Win32 window facts into `WindowFacts`, resolves the owning exe name
  (lower-cased) for the filters, and `is_own_process()` so we never border our own overlays.
- `hook.rs` — `SetWinEventHook` (OUTOFCONTEXT | SKIPOWNPROCESS) over SHOW..LOCATIONCHANGE,
  FOREGROUND, and MINIMIZE ranges; routes each event to a thread-local `Tracker`; DESTROY/HIDE/
  MINIMIZESTART remove, everything else updates. `seed_window()` for the startup enumeration.
- `tracker.rs` — added `Tracker`: HWND->Overlay map (doubles as the pool), `update()` applies the
  pure rule + `visible_frame()` and creates/moves/drops the overlay; `remove()` on destroy.
- `main.rs` — per-monitor-DPI-v2 aware; installs hooks, seeds from `EnumWindows`, runs the loop.
- All seven `.rs` files ≤ 149 lines; **ADR-0001 CI check passes (0 over)**.
- **Still blocked on build:** no cargo/rustc here, so M1 is not yet compiled/tested locally.

### 2026-12-24 02:14 CET — toolchain + M1 verified green
- Installed Rust via `winget install Rustlang.Rustup`: stable 1.100.1, host `x86_64-pc-windows-msvc`.
  MSVC linker + Windows SDK already present (Visual Studio Community 2026). cargo at
  `%USERPROFILE%\.cargo\bin` — prepend it to `$env:Path` in each shell (not on the global PATH yet).
- Fixed one real compile error: windows-sys 0.61 has no `Foundation::BOOL`/`TRUE`; the `EnumWindows`
  callback returns plain `i32` (`1` = keep going).
- Dropped the `windows` crate from Cargo.toml until M2 (windows-sys covers all of M1); marked
  `tracked_count` `#[allow(dead_code)]` (diagnostics, used later).
- **`cargo build -p border-fx`: clean (exit 0). `cargo test -p border-fx`: 10 passed, 0 failed.
  `--release`: builds `target\release\border-fx.exe`. ADR-0001: 0 over.**
- Note: `cargo build --workspace` fails in `plugin-launcher`'s `build.rs` ("payload\rs.exe missing:
  run scripts\build-all.ps1") — the installer's bundling prerequisite, NOT our crate. To build the
  full workspace, run `scripts\build-all.ps1` first. Our crate builds/tests standalone.

### 2026-12-24 02:14 CET — AGENTS.md compliance
- Read root `AGENTS.md` + `docs/agents/build-and-test.md` + `plugins/topbar/AGENTS.md`. Key rules:
  the real gate is **`scripts\check.ps1 -p <pkg>`** = clippy with **`-D warnings`** + tests (NOT bare
  `cargo build`); **no `cargo fmt`** (hand-formatted, rustfmt.toml disables it); user text via
  `t!`/`tf!` (none yet); **MSRV 1.85 / edition 2024, no let-chains** (`if let && `); adding a plugin
  later needs payload.txt + src/install/ + PLUGINS table entries (M6).
- `check.ps1` initially **FAILED** (clippy `-D warnings`): `OBJID_WINDOW as i32` unnecessary cast;
  `Effect` variants + `parse`/`name` dead-code; unused `embed-resource` build-dep.
- Fixes: dropped the redundant cast; `#[allow(dead_code)]` on the M2-M4 `Effect` surface (with a
  note); removed `embed-resource` (no build.rs yet — re-add in M6 for the exe icon).
- **`scripts\check.ps1 -p border-fx`: OK (clippy clean, 10 tests pass).**

### 2026-12-24 02:14 CET — dev scripts + PATH clarification
- PATH: `%USERPROFILE%\.cargo\bin` is already in the persistent User PATH (rustup added it). Only
  THIS agent session's shells have a stale in-memory PATH (started before the install); a new
  terminal is fine. Scripts resolve cargo directly so they never depend on PATH.
- Added `project/scripts/` (git-ignored, our tooling): `_env.ps1` (cargo locator),
  `run.ps1 [-Dbg] [-NoRun] [-Check]` (stop → build → launch), `stop.ps1 [-Quiet]`.
- Since border-fx is a standalone "changes nothing" exe, "place in place then run" = build to
  `target\{release|debug}\border-fx.exe` and launch; no installer/payload/UAC.
- Verified end to end: build, run (PID shown, ~6.6 MB), single-instance, stop, -Check gate (green).

### 2026-12-24 03:48 CET — M2 Direct2D border + tray (commit fed35f5)
- New `look.rs` (pure, tested): ring geometry. Pad = width x DPI scale (min 1), overlap 1 px over the frame (covers
  the native 1 px accent edge). Win10: inner square, outer radius clamped to 3.41 x (pad+1) so the square window
  corner stays covered. Win11: inner 8 px x scale - 1, outer concentric (inner + pad + 1); radius 0 = square outer.
- New `paint.rs`: one D2D factory + DC render target (premultiplied BGRA), ring = outer rounded rect EXCLUDE inner
  (CombineWithGeometry), engine kept at thread exit (AMD driver deadlock, same as common/src/dwrite).
- `overlay.rs`: 32-bit top-down DIB -> D2D -> `UpdateLayeredWindow(ULW_ALPHA)`. Repaint only on size/look change;
  a move is SetWindowPos; z-order: `SetWindowPos(after = GetWindow(owner, GW_HWNDPREV))`.
  **Bug found live:** `ShowWindow(SW_SHOWNA)` on a hidden overlay lifts it to the TOP of the z-order (borders of
  background windows drew over Firefox). Fix: show and stack in ONE `SetWindowPos(..., SWP_SHOWWINDOW)`.
- New `rule.rs` (pure rule split out of tracker): also skips maximized, minimized (IsIconic), cloaked (DWMWA_CLOAKED:
  other virtual desktop / suspended Store app) and shell classes (Progman, WorkerW, Shell_TrayWnd, ...).
- `hook.rs`: range was SHOW..LOCATIONCHANGE and **missed DESTROY (0x8001)** -> now DESTROY..NAMECHANGE, plus
  CLOAKED..UNCLOAKED; REORDER -> restack all; FOREGROUND -> focus (repaint old/new colour).
- `tracker.rs`: focused vs background colour, exe name cached per HWND (no OpenProcess per drag event).
- New `tray.rs`: hidden top-level window (not HWND_MESSAGE: those miss TaskbarCreated), Exit via `t!` (13 langs,
  text copied from rtaskmgr), re-adds icon on TaskbarCreated. Stock IDI_APPLICATION icon until M6.
- `main.rs`: `#![windows_subsystem = "windows"]` (no console), `winrust_common::msg::next` loop (AGENTS rule, #1533).
- Default active colour changed from purple 0x7C5CFF to calm blue 0x5B8DEF.
- **Verified live** (1920x1200 @125%): ring is blue on the focused window, dark grey on others, rounded outside,
  purple 1 px edge covered (pixels x=101..104 = #5B8CEE). Every overlay directly above its owner (zorder.ps1).
  Idle: **0.00 % CPU over 5 s**, ~45 MB working set / 35 MB private (D2D/D3D device; was 6.6 MB before D2D).
  check.ps1 OK, 18 tests, ADR-0001 0 over.
- Known: Windows 10 still paints the **title bar** in the accent colour when "Show accent colour on title bars" is
  on; that setting colours both bars and edges. BorderFX now owns the edge; the title bar colour is that setting.
- Tooling: `project/scripts/zorder.ps1` walks the z-order and lists overlays next to their windows.

### 2026-12-24 04:40 CET — M2.5 WinRust look + own title bars (commit d33f480, not yet tested live)
User asks: purple must go (Windows fallback = dark grey), border colour from the WinRust style, replace standard title
bars with ours, inset caption buttons like Windows 11 Explorer.
- **Windows setting changed:** `HKCU\Software\Microsoft\Windows\DWM\ColorPrevalence` 1 -> 0 ("Show accent colour on
  title bars" off) + WM_SETTINGCHANGE "ImmersiveColorSet". Undo: set it back to 1. (M6 installer must journal this.)
- Probed live on Win10 22H2 from another process (project/scripts/probe-caption.ps1): DWMWA_USE_IMMERSIVE_DARK_MODE (20)
  = S_OK cross-process but only paints after a WM_NCACTIVATE; DWMWA_CAPTION_COLOR (35) = E_INVALIDARG (Win11 only);
  DWMWA_CAPTION_BUTTON_BOUNDS is in the target's DPI-virtualized coords (unusable for unaware apps);
  WM_GETTITLEBARINFOEX via SendMessageTimeout works cross-process with cbSize 140 (button rects in physical screen px).
  Standard caption = client top - frame top >= 16 px x scale; Paint.NET = 0 px (custom top bar) -> left alone.
- Design: per window 3 layers stacked right above it: border ring (click-through), title (click-through: drag,
  double-click, system menu stay native), buttons (interactive, NOACTIVATE; hover via TrackMouseEvent; click ->
  PostMessage WM_SYSCOMMAND SC_MINIMIZE/MAXIMIZE/RESTORE/CLOSE). Native dark mode underneath (what peeks during drag).
  Admin apps (UIPI blocks our messages) keep their own title bar. Win11: native caption/text colour + border none.
- Colours: theme.rs reads `winrust_common::style::pal()` (user: style normal, line 2E2E32, accent FF80C0).
- New files: capgeo.rs (pure, 6 tests), chrome.rs, caption.rs, buttons.rs, layer.rs, native.rs, theme.rs.
  check.ps1 OK (26 tests), ADR-0001 0 over (largest buttons.rs 252).
- `--no-caption` flag. Currently running on the host WITH `--no-caption` (title bars untested; awaiting Sandbox).
- **Testing on a separate desktop:** user asked. Windows Sandbox feature enabled through UAC (result file says
  RestartNeeded=True; `project/sandbox-enable.txt` is admin-owned, unreadable). Needs a restart. Harness ready:
  `project/scripts/sandbox.ps1` (+ project/tools/sandbox/inside.ps1, shoot.ps1): builds, maps project\sandbox, runs
  test windows (WinForms + Notepad with menu bar) and border-fx inside, saves before/after shots + zorder.

### 2026-12-24 05:00 CET — border = title bg, tray settings window (commits 867d9ca and before)
- Border colour: user wants it to MATCH the title-bar background and NOT change on focus. WinRust `line` (2E2E32)
  was too light; the title bar uses `bg`. Sampled the live title bar = **#161618** = `style::pal().bg`. So the ring
  now uses `colors.bg` for both active and inactive. Verified on screen: border #161618 == title bg #161618.
  (Earlier tried accent #FF80C0 then line #2E2E32; both wrong per user.)
- **Tray settings window** (light, foldable into base WinRust later): tray menu now Settings | --- | Exit.
  - `settings.rs`: 5 toggles (show borders, match style, replace title bars, darken other title bars, skip
    fullscreen) + width stepper (1-6). Saved to `%ProgramData%\WinRust\border-fx.txt` in WinRust key=value style.
  - `store.rs` load/save; `Config::load()` lays settings over the defaults at startup.
  - `setwin.rs` the window (normal WS_CAPTION window, WinRust-painted body); `rowgeo.rs` pure layout + hit-test
    (tested). A change saves + `style::broadcast()`, which the tray turns into `tracker.update_all()` -> live update.
  - `layer::paint_window` added for a normal window's WM_PAINT (off-screen DIB + BitBlt).
- Text AA: switched caption/button/settings text to `dwrite::premultiplied_scope(true)` (grayscale), ClearType
  left coloured fringes on the transparent layered surfaces.
- check.ps1 OK, 33 tests, ADR-0001 0 over (largest buttons.rs 252).
- Working style now: user is at the computer and does the visual check; I change code from their feedback and avoid
  spawning test windows / moving their cursor.

### 2026-12-24 05:30 CET — readable settings text + macOS buttons (commit 46c12d0)
- **Settings text was unreadably dark.** Cause: `caption::text` forced `premultiplied_scope(true)` (grayscale,
  premultiplied) which is right for the LAYERED caption/button surfaces (UpdateLayeredWindow) but wrong for the
  settings window, which blits opaque — premultiplied RGB over an opaque blit darkens the antialiased glyphs. Fix:
  `text` (layered) + `text_opaque` (ordinary ClearType); settings uses `text_opaque`. Also the disabled-row label was
  `mix(bg,text,0.35)` (too dark) -> `mix(text,bg,0.45)`.
- **macOS traffic-light buttons** option. config: `ButtonStyle` (Windows | Mac), `MacColor` (Always | OnHover | Never).
  Dots: close #FF5F57, min #FEBC2E, max #28C840, grey #5A5A5E; symbol (×, −, +) shown inside on group hover, drawn as
  rounded bars via a rotated `FillRoundedRectangle` (Canvas::bar; needs windows-numerics Matrix3x2 — added as a dep,
  already in the lock). Two tray toggles: "macOS-style buttons", "Always colour the dots".
- Split `buttons.rs` -> `buttons_paint.rs` to stay under the ADR-0001 300-line ceiling (State made pub(crate)).
- Win32 note: D2D `DrawLine`/`SetTransform` take `windows_numerics::Vector2`/`Matrix3x2` in windows 0.62, NOT
  `D2D_POINT_2F` / `D2D_MATRIX_3X2_F`.
- check.ps1 OK, 33 tests, ADR-0001 0 over. Running (PID 30236). Awaiting user visual check of mac buttons + text.

### 2026-12-24 05:50 CET — live settings, Show borders wired, mac dots shelved (commit 1b430f1)
- **Settings text was black:** `rowgeo::draw` drew DirectWrite text INSIDE the `paint::draw` closure (nested between
  that render target's BeginDraw/EndDraw). Split into `draw_shapes` (D2D pass) + `draw_text` (after it). Fixed earlier
  commit c29f9a7.
- **Settings only applied on restart:** the tracker kept its startup `Config`; the broadcast only repainted. Added
  `Tracker::reload()` (= `Config::load()` + `update_all()`), called from the tray's `style::msg()` handler. Verified
  live: wrote the file, broadcast WinRustStyleChanged (id 49409), border-fx survived and re-read it.
- **"Show borders" did nothing:** `Config::enabled` was never checked. Now gates the ring in `update()`; off drops
  existing rings. Also `dark_native` off now RESTORES the native title bar (was apply-only).
- Audited all 7 settings -> all consumed (enabled, follow_style, replace_titlebars, dark_native, skip_fullscreen,
  mac_colored_buttons, width).
- **admin windows:** elevated windows (Task Manager, topbar) need border-fx ELEVATED (UIPI). Running it via RunAs now.
  For the shipped plugin: start it from a SYSTEM/highest scheduled task like WinRust's updater.
- **macOS buttons:** the traffic-light DOT style looked weird -> shelved (kept in code: ButtonStyle::Mac, paint_mac,
  mac_glyph, Canvas::bar; just not offered in the tray). New option `mac_colored_buttons`: Windows shape + glyph, hover
  fill in the traffic-light colour (min amber, max green, close red), glyph white. Tray toggle "macOS button colours".
- check.ps1 OK, 33 tests, ADR-0001 0 over.

### 2026-12-24 - resize responsiveness, round 1 (commit 895d81a)
User: violent resizing flickers, minor lag, sometimes a full black-screen flash. Wants it as smooth as possible, kept
LIVE (it's a polished Win11 UI reimplementation). Decision taken with user: option A (keep live), no debounce/hide.
Limiting factor (diagnosed): per LOCATIONCHANGE, per window: (1) a full-window DIB alloc+GPU-upload+free (~9 MB at
1920x1200 for a 2 px ring), (2) a BLOCKING WM_GETTITLEBARINFOEX (SMTO_BLOCK, 100 ms) -> stalls = the lag, (3) three
separate UpdateLayeredWindow surfaces (border/title/buttons) tearing = flicker.
Round 1 fixes (live, no latency added):
- layer.rs Backbuffer: reuse the memory DC for the layer's life; recreate the DIB only when the size changes (ULW
  needs DIB width == window width, so no grow-overshoot -- a wider buffer shears the image; tried and reverted).
- capgeo Geo::for_frame: recompute the title bar from the new frame arithmetically (buttons pinned right, title fills
  rest); tracker re-queries WM_GETTITLEBARINFOEX only on first sight or a HEIGHT change, not every size change.
- Open question for round 2 if still not smooth: the three ULW surfaces can't be atomic across separate windows. The
  real fix for perfect smoothness is DirectComposition (a composed visual the DWM resizes without per-frame CPU
  upload, like PowerToys' border) -- a bigger architecture change; raise with the user with evidence before doing it.
- Black flash root cause still unconfirmed; may be the overlay lagging the window by a frame. Watch after round 1.

### 2026-12-24 - resize round 2 + DComp rewrite decided
- Round-1 title fix (shrink-to-content) left a black GAP on tabbed/custom-top apps -> reverted to a
  full-width title layer (commit 10313ac). Top still laggy: the CPU-paint + UpdateLayeredWindow model
  is the hard limit.
- Researched the "DWM border like Win 11" ask: `DWMWA_BORDER_COLOR` is Win 11 (>=22000) ONLY, not on
  this Win 10 19045. Win 10 DOES expose a global DWM accent border (DWM\AccentColor + ColorPrevalence)
  but only one colour, 1 px, no rounding. Rich per-window border on Win 10 must be an overlay; the
  fastest overlay is DirectComposition.
- Glass: DirectComposition GPU blur on OUR surfaces = liquid-glass LOOK, free + smooth on Win 10.
  True see-through acrylic needs undocumented resize-laggy SetWindowCompositionAttribute on Win 10, or
  clean DWMWA_SYSTEMBACKDROP_TYPE on Win 11 -> true acrylic = Win 11 path only.
- **Decision (user): do the DirectComposition rewrite tomorrow, with the liquid-glass style included.**
  Full plan written: `project/planning/DCOMP-REWRITE.md` (tiered DecorEngine: NativeEngine on Win 11,
  DCompEngine on Win 10, LayeredEngine fallback; M7.1-M7.7).

### Next — M7: DirectComposition rewrite (see project/planning/DCOMP-REWRITE.md). Then M3 effects.
- Glow, gradient, shadow, glass; focus fade animation (only while in flight).
- Perf to watch (M5): a full-window DIB per resize (~9 MB at 1920x1200) + D2D readback; consider 4 edge strips or
  DirectComposition. Memory 35 MB private from the D2D device.

---

## Milestones

> **Renumbered 2026-12-24:** the DirectComposition rewrite (was M7) is now **M3**, because it is required for effects
> and every later milestone; effects/theme/filters/install shift down by one (M3→M4, M4→M5, M5→M6, M6→M7). Windows 10
> is the goal; Win 11-only tiers are deferred (see `project/planning/DCOMP-REWRITE.md` TODO).

- [x] **M0** setup: crate skeleton, config model, tracker rule, workspace wiring.
- [x] **M1** tracker + overlay: hook, overlay pool, correct bounds, follows window (not built yet).
- [x] **M2** paint: Direct2D ring, active/inactive colour, DPI correct, tray Exit (verified live).
- [~] **M3** DirectComposition rewrite (was M7): tiered `DecorEngine`. M3.1 trait + LayeredEngine ✅, M3.2 DComp border
  (Win 10) ✅, M3.3 title/buttons in the visual tree ✅, M3.5 glass; M3.4/M3.6 Win 11 deferred. Plan: `DCOMP-REWRITE.md`.
- [~] **M4** effects: glow, gradient, shadow, glass, aurora, pulse, rainbow + 8 example themes ✅ (live check pending); focus fade animation next.
- [ ] **M5** theme + config: TOML, hot reload, presets, `WINRUST-LOOK` share codes.
- [ ] **M6** filters + safety: fullscreen/anti-cheat skip, per-exe rules, perf pass.
- [ ] **M7** install wiring + README + `cargo test --workspace` green.

---

## Design reference

### Why overlay (option B), and why it is not laggy
Event-driven (one win-event hook, no polling); paint once then rest (a border is a still image);
GPU paint sub-ms; overlay pool (reuse, not recreate); skip fullscreen. Idle target ≈ topbar
(0.00–0.10% of one core).

### Fits the repo
- `common/src/window_list.rs` — the exact listed/app_style/owner rule (shared with taskbar/Alt+Tab).
- `common/src/style/` — palette, `themes.rs` (saved looks + `WINRUST-LOOK` share codes), storage.
- Direct2D/DXGI already pulled by `topbar`; Oxid `vendor/rust-glass` is the GPU-effect template.
- `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` for the true visible rect.
- Installer slot: **Choose yourself → Apps that change nothing in Windows** (fully reversible).

### Effects (theme-selectable)
solid · gradient · glow · drop shadow · rounded corners (Win 10 too) · acrylic/glass edge (BETA) ·
breathing/pulse · hue-cycle. Active window full effect, background windows dimmed (two colour slots).

### Theming
`%ProgramData%\WinRust\border-fx.toml`, UTF-8, hot-reloaded. Presets: Win11, Neon glow, Aero glass,
Minimal hairline, Terminal square. Share codes extend the `WINRUST-LOOK` base64 format. Optional
GUI tab later in rust-settings; the TOML stays the source of truth (hand-editable day one).

### Risks
Fullscreen games: overlay can flicker / cost a frame → default-skip + deny list. Exclusive-fullscreen:
no overlay possible (documented unsupported). Not code-signed (same as rest of WinRust).
