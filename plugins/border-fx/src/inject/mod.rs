//! Optional, opt-in per-app DLL injection for in-frame resize glue (M3.8). OFF by default.
//!
//! The overlay engines (DComp, layered) learn a window moved from an asynchronous `SetWinEventHook`, always a frame
//! behind. To be told in the SAME frame the window resizes, code must run inside the app's own resize loop -- a small
//! DLL in the target process that subclasses its window and forwards the new rect. That is this module's job. It is
//! the Windhawk model, so it is strictly gated: off by default, per-app, deny-list first, single-exe test mode, never
//! into a protected process (`protected`), and fully reversible (unsubclass + FreeLibrary on disable/exit).
//!
//! This milestone (M3.8.1) ships only the policy gates in [`crate::config::Config::should_inject`] and the hard
//! protected deny-list in [`protected`]. The injector, the DLL crate (`border-fx-hook`) and the IPC receiver follow in
//! M3.8.2+ (see `project/planning/INJECTION.md`). With injection disabled -- the default -- none of this runs and
//! BorderFX behaves exactly as the overlay-only build.

pub mod injector;
pub mod protected;
pub mod recv;

use std::collections::HashMap;
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsWindow, RegisterWindowMessageW, SMTO_ABORTIFHUNG, SendMessageTimeoutW,
};

fn glass_msg() -> u32 {
    static ID: OnceLock<u32> = OnceLock::new();
    *ID.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXGlass".encode_utf16().chain([0]).collect();
        unsafe { RegisterWindowMessageW(n.as_ptr()) }
    })
}

fn send_glass(hwnd: HWND, cut_y: i32) {
    let msg = glass_msg();
    if msg == 0 || hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 { return; }
    let mut out = 0usize;
    unsafe { SendMessageTimeoutW(hwnd, msg, cut_y.max(0) as usize, 0, SMTO_ABORTIFHUNG, 120, &mut out) };
}

/// The `COPYDATASTRUCT::dwData` tag that marks a frame packet. MUST match `border-fx-hook`'s `ipc::FRAME_TAG`.
pub const FRAME_TAG: usize = 0x4246_7846;

/// The class name of our hidden receiver window. MUST match `border-fx-hook`'s `ipc::RECEIVER_CLASS`.
pub const RECEIVER_CLASS: &str = "WinRustBorderFXRecv";

/// One window's frame as the injected hook sends it. MUST be byte-identical to `border-fx-hook`'s `ipc::FramePacket`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FramePacket {
    pub hwnd: u64,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Keeps track of which processes BorderFX has injected the hook DLL into, so each is injected at most once and all are
/// cleanly uninjected on exit. Keyed by process id.
#[derive(Default)]
pub struct Manager {
    injected: HashMap<u32, injector::Injected>,
    /// Hooked windows whose native title bar strip is currently clipped (`cut_y`) for True Glass.
    glass: HashMap<isize, i32>,
}

impl Manager {
    pub fn new() -> Manager {
        Manager::default()
    }

    /// Ensures the hook DLL is loaded in `hwnd`'s process and hooking its UI thread.
    pub fn ensure(&mut self, hwnd: HWND, exe_lower: &str) -> bool {
        let pid = injector::pid_of(hwnd);
        if pid == 0 {
            return false;
        }
        if let Some(inj) = self.injected.get_mut(&pid) {
            return inj.install_window(hwnd); // process already hooked: hook this window's thread too
        }
        match injector::inject(pid, exe_lower.to_string(), hwnd) {
            Some(inj) => {
                self.injected.insert(pid, inj);
                true
            }
            None => false,
        }
    }

    /// Whether the process of `hwnd` has the hook loaded (so the tracker prefers the injected frames for it).
    pub fn is_hooked(&self, hwnd: HWND) -> bool {
        self.injected.contains_key(&injector::pid_of(hwnd))
    }

    /// Whether at least one process of `exe_lower` currently has the hook loaded.
    pub fn is_exe_hooked(&self, exe_lower: &str) -> bool {
        self.injected.values().any(|i| i.exe() == exe_lower)
    }

    /// Number of currently hooked processes.
    pub fn hooked_count(&self) -> usize {
        self.injected.len()
    }

    /// Syncs injected True Glass on `hwnd` for one frame (clips native bar when `want` + hooked, else restores).
    pub fn sync_glass(&mut self, hwnd: HWND, want: bool, bar_bottom: Option<i32>) -> bool {
        let cut = if want && self.is_hooked(hwnd) {
            bar_bottom.and_then(|bot| {
                let mut wr: windows_sys::Win32::Foundation::RECT = unsafe { std::mem::zeroed() };
                (unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(hwnd, &mut wr) } != 0)
                    .then(|| (bot - wr.top).max(1))
            })
        } else {
            None
        };
        self.set_glass(hwnd, cut);
        cut.is_some()
    }

    /// Enables (`Some(cut_y)`) or restores (`None`) injected True Glass caption clipping on a hooked window.
    pub fn set_glass(&mut self, hwnd: HWND, cut_y: Option<i32>) {
        let key = hwnd as isize;
        match cut_y.filter(|&c| c > 0) {
            Some(c) => {
                if self.glass.get(&key).copied() != Some(c) {
                    send_glass(hwnd, c);
                    self.glass.insert(key, c);
                }
            }
            None => {
                if self.glass.remove(&key).is_some() {
                    send_glass(hwnd, 0);
                }
            }
        }
    }

    /// Immediately restores True Glass on every window (e.g. when toggled off in Settings).
    pub fn clear_all_glass(&mut self) {
        for (h, _) in self.glass.drain() {
            send_glass(h as HWND, 0);
        }
    }

    /// Immediately uninjects any process whose exe is no longer allowed (when toggled off in settings).
    pub fn reconcile(&mut self, allow: impl Fn(&str) -> bool) {
        let drop_pids: Vec<u32> = self
            .injected
            .iter()
            .filter(|(_, inj)| !allow(inj.exe()))
            .map(|(&pid, _)| pid)
            .collect();
        for pid in drop_pids {
            let restore: Vec<isize> = self.glass.keys().copied().filter(|&h| injector::pid_of(h as HWND) == pid).collect();
            for h in restore {
                self.glass.remove(&h);
                send_glass(h as HWND, 0);
            }
            if let Some(inj) = self.injected.remove(&pid) {
                inj.uninject();
            }
        }
    }

    /// Forgets a process that has exited (its handle is dropped, which closes it).
    pub fn forget_dead(&mut self) {
        self.glass.retain(|&h, _| unsafe { IsWindow(h as HWND) } != 0);
        self.injected.retain(|_, inj| inj.alive());
    }
}

impl Drop for Manager {
    /// Restore clipped glass windows and uninject every process on exit so no app is left altered.
    fn drop(&mut self) {
        self.clear_all_glass();
        for (_, inj) in self.injected.drain() {
            inj.uninject();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_packet_layout_matches_the_dll_contract() {
        // hwnd (u64) + 4 x i32 = 24 bytes, repr(C). If this changes, border-fx-hook/src/ipc.rs must change too.
        assert_eq!(std::mem::size_of::<FramePacket>(), 24);
        assert_eq!(std::mem::align_of::<FramePacket>(), 8);
    }
}
