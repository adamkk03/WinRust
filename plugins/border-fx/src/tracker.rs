//! Owns the live HWND -> overlay map and keeps each overlay on its window's visible frame, in the focused or the
//! background colour.
//!
//! All methods run on the single UI thread (the win-event hook and the message loop share it), so no locking is needed.
//! The owning exe of a window is looked up once and cached: a window being dragged fires many location events, and
//! opening its process on each one would be the slowest part of a move.

use crate::config::Config;
use crate::overlay::Overlay;
use crate::{geometry, look, rule, winfacts};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use windows_sys::Win32::Foundation::HWND;

pub struct Tracker {
    cfg: Config,
    win11: bool,
    /// The foreground window: its border has the focused colour.
    foreground: isize,
    overlays: HashMap<isize, Overlay>,
    /// Lower-cased exe name per window, for the exe filters.
    exes: HashMap<isize, String>,
}

impl Tracker {
    pub fn new(cfg: Config) -> Tracker {
        let foreground = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } as isize;
        Tracker { cfg, win11: winrust_common::win11(), foreground, overlays: HashMap::new(), exes: HashMap::new() }
    }

    /// Re-evaluates one window: paints, moves and stacks its overlay, or drops it if the window no longer qualifies.
    pub fn update(&mut self, hwnd: HWND) {
        let key = hwnd as isize;
        if hwnd.is_null() || winfacts::is_own_process(hwnd) {
            self.overlays.remove(&key);
            return;
        }
        let facts = winfacts::read(hwnd);
        if !rule::shell_window(&facts, &self.cfg) {
            self.overlays.remove(&key);
            return;
        }
        let exe = self.exes.entry(key).or_insert_with(|| winfacts::exe_name(hwnd));
        if !self.cfg.exe_allowed(exe) {
            self.overlays.remove(&key);
            return;
        }
        let Some(frame) = geometry::visible_frame(hwnd) else {
            self.overlays.remove(&key);
            return;
        };
        let look = look::look(&self.cfg.border, winfacts::dpi(hwnd), self.win11, key == self.foreground);
        match self.overlays.entry(key) {
            Entry::Occupied(mut o) => o.get_mut().place(hwnd, frame, look),
            Entry::Vacant(v) => {
                if let Some(mut ov) = Overlay::new() {
                    ov.place(hwnd, frame, look);
                    v.insert(ov);
                }
            }
        }
    }

    /// A new foreground window: it and the one before it repaint in their new colour, every other overlay keeps
    /// its pixels and is only re-stacked.
    pub fn focus(&mut self, hwnd: HWND) {
        self.foreground = hwnd as isize;
        let keys: Vec<isize> = self.overlays.keys().copied().collect();
        for k in keys {
            self.update(k as HWND);
        }
        self.update(hwnd);
    }

    /// The z-order changed somewhere: put every overlay back right above its window.
    pub fn restack_all(&self) {
        for (&k, ov) in &self.overlays {
            ov.restack(k as HWND);
        }
    }

    /// Hides the border of a window that was hidden, minimized or cloaked; it comes back on the next event.
    pub fn hide(&mut self, hwnd: HWND) {
        self.overlays.remove(&(hwnd as isize));
    }

    /// Forgets a destroyed window (its handle may be reused by a new one).
    pub fn remove(&mut self, hwnd: HWND) {
        self.overlays.remove(&(hwnd as isize));
        self.exes.remove(&(hwnd as isize));
    }

    /// How many overlays are currently shown (diagnostics; surfaced in a tray/log in a later milestone).
    #[allow(dead_code)]
    pub fn tracked_count(&self) -> usize {
        self.overlays.values().filter(|o| o.is_visible()).count()
    }
}
