//! Injects `border-fx-hook.dll` into a target app via a thread-scoped `WH_CALLWNDPROC` hook, and removes it cleanly.
//!
//! `SetWindowsHookExW(WH_CALLWNDPROCRET, call_wnd_proc, hook_dll, target_thread_id)` is the right mechanism: Windows
//! maps the DLL into the target process and calls the hook proc ON THE WINDOW'S OWN THREAD after each message it
//! processes. That is where reading the resize is valid and in step with the app's repaint. (The earlier
//! `CreateRemoteThread` + `SetWindowSubclass` approach failed because a remote thread is not the window's UI thread,
//! so the subclass never installed. The pre-processing `WH_CALLWNDPROC` worked but made the border LEAD the window, so
//! we use the RET variant to resync.)
//!
//! border-fx loads the hook DLL into ITSELF once (to get the module handle and the hook proc address), then installs
//! one hook per target UI thread. `UnhookWindowsHookEx` on exit removes it and lets Windows unload the DLL from the
//! target. If `SetWindowsHookExW` fails (an elevated/UIPI-protected thread a non-elevated BorderFX cannot hook) the
//! window simply keeps the overlay path.

use std::sync::OnceLock;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HHOOK, HOOKPROC, SetWindowsHookExW, UnhookWindowsHookEx, GetWindowThreadProcessId, WH_CALLWNDPROCRET,
};

/// The DLL file name border-fx injects, expected next to border-fx.exe.
const DLL_NAME: &str = "border_fx_hook.dll";

/// The process id that owns `hwnd`, or 0.
pub fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// The UI thread id that owns `hwnd`, or 0.
fn tid_of(hwnd: HWND) -> u32 {
    unsafe { GetWindowThreadProcessId(hwnd, std::ptr::null_mut()) }
}

/// The hook DLL loaded into border-fx itself: its module handle and the `call_wnd_proc` address, both needed by
/// `SetWindowsHookExW`. Loaded once, lazily.
struct Dll {
    hmod: isize,
    proc: HOOKPROC,
}

fn dll() -> Option<&'static Dll> {
    static DLL: OnceLock<Option<Dll>> = OnceLock::new();
    DLL.get_or_init(|| {
        let mut exe = std::env::current_exe().ok()?;
        exe.set_file_name(DLL_NAME);
        if !exe.exists() {
            return None;
        }
        let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
        let hmod = unsafe { LoadLibraryW(wide.as_ptr()) };
        if hmod.is_null() {
            return None;
        }
        let p = unsafe { GetProcAddress(hmod, c"call_wnd_proc".as_ptr() as *const u8) }?;
        // SAFETY: call_wnd_proc has the HOOKPROC signature (extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT).
        let proc: HOOKPROC = Some(unsafe { std::mem::transmute(p) });
        Some(Dll { hmod: hmod as isize, proc })
    })
    .as_ref()
}

/// Whether `border_fx_hook.dll` is present next to `border-fx.exe` and exports `call_wnd_proc`.
pub fn dll_available() -> bool {
    dll().is_some()
}

/// One injected process: its exe name (lower-cased) and the hooks installed on its UI threads, by thread id.
pub struct Injected {
    pid: u32,
    exe: String,
    hooks: std::collections::HashMap<u32, isize>,
}

/// Starts hooking `hwnd`'s process (its UI thread). `None` if the hook DLL is missing or the first hook fails.
pub fn inject(pid: u32, exe: String, hwnd: HWND) -> Option<Injected> {
    dll()?; // the DLL must be loadable
    let mut inj = Injected { pid, exe, hooks: std::collections::HashMap::new() };
    if inj.install_window(hwnd) { Some(inj) } else { None }
}

impl Injected {
    pub fn exe(&self) -> &str {
        &self.exe
    }
    /// Installs a `WH_CALLWNDPROC` hook on the UI thread that owns `hwnd` (once per thread). Returns whether a hook is
    /// in place for that thread.
    pub fn install_window(&mut self, hwnd: HWND) -> bool {
        let tid = tid_of(hwnd);
        if tid == 0 {
            return false;
        }
        if self.hooks.contains_key(&tid) {
            return true; // already hooked this thread (one hook covers all its windows)
        }
        let Some(d) = dll() else { return false };
        let h: HHOOK = unsafe { SetWindowsHookExW(WH_CALLWNDPROCRET, d.proc, d.hmod as _, tid) };
        if h.is_null() {
            return false; // elevated / protected thread we cannot hook: caller falls back to the overlay
        }
        self.hooks.insert(tid, h as isize);
        true
    }

    /// Whether the process is still alive (any hook remains; a dead process's threads are gone and we reap on destroy).
    pub fn alive(&self) -> bool {
        !self.hooks.is_empty() && crate::inject::injector::process_alive(self.pid)
    }

    /// Removes every hook, so the host returns exactly to how it was and Windows unloads the DLL.
    pub fn uninject(self) {
        for (_, h) in self.hooks {
            unsafe { UnhookWindowsHookEx(h as HHOOK) };
        }
    }
}

/// Whether process `pid` is still running (via a limited-rights open).
pub fn process_alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return false;
    }
    let mut code = 0u32;
    let alive = unsafe { GetExitCodeProcess(h, &mut code) != 0 && code == 259 };
    unsafe { CloseHandle(h) };
    alive
}

use std::os::windows::ffi::OsStrExt;
