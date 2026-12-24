//! The system-wide window-event hook that drives the tracker.
//!
//! `SetWinEventHook` (out-of-context, no DLL injection) calls [`win_event`] on this thread's
//! message loop whenever a window is shown, hidden, moved/resized, focused, minimized or destroyed.
//! The callback forwards the window to the thread-local [`Tracker`]; no polling, so an idle desktop
//! costs nothing.

use crate::tracker::Tracker;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS,
};

thread_local! {
    static TRACKER: RefCell<Option<Tracker>> = const { RefCell::new(None) };
}

/// Installs the hooks and holds the live tracker for the duration of the message loop.
pub struct Hooks {
    handles: Vec<HWINEVENTHOOK>,
}

impl Hooks {
    /// Installs the window-event hooks and seeds the thread-local tracker. Must be called on the
    /// thread that runs the message loop.
    pub fn install(tracker: Tracker) -> Hooks {
        TRACKER.with(|t| *t.borrow_mut() = Some(tracker));
        // One hook spanning the show..locationchange range, one for the minimize range; both skip our
        // own process so our overlays never feed back into the tracker.
        let ranges = [
            (EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        let mut handles = Vec::new();
        for (lo, hi) in ranges {
            let h = unsafe {
                SetWinEventHook(
                    lo,
                    hi,
                    std::ptr::null_mut(),
                    Some(win_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                )
            };
            if !h.is_null() {
                handles.push(h);
            }
        }
        Hooks { handles }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        for h in self.handles.drain(..) {
            unsafe { UnhookWinEvent(h) };
        }
        TRACKER.with(|t| *t.borrow_mut() = None);
    }
}

/// Feeds one already-open window to the tracker at startup (called from the `EnumWindows` seed).
pub fn seed_window(hwnd: HWND) {
    TRACKER.with(|t| {
        if let Some(tracker) = t.borrow_mut().as_mut() {
            tracker.update(hwnd);
        }
    });
}

/// The hook callback. Only top-level window objects (`OBJID_WINDOW`, child id 0) matter.
extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.is_null() || id_object != OBJID_WINDOW as i32 || id_child != 0 {
        return;
    }
    TRACKER.with(|t| {
        if let Some(tracker) = t.borrow_mut().as_mut() {
            match event {
                EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE | EVENT_SYSTEM_MINIMIZESTART => tracker.remove(hwnd),
                _ => tracker.update(hwnd),
            }
        }
    });
}
