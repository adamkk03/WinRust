//! The tray icon: a click opens a menu whose Exit ends border-fx, and every overlay goes with it.
//!
//! The icon lives on a hidden top-level window (not a message-only one: those miss the "TaskbarCreated" broadcast a
//! restarted taskbar, Explorer's or topbar's, sends so that tray icons come back).

use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, MF_SEPARATOR, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, GetCursorPos,
    IDI_APPLICATION, LoadIconW, MF_STRING, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_CONTEXTMENU,
    WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

const WM_TRAY: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;
const CMD_SETTINGS: usize = 1;
const CMD_EXIT: usize = 2;
const TIP: &str = "WinRust BorderFX";

thread_local! {
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The tray icon and its hidden window; dropping it removes the icon.
pub struct Tray {
    hwnd: HWND,
}

impl Tray {
    pub fn create() -> Option<Tray> {
        let class = wide("WinRustBorderFXTray");
        let hwnd = unsafe {
            let hinst = GetModuleHandleW(null());
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst, lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
            RegisterClassW(&wc);
            TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
            let title = wide(TIP);
            CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), title.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), hinst, null())
        };
        if hwnd.is_null() {
            return None;
        }
        add(hwnd);
        Some(Tray { hwnd })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &data(self.hwnd));
            DestroyWindow(self.hwnd);
        }
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = ICON_ID;
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = WM_TRAY;
    d.hIcon = unsafe { LoadIconW(null_mut(), IDI_APPLICATION) };
    for (dst, src) in d.szTip.iter_mut().zip(TIP.encode_utf16()) {
        *dst = src;
    }
    d
}

fn add(hwnd: HWND) {
    unsafe { Shell_NotifyIconW(NIM_ADD, &data(hwnd)) };
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    if msg == WM_TRAY {
        let mouse = (lparam & 0xFFFF) as u32;
        if matches!(mouse, WM_RBUTTONUP | WM_LBUTTONUP | WM_CONTEXTMENU) {
            menu(hwnd);
        }
        return 0;
    }
    if msg != 0 && msg == TASKBAR_CREATED.get() {
        add(hwnd); // the taskbar restarted: put the icon back
        return 0;
    }
    if msg == winrust_common::style::msg() {
        // the WinRust style/colours OR our own settings changed: re-read the settings file and the style, then
        // re-evaluate every window so the change takes effect without a restart.
        winrust_common::style::reload();
        crate::hook::with_tracker(|t| t.reload());
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn menu(hwnd: HWND) {
    let settings = wide(t!("Настройки", "Settings", ja: "設定", pt: "Configurações", zh: "设置", es: "Ajustes", de: "Einstellungen", fr: "Paramètres", tr: "Ayarlar", tw: "設定", uk: "Налаштування"));
    let exit = wide(t!("Выход", "Exit", ja: "終了", pt: "Sair", zh: "退出", es: "Salir", de: "Beenden", fr: "Quitter", tr: "Çıkış", tw: "結束", uk: "Вихід"));
    unsafe {
        let m = CreatePopupMenu();
        AppendMenuW(m, MF_STRING, CMD_SETTINGS, settings.as_ptr());
        AppendMenuW(m, MF_SEPARATOR, 0, null());
        AppendMenuW(m, MF_STRING, CMD_EXIT, exit.as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Without the foreground the menu would not close when the user clicks elsewhere (KB135788).
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
        match cmd as usize {
            CMD_SETTINGS => crate::settings_ui::open(),
            CMD_EXIT => PostQuitMessage(0),
            _ => {}
        }
    }
}
