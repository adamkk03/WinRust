//! The caption buttons BorderFX draws over an app's own: inset, rounded hover and press like Windows 11, and a click
//! sends the app the same WM_SYSCOMMAND its own button would. The layer covers exactly the app's button area, so the
//! app's buttons are hidden and the click lands where the user expects.
//!
//! The window procedure keeps its own state in a thread-local map (not the tracker's): it also runs inside our own
//! SetWindowPos calls, while the tracker is busy.

use crate::capgeo::Geo;
use crate::layer::{self, Layer};
use crate::theme::Colors;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, MA_NOACTIVATE, PostMessageW, SC_CLOSE, SC_MAXIMIZE,
    SC_MINIMIZE, SC_RESTORE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SYSCOMMAND,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const WM_MOUSELEAVE: u32 = 0x02A3;

#[derive(Clone, Copy)]
pub(crate) struct State {
    pub(crate) owner: HWND,
    pub(crate) geo: Geo,
    pub(crate) focused: bool,
    pub(crate) colors: Colors,
    pub(crate) scale: f32,
    pub(crate) zoomed: bool,
    pub(crate) disabled: [bool; 3],
    pub(crate) style: crate::config::ButtonStyle,
    pub(crate) layout: crate::config::ButtonLayout,
    pub(crate) metrics: crate::config::ButtonMetrics,
    pub(crate) mac_color: crate::config::MacColor,
    pub(crate) mac_colored: bool,
    pub(crate) mac_always: bool,
    pub(crate) catcher_dx: i32,
    pub(crate) hot: Option<usize>,
    pub(crate) pressed: bool,
    pub(crate) tracking: bool,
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

    #[allow(clippy::too_many_arguments)]
    pub fn place(
        &mut self,
        owner: HWND,
        geo: Geo,
        focused: bool,
        colors: Colors,
        scale: f32,
        zoomed: bool,
        disabled: [bool; 3],
        cap: crate::config::Caption,
    ) {
        let (s, changed) = sync_state(self.layer.hwnd, owner, geo, focused, colors, scale, zoomed, disabled, cap, 0);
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
        remove_state(self.layer.hwnd);
    }
}

/// Syncs the thread-local button state for `hwnd` from the latest tracker update, returning `(state, needs_repaint)`.
/// Takes cached `zoomed` and `disabled` flags so resize never sends a blocking `WM_GETTITLEBARINFOEX` to the app.
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_state(
    hwnd: HWND,
    owner: HWND,
    geo: Geo,
    focused: bool,
    colors: Colors,
    scale: f32,
    zoomed: bool,
    disabled: [bool; 3],
    cap: crate::config::Caption,
    catcher_dx: i32,
) -> (State, bool) {
    let key = hwnd as isize;
    let (style, layout, metrics, mac_color, mac_colored, mac_always) =
        (cap.button_style, cap.button_layout, cap.button_metrics, cap.mac_color, cap.mac_colored_buttons, cap.mac_always_colored);
    STATES.with_borrow_mut(|m| {
        let old = m.get(&key).copied();
        let mut s = old.unwrap_or(State {
            owner, geo, focused, colors, scale, zoomed, disabled, style, layout, metrics,
            mac_color, mac_colored, mac_always, catcher_dx, hot: None, pressed: false, tracking: false,
        });
        let looks_same = old.is_some_and(|o| {
            o.geo.buttons.width() == geo.buttons.width()
                && o.geo.buttons.height() == geo.buttons.height()
                && o.focused == focused
                && o.colors == colors
                && o.zoomed == zoomed
                && o.disabled == disabled
                && o.style == style
                && o.layout == layout
                && o.metrics == metrics
                && o.mac_color == mac_color
                && o.mac_colored == mac_colored
                && o.mac_always == mac_always
        });
        (s.owner, s.geo, s.focused, s.colors, s.scale, s.zoomed, s.disabled, s.style, s.layout, s.metrics, s.mac_color, s.mac_colored, s.mac_always, s.catcher_dx) =
            (owner, geo, focused, colors, scale, zoomed, disabled, style, layout, metrics, mac_color, mac_colored, mac_always, catcher_dx);
        m.insert(key, s);
        (s, !looks_same)
    })
}

/// Fast-path geometry-only update for a resize: keeps the visual state untouched and only moves `s.geo`.
pub(crate) fn update_geo(hwnd: HWND, geo: Geo) {
    STATES.with_borrow_mut(|m| {
        if let Some(s) = m.get_mut(&(hwnd as isize)) {
            s.geo = geo;
        }
    });
}

/// Removes a button window's hover/press state on drop.
pub(crate) fn remove_state(hwnd: HWND) {
    STATES.with_borrow_mut(|m| m.remove(&(hwnd as isize)));
}

fn push(layer: &mut Layer, s: &State) {
    let s = *s;
    layer.push(s.geo.buttons, |dc, px, w, h| crate::buttons_paint::paint(dc, px, w, h, &s));
}

/// Repaints from the window procedure (hover, press), at the place the tracker last put the layer.
fn repaint(hwnd: HWND, s: &State) {
    layer::push_to(hwnd, s.geo.buttons, |dc, px, w, h| crate::buttons_paint::paint(dc, px, w, h, s));
}

impl State {
    pub(crate) fn slots(&self) -> impl Iterator<Item = Option<(i32, i32)>> + '_ {
        self.geo.slots.iter().copied()
    }

    pub(crate) fn btn_layout(&self) -> crate::btngeo::BtnLayout {
        let (w, h) = (self.geo.buttons.width() as f32, self.geo.buttons.height() as f32);
        crate::btngeo::compute(self.geo.slots, w, h, self.scale, self.zoomed, self.layout, self.metrics)
    }

    pub(crate) fn hit(&self, catcher_x: i32, y: i32) -> Option<usize> {
        let bl = self.btn_layout();
        crate::btngeo::hit_at(&bl, self.layout, self.zoomed, self.geo.buttons.height() as f32, self.scale, catcher_x + self.catcher_dx, y)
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
    handle_msg(hwnd, msg, wparam, lparam, |s| repaint(hwnd, s))
}

/// Shared hover/press/click window procedure for both the layered and DirectComposition button windows; `on_repaint`
/// pushes the updated visuals through whichever backend owns `hwnd`.
pub(crate) fn handle_msg(
    hwnd: HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
    mut on_repaint: impl FnMut(&State),
) -> isize {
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
                let hot = s.hit(x, y);
                let changed = hot != s.hot;
                s.hot = hot;
                changed
            });
            if let Some(s) = s {
                on_repaint(&s);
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
                on_repaint(&s);
            }
            return 0;
        }
        WM_LBUTTONDOWN => {
            unsafe { SetCapture(hwnd) };
            if let Some(s) = edit(&mut |s| {
                s.hot = s.hit(x, y);
                s.pressed = s.hot.is_some();
                true
            }) {
                on_repaint(&s);
            }
            return 0;
        }
        WM_LBUTTONUP => {
            unsafe { ReleaseCapture() };
            let mut act = None;
            if let Some(s) = edit(&mut |s| {
                let here = s.hit(x, y);
                if s.pressed && here.is_some() && here == s.hot && !s.disabled[here.unwrap_or(0)] {
                    act = here;
                }
                s.pressed = false;
                s.hot = here;
                true
            }) {
                on_repaint(&s);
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
