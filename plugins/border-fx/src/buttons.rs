//! The caption buttons BorderFX draws over an app's own: inset, rounded hover and press like Windows 11, and a click
//! sends the app the same WM_SYSCOMMAND its own button would. The layer covers exactly the app's button area, so the
//! app's buttons are hidden and the click lands where the user expects.
//!
//! The window procedure keeps its own state in a thread-local map (not the tracker's): it also runs inside our own
//! SetWindowPos calls, while the tracker is busy.

use crate::capgeo::Geo;
use crate::caption::{opaque, text};
use crate::layer::{self, Layer};
use crate::paint::{self, Box2};
use crate::theme::{self, Colors};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{DT_CENTER, DT_SINGLELINE, DT_VCENTER, HDC};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, IsZoomed, MA_NOACTIVATE, PostMessageW, SC_CLOSE, SC_MAXIMIZE,
    SC_MINIMIZE, SC_RESTORE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SYSCOMMAND,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const WM_MOUSELEAVE: u32 = 0x02A3;
const GLYPH_FACE: &str = "Segoe MDL2 Assets";
const MINIMIZE: &str = "\u{E921}";
const MAXIMIZE: &str = "\u{E922}";
const RESTORE: &str = "\u{E923}";
const CLOSE: &str = "\u{E8BB}";

#[derive(Clone, Copy)]
struct State {
    owner: HWND,
    geo: Geo,
    focused: bool,
    colors: Colors,
    scale: f32,
    zoomed: bool,
    disabled: [bool; 3],
    hot: Option<usize>,
    pressed: bool,
    tracking: bool,
}

thread_local! {
    static STATES: RefCell<HashMap<isize, State>> = RefCell::new(HashMap::new());
}

fn class() -> &'static [u16] {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXButtons".encode_utf16().chain([0]).collect();
        layer::register(&n, Some(proc_));
        n
    })
}

pub struct Buttons {
    layer: Layer,
}

impl Buttons {
    pub fn new(owner: HWND) -> Option<Buttons> {
        let layer = Layer::new(class(), WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)?;
        let _ = owner;
        Some(Buttons { layer })
    }

    pub fn place(&mut self, owner: HWND, geo: Geo, focused: bool, colors: Colors, scale: f32) {
        let key = self.layer.hwnd as isize;
        let zoomed = unsafe { IsZoomed(owner) } != 0;
        let disabled = crate::chrome::disabled(owner);
        let (s, changed) = STATES.with_borrow_mut(|m| {
            let old = m.get(&key).copied();
            let mut s = old.unwrap_or(State { owner, geo, focused, colors, scale, zoomed, disabled, hot: None, pressed: false, tracking: false });
            let looks_same = old.is_some_and(|o| {
                o.geo.buttons.width() == geo.buttons.width() && o.geo.buttons.height() == geo.buttons.height() && o.focused == focused && o.colors == colors && o.zoomed == zoomed && o.disabled == disabled
            });
            (s.owner, s.geo, s.focused, s.colors, s.scale, s.zoomed, s.disabled) = (owner, geo, focused, colors, scale, zoomed, disabled);
            m.insert(key, s);
            (s, !looks_same)
        });
        if changed {
            push(&mut self.layer, &s);
        } else {
            self.layer.move_to(geo.buttons);
        }
    }

    pub fn stack_above(&mut self, below: HWND) -> HWND {
        self.layer.stack_above(below);
        self.layer.hwnd
    }
}

impl Drop for Buttons {
    fn drop(&mut self) {
        STATES.with_borrow_mut(|m| m.remove(&(self.layer.hwnd as isize)));
    }
}

fn push(layer: &mut Layer, s: &State) {
    let s = *s;
    layer.push(s.geo.buttons, |dc, px, w, h| paint_buttons(dc, px, w, h, &s));
}

/// Repaints from the window procedure (hover, press), at the place the tracker last put the layer.
fn repaint(hwnd: HWND, s: &State) {
    layer::push_to(hwnd, s.geo.buttons, |dc, px, w, h| paint_buttons(dc, px, w, h, s));
}

fn paint_buttons(dc: HDC, px: &mut [u32], w: i32, h: i32, s: &State) -> bool {
    let c = s.colors;
    let sc = |v: f32| v * s.scale;
    let inset = sc(4.0).max(2.0);
    let drawn = paint::draw(dc as _, w, h, |cv| {
        cv.clear(0xFF00_0000 | c.bg);
        for (i, slot) in s.slots().enumerate() {
            let Some((x0, x1)) = slot else { continue };
            let hot = s.hot == Some(i) && !s.disabled[i];
            let fill = match (i, hot, s.pressed) {
                (2, true, true) => Some(theme::CLOSE_PRESSED),
                (2, true, false) => Some(theme::CLOSE_HOT),
                (_, true, true) => Some(c.pressed),
                (_, true, false) => Some(c.hover),
                _ => None,
            };
            if let Some(f) = fill {
                let pill = Box2 { l: x0 as f32 + inset, t: inset, r: x1 as f32 - inset, b: h as f32 - inset };
                cv.fill_round(pill, sc(5.0), 0xFF00_0000 | f)?;
            }
        }
        Some(())
    });
    if !drawn {
        return false;
    }
    for (i, slot) in s.slots().enumerate() {
        let Some((x0, x1)) = slot else { continue };
        let glyph = match i {
            0 => MINIMIZE,
            1 if s.zoomed => RESTORE,
            1 => MAXIMIZE,
            _ => CLOSE,
        };
        let color = if s.disabled[i] {
            theme::mix(c.bg, c.dim, 0.5)
        } else if i == 2 && s.hot == Some(2) {
            0xFFFFFF
        } else if s.focused {
            c.text
        } else {
            c.dim
        };
        let r = RECT { left: x0, top: 0, right: x1, bottom: h };
        text(dc, glyph, r, GLYPH_FACE, sc(10.0).round() as i32, color, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
    opaque(px);
    true
}

impl State {
    fn slots(&self) -> impl Iterator<Item = Option<(i32, i32)>> + '_ {
        self.geo.slots.iter().copied()
    }
}

/// The command the app's own button would send.
fn command(s: &State, i: usize) {
    let sc = match i {
        0 => SC_MINIMIZE,
        1 if s.zoomed => SC_RESTORE,
        1 => SC_MAXIMIZE,
        _ => SC_CLOSE,
    };
    unsafe { PostMessageW(s.owner, WM_SYSCOMMAND, sc as usize, 0) };
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = (lparam >> 16 & 0xFFFF) as i16 as i32;
    let key = hwnd as isize;
    let edit = |f: &mut dyn FnMut(&mut State) -> bool| -> Option<State> {
        STATES.with_borrow_mut(|m| m.get_mut(&key).and_then(|s| f(s).then_some(*s)))
    };
    match msg {
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => {
            let s = edit(&mut |s| {
                if !s.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                    unsafe { TrackMouseEvent(&mut t) };
                    s.tracking = true;
                }
                let hot = if y >= 0 && y < s.geo.buttons.height() { s.geo.slot_at(x) } else { None };
                let changed = hot != s.hot;
                s.hot = hot;
                changed
            });
            if let Some(s) = s {
                repaint(hwnd, &s);
            }
            return 0;
        }
        WM_MOUSELEAVE => {
            if let Some(s) = edit(&mut |s| {
                s.tracking = false;
                let changed = s.hot.is_some() && !s.pressed;
                if !s.pressed {
                    s.hot = None;
                }
                changed
            }) {
                repaint(hwnd, &s);
            }
            return 0;
        }
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            if let Some(s) = edit(&mut |s| {
                s.hot = s.geo.slot_at(x);
                s.pressed = s.hot.is_some();
                true
            }) {
                repaint(hwnd, &s);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            unsafe { ReleaseCapture() };
            let mut act = None;
            if let Some(s) = edit(&mut |s| {
                let here = if y >= 0 && y < s.geo.buttons.height() { s.geo.slot_at(x) } else { None };
                if s.pressed && here.is_some() && here == s.hot && !s.disabled[here.unwrap_or(0)] {
                    act = here;
                }
                s.pressed = false;
                s.hot = here;
                true
            }) {
                repaint(hwnd, &s);
                if let Some(i) = act {
                    command(&s, i);
                }
            }
            return 0;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
