# BorderFX — the resize-smoothness problem and the architecture options

Written 2026-12-24 after M3.2 shipped and resize was still "slightly better but not fixed". The user asked whether
hooking into `dwm.exe` (Windhawk-style) is a safe option. Short answer: no, and it would not fix this. The real
limiting factor and every honest option are below.

## The actual limiting factor

We learn a window moved/resized from `SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, WINEVENT_OUTOFCONTEXT)`. Out-of-
context events are **queued and delivered asynchronously** to our message loop, always a frame or more AFTER the
window has already moved, and they coalesce under a fast drag. So our overlay is structurally always reacting a frame
late. No overlay-painting tweak closes that gap, because the gap is in *when we are told*, not in how we draw.

## Does hooking dwm.exe help? No.

- `dwm.exe` is a **protected system process**. Injecting a DLL into it (what Windhawk does to app processes) means
  defeating or running above that protection: unsafe, non-reversible, and exactly what anti-cheat / Defender flag.
- It breaks WinRust's core contract: "changes nothing in Windows, fully reversible, no injection, anti-cheat safe".
- It would not even fix the lag. The lag is our overlay being told late, not DWM compositing slowly. DWM already
  composites our visual perfectly; the border is late because our *geometry update* is late.
- The projects that DO look perfect during resize (Windhawk border mods) inject into the **target app** and subclass
  its `WndProc`, so they handle `WM_WINDOWPOSCHANGING/CHANGED` **synchronously inside the app's own resize loop** and
  move the border in the same frame. That is per-app injection, not a dwm hook.

## The options, ranked for the Windows-10 / no-injection goal

| # | Approach | Glued on resize? | Injection? | Win 10? | Notes |
|---|----------|------------------|-----------|---------|-------|
| A | `DWMWA_BORDER_COLOR` (DWM draws it) | perfect | none | **no** | Win 11 >= 22000 only; `E_INVALIDARG` on Win 10. Deferred M3.4. |
| B | Inject + subclass the app's WndProc | perfect | **yes** | yes | The Windhawk model. Breaks the no-injection contract; fights UIPI on elevated apps. Rejected unless the user opts in. |
| C | Child DComp visual, host never moves | much tighter | none | yes | Border is a visual under one static full-desktop host; a move is `SetOffsetX/Y` + clip + `Commit` — a pure compositor update, no `SetWindowPos` round-trip per event. Removes the biggest remaining jitter source. **Chosen next step.** |
| D | In-context WinEvent hook (sync events) | tighter | **yes** (needs an injectable DLL) | yes | Slides back toward injection; rejected for the same reason as B. |
| E | Poll the rect on a vsync-aligned timer during the move/size loop | tighter | none | yes | Catches the frames between coalesced events; pairs with C. Only armed between `EVENT_SYSTEM_MOVESIZESTART/END` so idle stays ~0. |

## Decision

Stay no-injection (A and B/D rejected for Win 10 / contract reasons). Do **C now** (child visual, static host), and
**E** as a follow-up (a short vsync-aligned poll armed only during an active move/size loop). If the user later accepts
injection for perfection, B is the path — behind an explicit opt-in, per-app, never into dwm.

## What "C" changes

- One host window per monitor (or one covering the virtual desktop), created once, `WS_EX_NOREDIRECTIONBITMAP |
  TRANSPARENT | NOACTIVATE | TOOLWINDOW`, never moved.
- Each decorated window is a child `IDCompositionVisual` under that host's root, positioned with `SetOffsetX/Y` and a
  rounded-rect clip for the ring. A window move/resize = set offset + clip + `Commit()`. No per-event `SetWindowPos`.
- Click-through: the host's window region is the union of all current ring shapes (recut when the set changes), so the
  interiors are holes. Or: keep per-window hosts but stop moving them every event (hybrid).
- Z-order against the app windows is the open problem with a single host (a static topmost host sits above everything,
  which is wrong when another app is on top of a decorated one). This is why M3.2 used per-window hosts. Resolve by
  keeping per-window hosts for stacking but driving their *content* position via the visual, OR by restacking the one
  host per foreground change. Spike during implementation.
