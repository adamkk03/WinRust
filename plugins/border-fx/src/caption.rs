//! BorderFX's own title bar, drawn over an app's standard one in the WinRust style.
//!
//! Two layers per window: the title (icon + text) is click-through, so dragging, double-clicking and the right-click
//! menu still reach the app's real title bar; the caption buttons are a normal (non-activating) window that draws inset
//! Windows 11-like buttons, tracks hover itself and sends the app WM_SYSCOMMAND on a click.

use crate::capgeo::Geo;
use crate::geometry::Rect;
use crate::layer::{self, Layer};
use crate::theme::Colors;
use crate::{buttons, paint};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, HDC, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DefWindowProcW, DrawIconEx, HICON,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

fn class() -> &'static [u16] {
    static NAME: OnceLock<Vec<u16>> = OnceLock::new();
    NAME.get_or_init(|| {
        let n: Vec<u16> = "WinRustBorderFXTitle".encode_utf16().chain([0]).collect();
        layer::register(&n, Some(proc_));
        n
    })
}

extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// What the title layer was last painted with; a repaint happens only when this changes.
#[derive(Clone, PartialEq, Debug)]
struct Painted {
    w: i32,
    h: i32,
    text: String,
    icon: isize,
    focused: bool,
    colors: Colors,
    scale: u32,
}

pub struct Caption {
    title: Layer,
    buttons: buttons::Buttons,
    painted: Option<Painted>,
    /// Cached content width: (text, scale*100, has_icon) -> icon+text width in px, so a resize does not re-measure.
    measured: Option<((String, u32, bool), i32)>,
}

/// A GDI font of `px` pixels in `face`.
pub fn font(face: &str, px: i32, weight: i32) -> windows_sys::Win32::Graphics::Gdi::HFONT {
    let w: Vec<u16> = face.encode_utf16().chain([0]).collect();
    unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, w.as_ptr()) } // DEFAULT_CHARSET, CLEARTYPE_QUALITY
}

/// Draws `text` with DirectWrite (common/src/dwrite) in `face` at `px`, colour 0xRRGGBB, into `r`, on a layered
/// (premultiplied-alpha) surface: the caption and button bars, blended by UpdateLayeredWindow.
pub fn text(dc: HDC, s: &str, r: RECT, face: &str, px: i32, rgb: u32, flags: u32) {
    draw(dc, s, r, face, px, rgb, flags, true);
}

/// `text` for an opaque surface (the settings window, blitted straight to the window): ordinary ClearType, no
/// premultiplied alpha. On an opaque blit the premultiplied path would darken antialiased edges and thin glyphs.
pub fn text_opaque(dc: HDC, s: &str, r: RECT, face: &str, px: i32, rgb: u32, flags: u32) {
    draw(dc, s, r, face, px, rgb, flags, false);
}

fn draw(dc: HDC, s: &str, r: RECT, face: &str, px: i32, rgb: u32, flags: u32, premultiplied: bool) {
    let f = font(face, px, 400);
    unsafe {
        let _g = winrust_common::dwrite::premultiplied_scope(premultiplied);
        let old = SelectObject(dc, f);
        winrust_common::dwrite::draw_text(dc, s, r, crate::theme::colorref_of(rgb), flags | DT_NOPREFIX);
        SelectObject(dc, old);
        DeleteObject(f);
    }
}

/// Every pixel opaque: GDI and ClearType text leave the alpha byte undefined, and both layers are solid.
pub fn opaque(px: &mut [u32]) {
    for p in px {
        *p |= 0xFF00_0000;
    }
}

impl Caption {
    pub fn new(owner: HWND) -> Option<Caption> {
        let title = Layer::new(class(), WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)?;
        Some(Caption { title, buttons: buttons::Buttons::new(owner)?, painted: None, measured: None })
    }

    /// Puts the title bar on `geo` in the current look.
    ///
    /// The title layer is only as wide as its content (icon + text), left-anchored, NOT the whole bar width. The gap
    /// to the buttons shows the window's own (dark) title bar underneath, already the right colour. So growing the
    /// window wider never changes the title layer -- no repaint on a horizontal resize, which is what made the top
    /// lag. It repaints only when the height, text, colour, focus or icon change.
    #[allow(clippy::too_many_arguments)]
    pub fn place(&mut self, owner: HWND, geo: Geo, focused: bool, colors: Colors, scale: f32, cap: crate::config::Caption, text: &str, icon: HICON) {
        let bar = geo.title();
        let avail = bar.width();
        let content = self.content_width(text, scale, !icon.is_null(), avail);
        let r = Rect { right: bar.left + content, ..bar };
        let want = Painted { w: content, h: r.height(), text: text.to_string(), icon: icon as isize, focused, colors, scale: (scale * 100.0) as u32 };
        if self.painted.as_ref() != Some(&want) {
            let ok = self.title.push(r, |dc, px, w, h| paint_title(dc, px, w, h, &want, scale, icon));
            self.painted = ok.then_some(want);
        } else {
            self.title.move_to(r);
        }
        self.buttons.place(owner, geo, focused, colors, scale, cap);
    }

    /// The width the icon + title text need, capped at `avail`. Measured once per (text, scale, icon) and cached, so a
    /// resize does not re-measure.
    fn content_width(&mut self, text: &str, scale: f32, has_icon: bool, avail: i32) -> i32 {
        let key = (text.to_string(), (scale * 100.0) as u32, has_icon);
        if self.measured.as_ref().map(|(k, _)| k) != Some(&key) {
            let sc = |v: f32| (v * scale).round() as i32;
            let pad = sc(10.0) + if has_icon { sc(16.0) + sc(8.0) } else { 0 } + sc(8.0);
            let tw = unsafe {
                let screen = windows_sys::Win32::Graphics::Gdi::GetDC(std::ptr::null_mut());
                let f = font(winrust_common::style::ui_face(), sc(12.0), 400);
                let old = windows_sys::Win32::Graphics::Gdi::SelectObject(screen, f);
                let (w, _) = winrust_common::dwrite::measure_text(screen, text, 4000, DT_SINGLELINE);
                windows_sys::Win32::Graphics::Gdi::SelectObject(screen, old);
                windows_sys::Win32::Graphics::Gdi::DeleteObject(f);
                windows_sys::Win32::Graphics::Gdi::ReleaseDC(std::ptr::null_mut(), screen);
                w
            };
            self.measured = Some((key, pad + tw));
        }
        self.measured.as_ref().unwrap().1.min(avail).max(1)
    }

    /// Stacks the title right above `below` and the buttons above the title; returns the top layer.
    pub fn stack_above(&mut self, below: HWND) -> HWND {
        self.title.stack_above(below);
        self.buttons.stack_above(self.title.hwnd)
    }
}

fn paint_title(dc: HDC, px: &mut [u32], w: i32, h: i32, p: &Painted, scale: f32, icon: HICON) -> bool {
    let c = p.colors;
    if !paint::draw(dc as _, w, h, |cv| {
        cv.clear(0xFF00_0000 | c.bg);
        Some(())
    }) {
        return false;
    }
    let sc = |v: f32| (v * scale).round() as i32;
    let mut x = sc(10.0);
    if !icon.is_null() {
        let size = sc(16.0);
        unsafe { DrawIconEx(dc, x, (h - size) / 2, icon, size, size, 0, std::ptr::null_mut(), DI_NORMAL) };
        x += size + sc(8.0);
    }
    let color = if p.focused { c.text } else { c.dim };
    let r = RECT { left: x, top: 0, right: w - sc(8.0), bottom: h };
    text(dc, &p.text, r, winrust_common::style::ui_face(), sc(12.0), color, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    opaque(px);
    true
}
