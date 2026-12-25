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
use windows_sys::Win32::Foundation::HWND;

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

    /// Immediately uninjects any process whose exe is no longer allowed (when toggled off in settings).
    pub fn reconcile(&mut self, allow: impl Fn(&str) -> bool) {
        let drop_pids: Vec<u32> = self
            .injected
            .iter()
            .filter(|(_, inj)| !allow(inj.exe()))
            .map(|(&pid, _)| pid)
            .collect();
        for pid in drop_pids {
            if let Some(inj) = self.injected.remove(&pid) {
                inj.uninject();
            }
        }
    }

    /// Forgets a process that has exited (its handle is dropped, which closes it).
    pub fn forget_dead(&mut self) {
        self.injected.retain(|_, inj| inj.alive());
    }
}

impl Drop for Manager {
    /// Uninject every process on exit, so no app is left with our DLL or subclass.
    fn drop(&mut self) {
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
