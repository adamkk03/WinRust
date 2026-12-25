//! The decor engine: the rendering layer behind BorderFX, chosen at runtime from the OS build.
//!
//! The border ring, the title bar and the caption buttons are drawn by an engine that implements [`DecorEngine`].
//! Everything else (the window rule, the DPI and frame reads, the title-bar geometry, the DWM native-title-bar tweak,
//! the colours) lives in the tracker and is handed to the engine as a plain [`DecorInput`]. Swapping the engine does
//! not touch any of that.
//!
//! Tiers (see `project/planning/DCOMP-REWRITE.md`, milestone M3):
//! - [`layered::LayeredEngine`] -- the original path: three click-through layered windows per decorated window, each
//!   painted on the CPU with Direct2D and pushed with `UpdateLayeredWindow`. Works everywhere; the resize is laggy.
//! - `dcomp::DCompEngine` (M3.2) -- a DirectComposition visual tree the DWM composites; a resize is a `Commit()`, no
//!   per-event CPU paint. The Windows 10 answer and the base for the glass look.
//!
//! Win 11-only tiers (`NativeEngine` via `DWMWA_BORDER_COLOR`, true acrylic via `DWMWA_SYSTEMBACKDROP_TYPE`) are a TODO:
//! the current goal is Windows 10. See the plan's M3.4 / M3.6.

pub mod dcomp;
pub mod layered;

use crate::capgeo::Geo;
use crate::config::{Border, Caption};
use crate::geometry::Rect;
use crate::theme::Colors;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

/// Everything an engine needs to put decor on one window for one update. Pure data: the tracker reads the Win32 facts
/// and the config, the engine only renders and stacks.
pub struct DecorInput<'a> {
    /// The window being decorated.
    pub hwnd: HWND,
    /// Its visible frame, screen px.
    pub frame: Rect,
    /// Monitor DPI / 96.
    pub scale: f32,
    /// Monitor DPI (0 = unknown), for the ring arithmetic.
    pub dpi: u32,
    /// Whether this is the foreground window (picks the focused colours).
    pub focused: bool,
    /// Whether the window is currently maximized (switches maximize/restore glyph).
    pub zoomed: bool,
    /// Running on Windows 11 (build >= 22000).
    pub win11: bool,
    /// The border look (colours already resolved from the style when `follow_style`).
    pub border: Border,
    /// Whether a border ring should show at all (master switch + rule).
    pub want_border: bool,
    /// The caption settings.
    pub caption: Caption,
    /// The standard title bar's geometry, when the window has one BorderFX should own (`None` = leave it alone).
    pub geo: Option<Geo>,
    /// Which of minimize, maximize, close are greyed out (cached once per DPI — never re-queried on resize).
    pub disabled: [bool; 3],
    /// Whether this window's caption may be driven (not an admin/UIPI-blocked window, not Win 11).
    pub want_caption: bool,
    /// The window's title text.
    pub title: &'a str,
    /// The window's small icon (may be null).
    pub icon: HICON,
    /// The WinRust palette.
    pub colors: Colors,
    /// Animation phase in `0.0..1.0` for `Effect::Pulse` / `Effect::Rainbow` (0.0 for static effects).
    pub anim_phase: f32,
    /// True when this window's native caption strip is clipped by `border-fx-hook` for real-time DWM True Glass.
    pub true_glass: bool,
}

/// Renders and keeps BorderFX's decor on windows. One engine instance serves every window; it holds the per-window
/// render state keyed by HWND. All calls are on the single UI thread.
pub trait DecorEngine {
    /// Puts (or updates) the decor on `input.hwnd`: the border ring and, where asked, the title bar and buttons.
    fn apply(&mut self, input: &DecorInput);
    /// Geometry-only fast path for move/resize: updates positions/transforms and commits without re-querying or
    /// repainting unchanged surfaces. Returns `false` if this window needs a full `apply()`.
    fn fast_move(&mut self, _hwnd: HWND, _frame: Rect, _geo: Option<Geo>) -> bool {
        false
    }
    /// Takes the decor off a window that no longer qualifies (hidden, minimized, cloaked, filtered). The window may
    /// come back on a later `apply`, so keep whatever is cheap to keep.
    fn remove(&mut self, hwnd: HWND);
    /// Forgets a destroyed window entirely (its handle may be reused).
    fn forget(&mut self, hwnd: HWND);
    /// Re-stacks one window's decor right above it (the z-order changed).
    fn restack(&mut self, hwnd: HWND);
    /// Uploads a new blurred live/static wallpaper frame into the shared GPU Mica surface. Returns `true` if existing
    /// windows need a full `apply` to bind the new surface handle/bounds.
    fn update_mica(&mut self, _frame: &crate::mica::MicaFrame) -> bool {
        false
    }
}

/// Picks the engine for this OS. The DirectComposition engine is the Windows 10 goal (a GPU-composed border that
/// resizes without a CPU repaint); if its device cannot be created (no GPU, remote desktop, a policy block) the
/// layered engine is the fallback (M3.7). A Windows 11-native engine (`DWMWA_BORDER_COLOR`) is a later milestone
/// (M3.4); until then Windows 11 also uses the DComp/layered path.
pub fn pick(_win11: bool) -> Box<dyn DecorEngine> {
    match dcomp::DCompEngine::create() {
        Some(e) => Box::new(e),
        None => Box::new(layered::LayeredEngine::new()),
    }
}
