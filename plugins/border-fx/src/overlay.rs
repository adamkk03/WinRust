//! One borderless, click-through, layered overlay window per tracked app window.
//!
//! The overlay is `WS_POPUP` with `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`: it never
//! takes focus, never appears in Alt+Tab, and all mouse input falls through to the app underneath. It sits right above
//! its window in the z-order, so other windows cover it as they cover the window itself. Its pixels come from
//! `paint` (Direct2D) through UpdateLayeredWindow, and only when the size, focus or look changed: a move is a
//! plain SetWindowPos, and a window that sits still costs nothing.

use crate::geometry::Rect;
use crate::look::Look;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOP, RegisterClassW, SW_HIDE,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ShowWindow, ULW_ALPHA,
    UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

fn class_name() -> &'static [u16] {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| "WinRustBorderFX".encode_utf16().chain([0]).collect())
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    // The pixels come from UpdateLayeredWindow; nothing to paint here.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn ensure_class() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: class_name().as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    });
}

/// A live overlay bound to one app window.
pub struct Overlay {
    hwnd: HWND,
    /// Where the overlay is now (the frame grown by the look's pad), screen px.
    rect: Rect,
    /// The look its pixels were painted with; `None` until the first paint.
    look: Option<Look>,
    visible: bool,
}

impl Overlay {
    /// Creates a hidden overlay. It is painted, shown and stacked by [`Overlay::place`].
    pub fn new() -> Option<Overlay> {
        ensure_class();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                class_name().as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        (!hwnd.is_null()).then_some(Overlay { hwnd, rect: Rect::default(), look: None, visible: false })
    }

    /// Puts the border around `frame` (the owner's visible frame) with `look`, right above `owner` in the z-order.
    pub fn place(&mut self, owner: HWND, frame: Rect, look: Look) {
        let p = look.pad;
        let r = Rect { left: frame.left - p, top: frame.top - p, right: frame.right + p, bottom: frame.bottom + p };
        if r.is_empty() {
            self.hide();
            return;
        }
        let resized = r.width() != self.rect.width() || r.height() != self.rect.height();
        if resized || self.look != Some(look) {
            if !self.push(r, &look) {
                self.hide();
                return;
            }
            self.look = Some(look);
        } else if r != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
        }
        self.rect = r;
        // Showing a hidden window lifts it to the top of the z-order, so it is shown in the same call that stacks it.
        let show = !self.visible;
        self.stack(owner, show);
        self.visible = true;
    }

    /// Moves the overlay right above `owner` in the z-order, if it is not there already.
    pub fn restack(&self, owner: HWND) {
        if self.visible {
            self.stack(owner, false);
        }
    }

    fn stack(&self, owner: HWND, show: bool) {
        unsafe {
            let prev = GetWindow(owner, GW_HWNDPREV);
            if prev == self.hwnd && !show {
                return;
            }
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { 0 };
            if prev == self.hwnd {
                flags |= SWP_NOZORDER; // already right above its window: only show it
            }
            let after = if prev.is_null() { HWND_TOP } else { prev };
            SetWindowPos(self.hwnd, after, 0, 0, 0, 0, flags);
        }
    }

    /// Paints the ring into a fresh DIB and hands it, with the new position and size, to UpdateLayeredWindow.
    fn push(&self, r: Rect, look: &Look) -> bool {
        let (w, h) = (r.width(), r.height());
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut ok = false;
            if !bmp.is_null() {
                let old = SelectObject(dc, bmp);
                if crate::paint::paint(dc, w, h, look) {
                    let blend = BLENDFUNCTION {
                        BlendOp: AC_SRC_OVER as u8,
                        BlendFlags: 0,
                        SourceConstantAlpha: 255,
                        AlphaFormat: AC_SRC_ALPHA as u8,
                    };
                    let (dst, size, src) = (POINT { x: r.left, y: r.top }, SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
                    ok = UpdateLayeredWindow(self.hwnd, screen, &dst, &size, dc, &src, 0, &blend, ULW_ALPHA) != 0;
                }
                SelectObject(dc, old);
                DeleteObject(bmp);
            }
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
            ok
        }
    }

    /// Hides the overlay without destroying it.
    pub fn hide(&mut self) {
        if self.visible {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}
