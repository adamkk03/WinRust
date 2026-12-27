# BorderFX — DirectComposition rewrite plan (M3)

> **Renumbered M7 → M3** (2026-12-24): this rewrite is a prerequisite for effects and every later milestone, so it
> moves ahead of them in the main plan. Sub-milestones are M3.1–M3.7 below (was M7.1–M7.7). **Windows 10 is the
> target**; the two Windows 11-only tiers (NativeEngine `DWMWA_BORDER_COLOR` = M3.4, true acrylic
> `DWMWA_SYSTEMBACKDROP_TYPE` = M3.6) are deferred to the TODO at the bottom, not built now.
>
> **Done so far:** M3.1 (DecorEngine trait + LayeredEngine, pure refactor) and M3.2 (DCompEngine border, Win 10) —
> both `scripts\check.ps1` green, ADR-0001 clean, committed on `border-fx` (local). Awaiting the user's live visual
> check of the resize.

Written 2026-12-24 for the next session. Goal: make the decor (border, title bar, buttons) resize
with zero lag/flicker by letting the GPU compositor (DWM) do the work, and unlock a liquid-glass
look as a side effect. This replaces the per-event CPU paint + `UpdateLayeredWindow` on three
separate layered windows.

Read first: `project/planning/IMPLEMENTATION.md` (history), `project/memory/ENV.md` (build facts),
root `AGENTS.md` + `docs/agents/build-and-test.md` (the `scripts\check.ps1` gate, ADR-0001 300-line
ceiling), and `vendor/rust-glass` (WinRust's existing GPU Liquid Glass — reuse its ideas/shaders).

---

## Why (the limiting factor, confirmed)

Each resize event, per window, today does: CPU paints a window-sized DIB -> Direct2D -> 3×
`UpdateLayeredWindow` (border, title, buttons). That is a per-frame CPU paint + GPU upload, ×3
windows that cannot update atomically. The title bar re-renders DirectWrite text on every width
change. This is the lag, the flicker (3 surfaces tear), and was the black flash.

Two things the OS exposes instead:
- **Win 11 (build >= 22000):** `DWMWA_BORDER_COLOR` — the DWM draws the border itself. Free. NOT on
  Win 10 (returns E_INVALIDARG; confirmed by komorebi, byteatom/WinBorderColor).
- **Win 10 + Win 11:** **DirectComposition** — one GPU visual tree the DWM composites; on resize we
  change the visual size/clip and `Commit()`, no CPU repaint, no per-frame upload. This is the
  Win 10 answer and the base engine for everything below.

Glass: DirectComposition can run `IDCompositionGaussianBlurEffect` + tint on OUR surfaces entirely
on the GPU -> the liquid-glass LOOK, free and smooth on Win 10. True see-through acrylic (blurring
the real windows behind) needs the undocumented, resize-laggy `SetWindowCompositionAttribute` on
Win 10, or the clean `DWMWA_SYSTEMBACKDROP_TYPE` on Win 11 — so true acrylic is a Win 11 path only.

---

## Target architecture

A **tiered border engine**, chosen at runtime from the OS build:

```
trait DecorEngine {
    fn apply(&mut self, hwnd, frame, look, caption, focused) ;
    fn remove(&mut self, hwnd) ;
    fn restack(&mut self, hwnd) ;
}
```

- **Win 11 → `NativeEngine`**: `DWMWA_BORDER_COLOR` + `DWMWA_CAPTION_COLOR`/`TEXT_COLOR` (we already
  do caption colours on Win 11 in `native.rs`). No overlay for the border at all. Title bar: keep
  the current layered caption only where the app has a standard bar, OR use native caption colour +
  the app's own buttons. Decide during build: simplest is native border + native caption colours,
  no overlay — fully free.
- **Win 10 → `DCompEngine`**: one DirectComposition device + target per window, a visual tree:
  - border visual (a 9-slice or a stroked rounded-rect surface),
  - title visual (icon + text, re-rendered only on content change),
  - buttons visual (hover/press handled as today, but composed),
  - optional glass visual (blur+tint) behind them.
  Resize = set visual transform/size + `Commit()`. No per-event CPU paint.

`config`/`settings`/`rule`/`look`/`capgeo`/`theme`/`winfacts`/`chrome` stay as-is (they are pure or
Win32-read). The rewrite is confined to the **rendering layer**: replace `layer.rs` + `overlay.rs` +
the layered-window paths in `caption.rs`/`buttons.rs` with DComp equivalents. `paint.rs` (Direct2D)
is reused to render INTO the DComp surfaces (D2D can target a DComp surface via its DXGI surface).

---

## DirectComposition specifics (Win 10)

- Device: `DCompositionCreateDevice3` (or `CreateDevice2`) over a D3D11 device (`D3D11CreateDevice`
  with `BGRA_SUPPORT`). One device shared by all windows (UI thread).
- Per window: `IDCompositionDevice::CreateTargetForHwnd(hwnd_overlay, topmost=true)` on a small
  owned HWND (still needed as the compositor host; it is NOT painted via ULW anymore), or compose
  onto a child visual. Prefer a single transparent host window per decorated window, sized to the
  frame, with the visual tree inside.
- Surfaces: `IDCompositionDevice::CreateSurface` (or a `CreateVirtualSurface` for the border so
  resize does not reallocate). Draw into it with Direct2D (`ID2D1DeviceContext` bound to the DXGI
  surface from `BeginDraw`).
- Resize: change the visual's `SetTransform`/clip and the host window size; re-render a surface ONLY
  when its content (not its on-screen size) changes. `Commit()` once per batch.
- Z-order: the host window stacks above its owner as today (`SetWindowPos` after GW_HWNDPREV); the
  compositor keeps the visuals glued to it. Click-through: `WS_EX_TRANSPARENT` on the host.
- Rounded corners: a rounded-rect geometry clip on the border visual (crisp, GPU, any radius).

## Glass (liquid-glass look, Win 10, free)

- A blur effect graph on an opaque gradient/noise surface we own: `IDCompositionGaussianBlurEffect`
  -> tint (`CreateColorMatrixEffect` or a D2D flood blend) -> highlight line. This is a self-contained
  look, not a backdrop — no window-behind sampling, so no resize lag.
- Reuse `vendor/rust-glass` ideas; expose as a `glass` effect in `config::Effect` (already stubbed).
- True acrylic (behind blurred): Win 11 `DWMWA_SYSTEMBACKDROP_TYPE`; skip on Win 10. Settings toggle
  shown only on Win 11.

---

## Milestones (each a PR, `scripts\check.ps1` green, ADR-0001 <=300 lines/file)

- **[x] M3.1** `DecorEngine` trait + pick the engine by OS build; move the current layered path behind a
  `LayeredEngine` impl (no behaviour change). Pure refactor, keeps everything working. — commit 164c9b4.
- **[x] M3.2** `DCompEngine` border only: D3D11+DComp device (over a D2D device so surface `BeginDraw` gives a D2D
  context), per-window transparent host + target, a border visual (rounded-rect ring, themed colour), resize via
  move + Commit. Title bar/buttons still ride the layered engine until M3.3. — commit 4674952. **Resize smoothness is
  the live check the user does next.**
- **[x] M3.3** Move the title bar + buttons into the DComp visual tree; keep hover/press input. Title
  text re-renders only on content change. **(DONE, 2026-12-25.)**
  - **Key decision:** a DComp visual is pixels only -- it cannot receive clicks. So:
    - **Title** (click-through: drag / double-click / system menu pass to the app) becomes a pure DComp visual under
      the border host -- NO window of its own. Drawn once per content change, GPU-composited on resize.
    - **Buttons** (hover highlight + click -> WM_SYSCOMMAND) KEEP a real window for hit-testing, but that window is
      converted from a layered `UpdateLayeredWindow` surface to a DComp host (like the border's `Host`): GPU paint,
      same WndProc for input. This is why they lagged -- CPU paint per resize -- and this removes it.
  - **Order:** M3.3a title visual first (simpler), verify; M3.3b buttons window -> DComp, verify.
  - **Spike resolved (2026-12-24):** `ID2D1GdiInteropRenderTarget::GetDC` on both `IDCompositionSurface` and
    `IDCompositionVirtualSurface` (`PREMULTIPLIED` and `IGNORE`) fails with `D2DERR_TARGET_NOT_GDI_COMPATIBLE`
    (`0x8899001A`). Using the clean D2D path instead: DirectWrite `DrawText` directly on the surface's
    `ID2D1DeviceContext` (grayscale AA, ellipsis trimming) + WIC `CreateBitmapFromHICON` -> `ID2D1Bitmap1` for icons.
  - **[x] M3.3a (title visual, 2026-12-24, commit 8e87684):** pure DComp subtree (`root -> [bg, fg]`) under the border
    host (`WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT`, no `SetWindowRgn` so interior title isn't
    clipped). 4×4 GPU-scaled solid `bg` + natural-width virtual `fg` = zero CPU repaint on normal resize. Verified live.
  - **[x] M3.3b (buttons window -> DComp host, 2026-12-25, commit 0cd6d1d):** initial DComp buttons host; live test
    showed two separate visible HWNDs tearing/separating on fast resize.
  - **[x] M3.3c (unified 9-slice single host + zero-IPC fast path + vsync pacer, 2026-12-25):** moved buttons visual
    into `Host`'s single visual tree (full-width `bar_bg`, zero separation/gap) with an invisible 0-VRAM input catcher;
    replaced per-window full-frame border virtual surface (~9 MB/window, per-pixel D2D redraw) with a shared 9-slice
    GPU ring (~4 KB total desktop VRAM, zero `BeginDraw` on resize); eliminated per-resize `WM_GETTITLEBARINFOEX`
    stalls/deadlocks; added `DwmFlush` vsync pacer during `MOVESIZESTART..MOVESIZEEND` (0% idle CPU).
- **M3.4** *(Win 11 only — DEFERRED, see TODO)* `NativeEngine` (`DWMWA_BORDER_COLOR` + caption colours), on build >= 22000.
- **M3.5** Glass effect (GPU blur+tint) as a `config::Effect::Glass` option, Win 10 + 11.
- **M3.6** *(Win 11 only — DEFERRED, see TODO)* true-acrylic path (`DWMWA_SYSTEMBACKDROP_TYPE`), settings toggle gated to Win 11.
- **M3.7** Perf pass + fallback: if DComp device creation fails (no GPU / RDP / policy), fall back to
  the `LayeredEngine`. Measure resize cost; confirm idle still ~0. *(The fallback path already exists in `engine::pick`
  as of M3.2; M3.7 adds the measurement + per-window recovery.)*

## TODO — Windows 11-only, deferred (Windows 10 is the current goal)

- **M3.4 NativeEngine** — `DWMWA_BORDER_COLOR` + `DWMWA_CAPTION_COLOR`/`TEXT_COLOR` on build >= 22000: the DWM draws the
  border, no overlay at all. Free and perfect, but returns `E_INVALIDARG` on Win 10. Build when Win 10 is solid.
- **M3.6 true acrylic** — `DWMWA_SYSTEMBACKDROP_TYPE` (Win 11) for real see-through blur of the windows behind. The
  Win 10 equivalent (`SetWindowCompositionAttribute`) is undocumented and resize-laggy, so Win 10 gets the
  self-contained GPU glass LOOK (M3.5) only, not true acrylic.

## Risks / unknowns to resolve early (M7.2)

- D2D-onto-DComp-surface interop with the `windows` crate 0.62 bindings — spike this first.
- One host window per decorated window vs one global compositor with per-window visuals: start with
  per-window host (simpler z-order), revisit if window count hurts.
- Virtual surfaces vs fixed surfaces for the border (avoid realloc on grow).
- RDP / software rendering: DComp may be unavailable -> the LayeredEngine fallback (M7.7) must exist.
- Elevated run still required for admin windows (unchanged).

## Definition of done

Aggressive resize of any standard window is smooth (no lag, no flicker, no black flash), border +
title + buttons stay glued, idle CPU ~0, `scripts\check.ps1` green, ADR-0001 clean, and a glass
style option renders the liquid-glass look on Win 10. Keep all commits local on branch `border-fx`
(fork `origin` = adamkk03/WinRust) until the user says to push.
