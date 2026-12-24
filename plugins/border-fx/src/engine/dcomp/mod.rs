//! The DirectComposition decor engine (Windows 10 target): the border ring and the click-through title bar are GPU
//! visuals under one per-window host that the DWM composites atomically in a single `Commit()`. Caption buttons still
//! use the layered window until M3.3b converts their window to a DComp host too.
//!
//! The shared devices are created once. If that fails (no GPU, remote desktop, a policy block) the whole engine fails
//! to build and the picker uses the layered engine instead (M3.7 fallback). A transient per-window GPU failure keeps
//! the host and retries on the next event rather than dropping it mid-drag.

mod device;
mod ring;
mod text;
mod title;
mod window;

use super::{DecorEngine, DecorInput};
use crate::buttons::Buttons;
use crate::look;
use device::Devices;
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use title::TitleSpec;
use window::Host;
use windows_sys::Win32::Foundation::HWND;

pub struct DCompEngine {
    dev: Devices,
    /// The click-through DComp host per window (border ring + title bar visuals).
    hosts: HashMap<isize, Host>,
    /// Caption buttons stay on their own interactive window (converted to a DComp host in M3.3b).
    buttons: HashMap<isize, Buttons>,
}

impl DCompEngine {
    /// Builds the engine, or `None` if DirectComposition is unavailable on this machine.
    pub fn create() -> Option<DCompEngine> {
        Some(DCompEngine { dev: Devices::create()?, hosts: HashMap::new(), buttons: HashMap::new() })
    }
}

impl DecorEngine for DCompEngine {
    fn apply(&mut self, input: &DecorInput) {
        let key = input.hwnd as isize;
        let cap_geo = input.geo.filter(|_| input.want_caption);

        // Border ring + click-through title bar share one DComp host per window.
        if input.want_border || cap_geo.is_some() {
            if let Entry::Vacant(e) = self.hosts.entry(key) {
                if let Some(h) = Host::new(&self.dev) {
                    e.insert(h);
                }
            }
            if let Some(h) = self.hosts.get_mut(&key) {
                let border = input.want_border.then(|| look::look(&input.border, input.dpi, input.win11, input.focused));
                let title = cap_geo.map(|g| TitleSpec {
                    rect: g.title(),
                    text: input.title,
                    icon: input.icon,
                    focused: input.focused,
                    colors: input.colors,
                    scale: input.scale,
                });
                let _ = h.place(&self.dev, input.frame, border, title);
            }
        } else {
            self.hosts.remove(&key);
        }

        // Interactive caption buttons (layered until M3.3b).
        match cap_geo {
            Some(g) => {
                if let Entry::Vacant(e) = self.buttons.entry(key) {
                    if let Some(b) = Buttons::new(input.hwnd) {
                        e.insert(b);
                    }
                }
                if let Some(b) = self.buttons.get_mut(&key) {
                    b.place(input.hwnd, g, input.focused, input.colors, input.scale, input.caption);
                }
            }
            None => {
                self.buttons.remove(&key);
            }
        }

        // One commit flushes every visual change made this update.
        self.dev.commit();

        self.restack(input.hwnd);
    }

    fn remove(&mut self, hwnd: HWND) {
        let key = hwnd as isize;
        self.hosts.remove(&key);
        self.buttons.remove(&key);
        self.dev.commit();
    }

    fn forget(&mut self, hwnd: HWND) {
        let key = hwnd as isize;
        self.hosts.remove(&key);
        self.buttons.remove(&key);
        self.dev.commit();
    }

    fn restack(&mut self, hwnd: HWND) {
        // DComp host (border + title) right above the window, then the caption buttons above the host.
        let key = hwnd as isize;
        let mut below = hwnd;
        if let Some(h) = self.hosts.get_mut(&key) {
            h.stack_above(below);
            below = h.hwnd();
        }
        if let Some(b) = self.buttons.get_mut(&key) {
            b.stack_above(below);
        }
    }
}
