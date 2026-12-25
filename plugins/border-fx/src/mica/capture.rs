//! Win32 live-wallpaper & static-wallpaper capture into a downscaled virtual-screen BGRA buffer.

use super::{MicaBounds, MicaFrame, box_blur};
use std::ptr::{null, null_mut};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::core::PCWSTR;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLOR_DESKTOP, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetSysColor, HALFTONE, HBITMAP, HDC, SRCCOPY, SelectObject, SetStretchBltMode, StretchBlt,
};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetSystemMetrics, GetWindowRect,
    IsWindowVisible, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

const PW_RENDERFULLCONTENT: u32 = 2;
const BLUR_RADIUS: usize = 5;

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Finds a live wallpaper host or child window behind desktop icons (WinRust `rs-wallpaper`, Wallpaper Engine, Lively).
fn find_live_wallpaper() -> Option<HWND> {
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), null());
        // Case 1: WinRust `rust-explorer` desktop / Win11 24H2 — visible WorkerW child of Progman (or non-icon child).
        if !progman.is_null() {
            let worker = FindWindowExW(progman, null_mut(), wide("WorkerW").as_ptr(), null());
            if !worker.is_null() && IsWindowVisible(worker) != 0 {
                if let Some(child) = first_visible_non_icon_child(worker) { return Some(child); }
                return Some(worker);
            }
            if let Some(child) = first_visible_non_icon_child(progman) { return Some(child); }
        }
        // Case 2: Classic Explorer — top-level WorkerW sibling right after the WorkerW that holds SHELLDLL_DefView.
        unsafe extern "system" fn find_classic(w: HWND, out: LPARAM) -> i32 {
            unsafe {
                if FindWindowExW(w, null_mut(), wide("SHELLDLL_DefView").as_ptr(), null()).is_null() { return 1; }
                let next = FindWindowExW(null_mut(), w, wide("WorkerW").as_ptr(), null());
                if !next.is_null() && IsWindowVisible(next) != 0 { *(out as *mut HWND) = next; }
                0
            }
        }
        let mut classic: HWND = null_mut();
        EnumWindows(Some(find_classic), &mut classic as *mut _ as LPARAM);
        if !classic.is_null() {
            if let Some(child) = first_visible_non_icon_child(classic) { return Some(child); }
        }
        None
    }
}

fn first_visible_non_icon_child(parent: HWND) -> Option<HWND> {
    unsafe extern "system" fn walk(h: HWND, out: LPARAM) -> i32 {
        unsafe {
            if IsWindowVisible(h) == 0 { return 1; }
            let c = class_of(h);
            if matches!(c.as_str(), "SHELLDLL_DefView" | "SysListView32" | "SysHeader32" | "WorkerW") { return 1; }
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(h, &mut r) != 0 && (r.right - r.left) >= 200 && (r.bottom - r.top) >= 200 {
                *(out as *mut HWND) = h;
                return 0;
            }
            1
        }
    }
    let mut found: HWND = null_mut();
    unsafe { EnumChildWindows(parent, Some(walk), &mut found as *mut _ as LPARAM) };
    (!found.is_null()).then_some(found)
}

/// Captures live wallpaper (if present), else static desktop wallpaper via WIC, else `COLOR_DESKTOP`, then blurs it.
pub(super) fn capture_frame(wic: Option<&IWICImagingFactory>) -> Option<MicaFrame> {
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    };
    let (mw, mh) = ((vw / 8).clamp(120, 320), (vh / 8).clamp(80, 200));
    let bounds = MicaBounds { vx, vy, vw, vh, mw, mh };

    let (mut px, live) = if let Some(wp) = find_live_wallpaper().and_then(|h| capture_hwnd(h, bounds)) {
        (wp, true)
    } else if let Some(st) = wic.and_then(|f| capture_static(f, mw as u32, mh as u32)) {
        (st, false)
    } else {
        let c = unsafe { GetSysColor(COLOR_DESKTOP) };
        let argb = 0xFF00_0000 | ((c & 0xFF) << 16) | (c & 0xFF00) | ((c >> 16) & 0xFF);
        (vec![argb; (mw * mh) as usize], false)
    };

    box_blur(&mut px, mw as usize, mh as usize, BLUR_RADIUS);
    Some(MicaFrame { bounds, px, live })
}

fn capture_hwnd(hwnd: HWND, b: MicaBounds) -> Option<Vec<u32>> {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) == 0 { return None; }
        let (ww, wh) = (r.right - r.left, r.bottom - r.top);
        if ww <= 0 || wh <= 0 { return None; }

        let (src_dc, src_bmp, _) = make_dib(ww, wh)?;
        let ok = PrintWindow(hwnd, src_dc, PW_RENDERFULLCONTENT) != 0;
        let out = if ok {
            make_dib(b.mw, b.mh).and_then(|(dst_dc, dst_bmp, dst_bits)| {
                SetStretchBltMode(dst_dc, HALFTONE);
                let dx = ((r.left - b.vx) as i64 * b.mw as i64 / b.vw as i64) as i32;
                let dy = ((r.top - b.vy) as i64 * b.mh as i64 / b.vh as i64) as i32;
                let dw = ((ww as i64 * b.mw as i64 + b.vw as i64 / 2) / b.vw as i64).max(1) as i32;
                let dh = ((wh as i64 * b.mh as i64 + b.vh as i64 / 2) / b.vh as i64).max(1) as i32;
                StretchBlt(dst_dc, dx, dy, dw, dh, src_dc, 0, 0, ww, wh, SRCCOPY);
                let slice = std::slice::from_raw_parts(dst_bits, (b.mw * b.mh) as usize);
                let non_blank = slice.iter().step_by(64).any(|&p| (p & 0x00FF_FFFF) != 0);
                let px = non_blank.then(|| slice.iter().map(|&p| 0xFF00_0000 | (p & 0x00FF_FFFF)).collect());
                DeleteObject(dst_bmp as _);
                DeleteDC(dst_dc);
                px
            })
        } else {
            None
        };
        DeleteObject(src_bmp as _);
        DeleteDC(src_dc);
        out
    }
}

fn make_dib(w: i32, h: i32) -> Option<(HDC, HBITMAP, *mut u32)> {
    unsafe {
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() { return None; }
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = w;
        bi.bmiHeader.biHeight = -h;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(dc);
            return None;
        }
        SelectObject(dc, bmp as _);
        Some((dc, bmp, bits as *mut u32))
    }
}

fn capture_static(wic: &IWICImagingFactory, mw: u32, mh: u32) -> Option<Vec<u32>> {
    let path = winrust_common::wallpaper::stamp().0?;
    let wpath = wide(&path.to_string_lossy());
    unsafe {
        let dec = wic.CreateDecoderFromFilename(PCWSTR(wpath.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&conv, mw, mh, WICBitmapInterpolationModeFant).ok()?;
        let mut buf = vec![0u32; (mw * mh) as usize];
        let bytes = std::slice::from_raw_parts_mut(buf.as_mut_ptr() as *mut u8, buf.len() * 4);
        scaler.CopyPixels(null(), mw * 4, bytes).ok()?;
        for p in &mut buf { *p |= 0xFF00_0000; }
        Some(buf)
    }
}
