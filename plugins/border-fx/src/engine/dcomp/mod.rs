//! The DirectComposition decor engine (Windows 10 target): the border ring is a GPU visual the DWM composites, so a
//! resize is a cheap move + `Commit()` with no per-event CPU repaint. This is milestone M3.2 -- border only; the title
//! bar and caption buttons are still drawn by the layered engine until M3.3 moves them into the visual tree too.
//!
//! The shared devices are created once. If that fails (no GPU, remote desktop, a policy block) the whole engine fails
//! to build and the picker uses the layered engine instead (M3.7 fallback). A per-window GPU failure drops that
//! window's host and leaves it borderless rather than crashing.

mod device;
mod ring;
mod window;

use super::layered::LayeredEngine;
use super::{DecorEngine, DecorInput};
use crate::look;
use device::Devices;
use std::collections::HashMap;
use window::Host;
use windows_sys::Win32::Foundation::HWND;

pub struct DCompEngine {
    dev: Devices,
    /// The border host per window (the DComp part).
    hosts: HashMap<isize, Host>,
    /// Title bar + buttons still ride on the layered engine, told never to draw a border.
    captions: LayeredEngine,
}

impl DCompEngine {
    /// Builds the engine, or `None` if DirectComposition is unavailable on this machine.
    pub fn create() -> Option<DCompEngine> {
        Some(DCompEngine { dev: Devices::create()?, hosts: HashMap::new(), captions: LayeredEngine::new() })
    }
}

impl DecorEngine for DCompEngine {
    fn apply(&mut self, input: &DecorInput) {
        let key = input.hwnd as isize;

        // The border ring as a composed visual.
        if input.want_border {
            if !self.hosts.contains_key(&key) {
                if let Some(h) = Host::new(&self.dev) {
                    self.hosts.insert(key, h);
                }
            }
            if let Some(h) = self.hosts.get_mut(&key) {
                let l = look::look(&input.border, input.dpi, input.win11, input.focused);
                // A failed GPU step is usually transient under a fast resize (a surface/draw that lost a race). Keep
                // the host and retry on the next event instead of destroying it -- destroying it was why the border
                // sometimes vanished mid-drag and never came back. place() leaves its state unchanged on a miss, so
                // the next event re-renders at the current size.
                let _ = h.place(&self.dev, input.frame, l);
            }
        } else {
            self.hosts.remove(&key);
        }

        // The title bar + buttons through the layered engine, with the border suppressed.
        let mut cap = DecorInput { want_border: false, ..copy_input(input) };
        cap.title = input.title;
        self.captions.apply(&cap);

        // One commit flushes every visual change made this update.
        self.dev.commit();

        self.restack(input.hwnd);
    }

    fn remove(&mut self, hwnd: HWND) {
        self.hosts.remove(&(hwnd as isize));
        self.captions.remove(hwnd);
        self.dev.commit();
    }

    fn forget(&mut self, hwnd: HWND) {
        self.hosts.remove(&(hwnd as isize));
        self.captions.forget(hwnd);
        self.dev.commit();
    }

    fn restack(&mut self, hwnd: HWND) {
        // Border host right above the window, then the caption layers above the host.
        let mut below = hwnd;
        if let Some(h) = self.hosts.get_mut(&(hwnd as isize)) {
            h.stack_above(below);
            below = h.hwnd();
        }
        self.captions.restack_above(hwnd, below);
    }
}

/// A shallow copy of a `DecorInput` for the caption sub-engine (same lifetime as the original borrow).
fn copy_input<'a>(i: &DecorInput<'a>) -> DecorInput<'a> {
    DecorInput {
        hwnd: i.hwnd,
        frame: i.frame,
        scale: i.scale,
        dpi: i.dpi,
        focused: i.focused,
        win11: i.win11,
        border: i.border,
        want_border: i.want_border,
        caption: i.caption,
        geo: i.geo,
        want_caption: i.want_caption,
        title: i.title,
        icon: i.icon,
        colors: i.colors,
    }
}
