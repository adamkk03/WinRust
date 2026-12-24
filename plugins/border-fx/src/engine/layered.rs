//! The original decor engine: per window, up to three click-through layered windows (border ring, title, buttons),
//! each CPU-painted with Direct2D and pushed with `UpdateLayeredWindow`. This is exactly the behaviour BorderFX shipped
//! before the DirectComposition rewrite; it now lives behind [`super::DecorEngine`] so the DComp engine can replace it
//! without the tracker changing. It stays as the fallback when DirectComposition is unavailable (M3.7).

use super::{DecorEngine, DecorInput};
use crate::caption::Caption;
use crate::look;
use crate::overlay::Overlay;
use std::collections::HashMap;
use windows_sys::Win32::Foundation::HWND;

/// The layered windows BorderFX keeps on one window.
#[derive(Default)]
struct Layered {
    border: Option<Overlay>,
    caption: Option<Caption>,
}

/// Keeps the layered decor for every tracked window, keyed by HWND.
pub struct LayeredEngine {
    decor: HashMap<isize, Layered>,
}

impl LayeredEngine {
    pub fn new() -> LayeredEngine {
        LayeredEngine { decor: HashMap::new() }
    }
}

impl DecorEngine for LayeredEngine {
    fn apply(&mut self, input: &DecorInput) {
        let key = input.hwnd as isize;
        let d = self.decor.entry(key).or_default();

        // The border ring, in the resolved look. Dropping the overlay (window no longer wants a ring) destroys it.
        if input.want_border {
            if d.border.is_none() {
                d.border = Overlay::new();
            }
            let look = look::look(&input.border, input.dpi, input.win11, input.focused);
            let placed = d.border.as_mut().map(|ov| ov.place(input.frame, look));
            if placed == Some(false) {
                d.border = None;
            }
        } else {
            d.border = None;
        }

        // The title bar + buttons, only over a standard title bar BorderFX owns.
        match input.geo {
            Some(g) if input.want_caption => {
                if d.caption.is_none() {
                    d.caption = Caption::new(input.hwnd);
                }
                if let Some(c) = d.caption.as_mut() {
                    c.place(input.hwnd, g, input.focused, input.colors, input.scale, input.caption, input.title, input.icon);
                }
            }
            _ => d.caption = None,
        }

        self.stack(input.hwnd);
    }

    fn remove(&mut self, hwnd: HWND) {
        if let Some(d) = self.decor.get_mut(&(hwnd as isize)) {
            d.border = None;
            d.caption = None;
        }
    }

    fn forget(&mut self, hwnd: HWND) {
        self.decor.remove(&(hwnd as isize));
    }

    fn restack(&mut self, hwnd: HWND) {
        self.stack(hwnd);
    }
}

impl LayeredEngine {
    /// Border right above the window, then the title bar above the border, then the buttons above the title.
    fn stack(&mut self, hwnd: HWND) {
        let Some(d) = self.decor.get_mut(&(hwnd as isize)) else { return };
        let mut below = hwnd;
        if let Some(b) = d.border.as_mut() {
            below = b.stack_above(below);
        }
        if let Some(c) = d.caption.as_mut() {
            c.stack_above(below);
        }
    }

    /// Stacks only this window's caption layers above `below`, ignoring any border. Used by the DComp engine, which
    /// draws the border itself and hands its host window as the base to stack the caption on.
    pub fn restack_above(&mut self, hwnd: HWND, below: HWND) {
        if let Some(d) = self.decor.get_mut(&(hwnd as isize)) {
            if let Some(c) = d.caption.as_mut() {
                c.stack_above(below);
            }
        }
    }
}
