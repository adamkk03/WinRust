//! DirectWrite text and WIC icon helpers for DirectComposition surfaces.
//!
//! DComp surfaces are not GDI-compatible (`GetDC` returns `D2DERR_TARGET_NOT_GDI_COMPATIBLE`), so title text, button
//! glyphs and window icons are drawn directly onto the `ID2D1DeviceContext` handed back by `BeginDraw`: DirectWrite
//! for text (grayscale AA on premultiplied surfaces, matching `common::dwrite::premultiplied_scope`) and WIC to turn
//! an `HICON` into a premultiplied BGRA `ID2D1Bitmap1`.

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    ID2D1Bitmap1, ID2D1DeviceContext,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom,
};
use windows::Win32::UI::WindowsAndMessaging::HICON as WHICON;
use windows::core::{PCWSTR, w};
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

/// Unpacks `0xAARRGGBB` into a Direct2D colour.
pub fn color(argb: u32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((argb >> shift) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: c(24) }
}

/// Builds a single-line, vertically centred DirectWrite text format at `px` physical pixels (96 DPI context).
pub fn make_format(
    dw: &IDWriteFactory,
    face: &str,
    px: f32,
    h_align: DWRITE_TEXT_ALIGNMENT,
    ellipsis: bool,
) -> Option<IDWriteTextFormat> {
    let px_i = px.round().max(1.0) as i32;
    let face = winrust_common::dwrite::optical_face(face, px_i);
    let face_w: Vec<u16> = face.encode_utf16().chain([0]).collect();
    let fmt = unsafe {
        dw.CreateTextFormat(
            PCWSTR(face_w.as_ptr()),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            px_i as f32,
            w!(""),
        )
    }
    .ok()?;
    let _ = unsafe { fmt.SetTextAlignment(h_align) };
    let _ = unsafe { fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER) };
    let _ = unsafe { fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
    if ellipsis {
        if let Ok(sign) = unsafe { dw.CreateEllipsisTrimmingSign(&fmt) } {
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = unsafe { fmt.SetTrimming(&trim, &sign) };
        }
    }
    Some(fmt)
}

/// Measures the natural single-line width of `s` in pixels under `fmt` (used to size the title surface once so widening
/// the window never triggers a repaint).
pub fn measure_width(dw: &IDWriteFactory, fmt: &IDWriteTextFormat, s: &str) -> f32 {
    if s.is_empty() {
        return 0.0;
    }
    let utf16: Vec<u16> = s.encode_utf16().collect();
    let Ok(layout) = (unsafe { dw.CreateTextLayout(&utf16, fmt, 100_000.0, 100_000.0) }) else {
        return 0.0;
    };
    let mut m = DWRITE_TEXT_METRICS::default();
    if unsafe { layout.GetMetrics(&mut m) }.is_err() {
        return 0.0;
    }
    m.widthIncludingTrailingWhitespace.ceil()
}

/// Draws `s` inside `rect` onto a premultiplied Direct2D context using grayscale antialiasing (no ClearType fringes).
pub fn draw_text(dc: &ID2D1DeviceContext, fmt: &IDWriteTextFormat, s: &str, rect: D2D_RECT_F, argb: u32) -> bool {
    if s.is_empty() || rect.right <= rect.left || rect.bottom <= rect.top {
        return true;
    }
    let utf16: Vec<u16> = s.encode_utf16().collect();
    let Ok(brush) = (unsafe { dc.CreateSolidColorBrush(&color(argb), None) }) else {
        return false;
    };
    let opts = D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
    unsafe {
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.DrawText(&utf16, fmt, &rect, &brush, opts, DWRITE_MEASURING_MODE_NATURAL);
    }
    true
}

/// Converts a Win32 `HICON` (32-bit ARGB or legacy masked icon) into a premultiplied BGRA Direct2D bitmap via WIC.
pub fn icon_bitmap(dc: &ID2D1DeviceContext, wic: &IWICImagingFactory, icon: HICON) -> Option<ID2D1Bitmap1> {
    if icon.is_null() {
        return None;
    }
    unsafe {
        let src = wic.CreateBitmapFromHICON(WHICON(icon)).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(
            &src,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        dc.CreateBitmapFromWicBitmap(&conv, None).ok()
    }
}
