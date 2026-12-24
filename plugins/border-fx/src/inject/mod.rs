//! Optional, opt-in per-app DLL injection for in-frame resize glue (M3.8). OFF by default.
//!
//! The overlay engines (DComp, layered) learn a window moved from an asynchronous `SetWinEventHook`, always a frame
//! behind. To be told in the SAME frame the window resizes, code must run inside the app's own resize loop -- a small
//! DLL in the target process that subclasses its window and forwards the new rect. That is this module's job. It is
//! the Windhawk model, so it is strictly gated: off by default, per-app, deny-list first, single-exe test mode, never
//! into a protected process (`protected`), and fully reversible (unsubclass + FreeLibrary on disable/exit).
//!
//! This milestone (M3.8.1) ships only the policy gates in [`crate::config::Config::should_inject`] and the hard
//! protected deny-list in [`protected`]. The injector, the DLL crate (`border-fx-hook`) and the IPC receiver follow in
//! M3.8.2+ (see `project/planning/INJECTION.md`). With injection disabled -- the default -- none of this runs and
//! BorderFX behaves exactly as the overlay-only build.

pub mod protected;
