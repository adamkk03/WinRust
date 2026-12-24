//! A borderless layered window whose pixels come from a 32-bit premultiplied DIB through UpdateLayeredWindow.
//! The border-and-title-bar layer and the caption buttons layer are both built on it.

use crate::geometry::Rect;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint, BitBlt,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, GdiFlush, GetDC, HDC,
    PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GW_HWNDPREV, GetWindow, HWND_TOP, IDC_ARROW, LoadCursorW, RegisterClassW, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WNDPROC,
    WS_EX_LAYERED, WS_POPUP,
};

/// Registers a window class once per name (a second RegisterClassW of the same name just fails, harmlessly).
pub fn register(name: &[u16], proc: WNDPROC) {
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }
}

/// A reusable off-screen 32-bit top-down DIB and its memory DC. Grown (never shrunk) so a fast resize reuses one
/// allocation instead of creating and freeing a window-sized bitmap on every event -- the main per-resize cost.
struct Backbuffer {
    dc: HDC,
    bmp: windows_sys::Win32::Graphics::Gdi::HBITMAP,
    bits: *mut u32,
    cap_w: i32,
    cap_h: i32,
}

impl Backbuffer {
    fn new() -> Backbuffer {
        Backbuffer { dc: null_mut(), bmp: null_mut(), bits: null_mut(), cap_w: 0, cap_h: 0 }
    }

    /// Ensures the DIB is EXACTLY `w` x `h`. UpdateLayeredWindow reads the surface at the window's size, so the DIB
    /// width must equal `w` (a wider buffer would shear the image). We reuse the memory DC across sizes (cheap) and
    /// recreate only the bitmap when the size changes.
    fn ensure(&mut self, w: i32, h: i32) -> bool {
        if w == self.cap_w && h == self.cap_h && !self.bmp.is_null() {
            return true;
        }
        let (nw, nh) = (w, h);
        unsafe {
            if self.dc.is_null() {
                let screen = GetDC(null_mut());
                self.dc = CreateCompatibleDC(screen);
                ReleaseDC(null_mut(), screen);
            }
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = nw;
            bi.bmiHeader.biHeight = -nh;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bmp = CreateDIBSection(self.dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                return false;
            }
            SelectObject(self.dc, bmp);
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            self.bmp = bmp;
            self.bits = bits as *mut u32;
            self.cap_w = nw;
            self.cap_h = nh;
        }
        true
    }
}

impl Drop for Backbuffer {
    fn drop(&mut self) {
        unsafe {
            if !self.bmp.is_null() {
                DeleteObject(self.bmp);
            }
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
        }
    }
}

pub struct Layer {
    pub hwnd: HWND,
    /// Where the layer is now, screen px.
    pub rect: Rect,
    pub visible: bool,
    buf: Backbuffer,
}

impl Layer {
    /// A hidden layered popup of a registered class; `ex` is added to `WS_EX_LAYERED`.
    pub fn new(class: &[u16], ex: u32) -> Option<Layer> {
        let hwnd = unsafe {
            CreateWindowExW(WS_EX_LAYERED | ex, class.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), GetModuleHandleW(null()), null())
        };
        (!hwnd.is_null()).then_some(Layer { hwnd, rect: Rect::default(), visible: false, buf: Backbuffer::new() })
    }

    /// Paints `r` with `paint(dc, pixels, w, h)` into the reusable back-buffer (DC kept across sizes; bitmap recreated
    /// only when the size changes) and puts it on screen at `r`. False if painting failed.
    pub fn push(&mut self, r: Rect, paint: impl FnOnce(HDC, &mut [u32], i32, i32) -> bool) -> bool {
        let (w, h) = (r.width(), r.height());
        if w <= 0 || h <= 0 || !self.buf.ensure(w, h) {
            return false;
        }
        let ok = unsafe {
            let px = std::slice::from_raw_parts_mut(self.buf.bits, (w * h) as usize);
            if !paint(self.buf.dc, px, w, h) {
                false
            } else {
                GdiFlush();
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let (dst, size, src) = (POINT { x: r.left, y: r.top }, SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
                let screen = GetDC(null_mut());
                let r = UpdateLayeredWindow(self.hwnd, screen, &dst, &size, self.buf.dc, &src, 0, &blend, ULW_ALPHA) != 0;
                ReleaseDC(null_mut(), screen);
                r
            }
        };
        if ok {
            self.rect = r;
        }
        ok
    }
}

/// Paints a normal (non-layered) window's WM_PAINT: `paint` draws into an off-screen 32-bit DIB, which is then blitted
/// to the window. Used by the settings window.
pub fn paint_window(hwnd: HWND, w: i32, h: i32, paint: impl FnOnce(HDC, &mut [u32], i32, i32) -> bool) {
    if w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let wdc = BeginPaint(hwnd, &mut ps);
        let dc = CreateCompatibleDC(wdc);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bmp.is_null() && !bits.is_null() {
            let old = SelectObject(dc, bmp);
            let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
            if paint(dc, px, w, h) {
                GdiFlush();
                BitBlt(wdc, 0, 0, w, h, dc, 0, 0, SRCCOPY);
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
}

/// [`Layer::push`] for a layer known only by its window (a window procedure repainting itself).
pub fn push_to(hwnd: HWND, r: Rect, paint: impl FnOnce(HDC, &mut [u32], i32, i32) -> bool) -> bool {
    let (w, h) = (r.width(), r.height());
    if w <= 0 || h <= 0 {
        return false;
    }
    {
        let mut ok = false;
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
            if !bmp.is_null() && !bits.is_null() {
                let old = SelectObject(dc, bmp);
                let px = std::slice::from_raw_parts_mut(bits as *mut u32, (w * h) as usize);
                if paint(dc, px, w, h) {
                    GdiFlush();
                    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                    let (dst, size, src) = (POINT { x: r.left, y: r.top }, SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
                    ok = UpdateLayeredWindow(hwnd, screen, &dst, &size, dc, &src, 0, &blend, ULW_ALPHA) != 0;
                }
                SelectObject(dc, old);
            }
            if !bmp.is_null() {
                DeleteObject(bmp);
            }
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
        }
        ok
    }
}

impl Layer {
    /// Moves the layer to `r` (same size), keeping its pixels.
    pub fn move_to(&mut self, r: Rect) {
        if r != self.rect {
            unsafe { SetWindowPos(self.hwnd, null_mut(), r.left, r.top, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE) };
            self.rect = r;
        }
    }

    /// Puts the layer right above `below` in the z-order (showing it in the same call: showing a hidden window on its
    /// own lifts it to the top of the z-order).
    pub fn stack_above(&mut self, below: HWND) {
        unsafe {
            let prev = GetWindow(below, GW_HWNDPREV);
            if prev == self.hwnd && self.visible {
                return;
            }
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            if prev == self.hwnd {
                flags |= SWP_NOZORDER;
            }
            SetWindowPos(self.hwnd, if prev.is_null() { HWND_TOP } else { prev }, 0, 0, 0, 0, flags);
        }
        self.visible = true;
    }

}

impl Drop for Layer {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}
