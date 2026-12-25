//! Vsync-locked resize pacer (`DwmFlush`) that runs ONLY while a window is in an active move/size loop
//! (`EVENT_SYSTEM_MOVESIZESTART`..`EVENT_SYSTEM_MOVESIZEEND`).
//!
//! `SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, WINEVENT_OUTOFCONTEXT)` coalesces and arrives a frame late. During an
//! active drag, this pacer wakes once per DWM vblank and posts a coalesced `WM_VSYNC` to our UI thread so the tracker
//! reads the live frame and moves the 9-slice DComp host in lockstep with the display refresh. When no window is being
//! dragged, the worker thread sleeps on a `Condvar` (0.00% CPU).

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, KillTimer, PostMessageW, RegisterClassW, SetTimer,
    WM_APP, WM_TIMER, WNDCLASSW,
};

const WM_VSYNC: u32 = WM_APP + 0x42;
pub const WM_MICA_READY: u32 = WM_APP + 0x43;
const SAMPLE_TIMER_ID: usize = 7;
const ANIM_TIMER_ID: usize = 8;

struct Shared {
    state: Mutex<(bool, bool)>, // (active, stop)
    cv: Condvar,
    pending: AtomicBool,
}

fn class() -> *const u16 {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXVsync".encode_utf16().chain([0]).collect();
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_),
                hInstance: GetModuleHandleW(null()),
                lpszClassName: n.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
        }
        n
    })
    .as_ptr()
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_VSYNC {
        crate::hook::with_tracker(|t| t.tick_drag());
        return 0;
    }
    if msg == WM_MICA_READY {
        crate::hook::with_tracker(|t| t.tick_mica());
        return 0;
    }
    if msg == WM_TIMER && wparam == SAMPLE_TIMER_ID {
        unsafe { KillTimer(hwnd, SAMPLE_TIMER_ID) };
        crate::hook::with_tracker(|t| t.tick_samples());
        return 0;
    }
    if msg == WM_TIMER && wparam == ANIM_TIMER_ID {
        crate::hook::with_tracker(|t| t.tick_anim());
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Drives `Tracker::tick_drag` at exact monitor vblank while a drag/resize is active; 0% CPU when idle.
pub struct VsyncPacer {
    hwnd: HWND,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl VsyncPacer {
    pub fn new() -> VsyncPacer {
        let hwnd = unsafe {
            CreateWindowExW(0, class(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), GetModuleHandleW(null()), null())
        };
        let shared = Arc::new(Shared { state: Mutex::new((false, false)), cv: Condvar::new(), pending: AtomicBool::new(false) });
        let thread = (!hwnd.is_null()).then(|| {
            let s = Arc::clone(&shared);
            let target = hwnd as isize;
            thread::spawn(move || worker(s, target))
        });
        VsyncPacer { hwnd, shared, thread }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Wakes the `DwmFlush` loop for an active drag/resize.
    pub fn start(&self) {
        if let Ok(mut g) = self.shared.state.lock() {
            if !g.0 {
                g.0 = true;
                self.shared.cv.notify_one();
            }
        }
    }

    /// Puts the worker thread back to sleep (0% CPU).
    pub fn stop(&self) {
        if let Ok(mut g) = self.shared.state.lock() {
            g.0 = false;
        }
        self.shared.pending.store(false, Ordering::Release);
    }

    /// Called by `Tracker::tick_drag` at the start of each tick so the next vblank can post again.
    pub fn ack(&self) {
        self.shared.pending.store(false, Ordering::Release);
    }

    /// Arms a one-shot Win32 timer on the UI thread to sample newly-shown/focused custom-chrome apps after their
    /// window animation / CEF first-paint settles (0% CPU once fired).
    pub fn arm_sample(&self, delay_ms: u32) {
        if !self.hwnd.is_null() {
            unsafe { SetTimer(self.hwnd, SAMPLE_TIMER_ID, delay_ms.max(50), None) };
        }
    }

    /// Starts or stops the ~30 fps UI-thread animation timer (used ONLY for `Effect::Pulse` / `Effect::Rainbow`).
    pub fn set_anim(&self, active: bool) {
        if self.hwnd.is_null() { return; }
        unsafe {
            if active { SetTimer(self.hwnd, ANIM_TIMER_ID, 33, None); } else { KillTimer(self.hwnd, ANIM_TIMER_ID); }
        }
    }
}

impl Drop for VsyncPacer {
    fn drop(&mut self) {
        if let Ok(mut g) = self.shared.state.lock() {
            g.0 = false;
            g.1 = true;
            self.shared.cv.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if !self.hwnd.is_null() {
            unsafe { DestroyWindow(self.hwnd) };
        }
    }
}

fn worker(shared: Arc<Shared>, target: isize) {
    loop {
        {
            let Ok(mut g) = shared.state.lock() else { return };
            while !g.0 && !g.1 {
                g = match shared.cv.wait(g) {
                    Ok(g) => g,
                    Err(_) => return,
                };
            }
            if g.1 {
                return;
            }
        }
        // Sleep until the exact DWM compositor vblank (or brief 4ms fallback if DWM composition is unavailable).
        if unsafe { DwmFlush() } != 0 {
            thread::sleep(std::time::Duration::from_millis(4));
        }
        if !shared.pending.swap(true, Ordering::AcqRel) {
            unsafe { PostMessageW(target as HWND, WM_VSYNC, 0, 0) };
        }
    }
}
