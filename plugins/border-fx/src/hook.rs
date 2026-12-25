//! The system-wide window-event hook that drives the tracker.
//!
//! `SetWinEventHook` (out-of-context, no DLL injection) calls [`win_event`] on this thread's message loop whenever a
//! window is created, shown, hidden, moved/resized, renamed, re-stacked, focused, minimized, cloaked or destroyed. The
//! callback forwards the window to the thread-local [`Tracker`]; no polling, so an idle desktop costs nothing.

use crate::tracker::Tracker;
use std::cell::RefCell;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_REORDER, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART,
    OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};

thread_local! {
    static TRACKER: RefCell<Option<Tracker>> = const { RefCell::new(None) };
}

/// Installs the hooks and holds the live tracker for the duration of the message loop.
pub struct Hooks {
    handles: Vec<HWINEVENTHOOK>,
}

impl Hooks {
    /// Installs the window-event hooks and seeds the thread-local tracker. Must be called on the thread that runs
    /// the message loop.
    pub fn install(tracker: Tracker) -> Hooks {
        TRACKER.with(|t| *t.borrow_mut() = Some(tracker));
        // DESTROY..NAMECHANGE covers destroy, show, hide, reorder, location change and name change. Every hook skips
        // our own process, so our overlays never feed back into the tracker.
        let ranges = [
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_NAMECHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
        ];
        let mut handles = Vec::new();
        for (lo, hi) in ranges {
            let h = unsafe {
                SetWinEventHook(lo, hi, std::ptr::null_mut(), Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS)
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

/// Runs  on the tracker. A call that arrives while the tracker is already busy (a message pumped inside one of its
/// own calls) is dropped rather than re-entering it; the next event catches up.
pub fn with_tracker(f: impl FnOnce(&mut Tracker)) {
    TRACKER.with(|t| {
        if let Ok(mut guard) = t.try_borrow_mut() {
            if let Some(tracker) = guard.as_mut() {
                f(tracker);
            }
        }
    });
}

/// Feeds one already-open window to the tracker at startup (called from the `EnumWindows` seed).
pub fn seed_window(hwnd: HWND) {
    with_tracker(|t| t.update(hwnd));
}

/// The hook callback. Only top-level window objects (`OBJID_WINDOW`, child id 0) matter, except for a re-stack,
/// which Windows reports on the parent of the windows that moved.
extern "system" fn win_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_OBJECT_REORDER {
        with_tracker(|t| t.restack_all());
        return;
    }
    if hwnd.is_null() || id_object != OBJID_WINDOW || id_child != 0 {
        return;
    }
    with_tracker(|t| match event {
        EVENT_OBJECT_DESTROY => t.remove(hwnd),
        EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED | EVENT_SYSTEM_MINIMIZESTART => t.hide(hwnd),
        EVENT_SYSTEM_FOREGROUND => t.focus(hwnd),
        EVENT_SYSTEM_MOVESIZESTART => t.drag_start(hwnd),
        EVENT_SYSTEM_MOVESIZEEND => t.drag_end(hwnd),
        EVENT_OBJECT_LOCATIONCHANGE => t.on_location(hwnd),
        EVENT_OBJECT_NAMECHANGE => t.on_name_change(hwnd),
        _ => t.update(hwnd),
    });
}
