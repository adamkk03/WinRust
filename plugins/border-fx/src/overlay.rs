//! The border layer of one window: a click-through layered window right above it, painted with the ring from `look`.
//! It repaints only when the size or look changes; a move is a plain SetWindowPos, and a window that sits still costs
//! nothing.

use crate::geometry::Rect;
use crate::layer::{self, Layer};
use crate::look::Look;
use crate::paint;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};

fn class() -> &'static [u16] {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFX".encode_utf16().chain([0]).collect();
        layer::register(&n, Some(proc_));
        n
    })
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub struct Overlay {
    layer: Layer,
    /// The look its pixels were painted with; `None` until the first paint.
    look: Option<Look>,
}

impl Overlay {
    pub fn new() -> Option<Overlay> {
        Some(Overlay { layer: Layer::new(class(), WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)?, look: None })
    }

    /// Puts the border around `frame` (the owner's visible frame) with `look`. False if it could not be painted.
    pub fn place(&mut self, frame: Rect, look: Look) -> bool {
        let p = look.pad;
        let r = Rect { left: frame.left - p, top: frame.top - p, right: frame.right + p, bottom: frame.bottom + p };
        let old = self.layer.rect;
        if r.width() != old.width() || r.height() != old.height() || self.look != Some(look) {
            let ok = self.layer.push(r, |dc, _px, w, h| paint::draw(dc as _, w, h, |cv| {
                cv.clear(0);
                cv.ring(w as f32, h as f32, &look)
            }));
            self.look = ok.then_some(look);
            return ok;
        }
        self.layer.move_to(r);
        true
    }

    /// Stacks the border right above `below`; returns its window, for the next layer to stack on.
    pub fn stack_above(&mut self, below: HWND) -> HWND {
        self.layer.stack_above(below);
        self.layer.hwnd
    }

    pub fn is_visible(&self) -> bool {
        self.layer.visible
    }
}
