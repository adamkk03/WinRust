//! The DirectComposition decor engine (Windows 10 target): one unified click-through `Host` per window holding the
//! 9-slice border ring, full-width title bar, and caption buttons inside a single visual tree, committed atomically in
//! one `Commit()`. Zero `UpdateLayeredWindow`, zero per-resize `BeginDraw`, and ~4 KB shared border VRAM.

mod bar_paint;
mod buttons;
mod buttons_paint;
mod device;
mod glass_strip;
mod ring;
mod ring_paint;
mod text;
mod title;
mod window;

use super::{DecorEngine, DecorInput};
use crate::capgeo::Geo;
use crate::geometry::Rect;
use crate::look;
use device::Devices;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use window::Host;
use windows_sys::Win32::Foundation::HWND;

pub struct DCompEngine {
    dev: Devices,
    /// One unified DComp host per decorated window (border + title + buttons all in one visual tree).
    hosts: HashMap<isize, Host>,
}

impl DCompEngine {
    /// Builds the engine, or `None` if DirectComposition is unavailable on this machine.
    pub fn create() -> Option<DCompEngine> {
        Some(DCompEngine { dev: Devices::create()?, hosts: HashMap::new() })
    }
}

impl DecorEngine for DCompEngine {
    fn apply(&mut self, input: &DecorInput) {
        let key = input.hwnd as isize;
        let cap_geo = input.geo.filter(|_| input.want_caption);

        if input.want_border || cap_geo.is_some() {
            if let Entry::Vacant(e) = self.hosts.entry(key) {
                if let Some(h) = Host::new(&self.dev) {
                    e.insert(h);
                }
            }
            if let Some(h) = self.hosts.get_mut(&key) {
                let need_look = input.want_border || (cap_geo.is_some() && input.caption.style_titlebar);
                let resolved = need_look.then(|| {
                    look::look_with(&input.border, input.dpi, input.win11, input.focused, input.colors.bg, input.anim_phase)
                });
                let border = resolved.filter(|_| input.want_border);
                let title_look = resolved.filter(|_| input.caption.style_titlebar);
                let _ = h.place(&mut self.dev, input, border, title_look, cap_geo);
            }
        } else {
            self.hosts.remove(&key);
        }

        // One atomic commit flushes border, title bar, and caption buttons together.
        self.dev.commit();
        self.restack(input.hwnd);
    }

    fn fast_move(&mut self, hwnd: HWND, frame: Rect, geo: Option<Geo>) -> bool {
        let Some(h) = self.hosts.get_mut(&(hwnd as isize)) else {
            return false;
        };
        if !h.fast_move(frame, geo) {
            return false;
        }
        self.dev.commit();
        true
    }

    fn remove(&mut self, hwnd: HWND) {
        self.hosts.remove(&(hwnd as isize));
        self.dev.commit();
    }

    fn forget(&mut self, hwnd: HWND) {
        self.hosts.remove(&(hwnd as isize));
        self.dev.commit();
    }

    fn restack(&mut self, hwnd: HWND) {
        if let Some(h) = self.hosts.get_mut(&(hwnd as isize)) {
            h.stack_above(hwnd);
        }
    }

    fn update_mica(&mut self, frame: &crate::mica::MicaFrame) -> bool {
        let rebound = self.dev.upload_mica(frame);
        self.dev.commit();
        rebound
    }
}
