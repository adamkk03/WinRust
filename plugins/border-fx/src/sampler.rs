//! Automatic adaptive edge-colour sampling for custom-chrome apps (Steam, Discord, Chrome, Firefox, VS Code, Spotify,
//! Electron apps, etc.) with ZERO per-app hardcoding.
//!
//! When a custom-chrome window (`!want_caption`) is the foreground window (guaranteed unobstructed), we `BitBlt` one
//! tiny 1-pixel-tall horizontal strip from just inside its top edge (`y = frame.top + 4 * scale`, safely below our 1px
//! border overlap) into a small 32-bit DIB, pick 11 evenly spaced sample points across 15%..70% of the width (avoiding
//! app icons on the left and caption buttons on the right), and return the cluster-median dominant colour. Cached per
//! window so move/resize costs zero CPU.

use crate::geometry::Rect;
use std::collections::HashMap;
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GdiFlush, GetDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

const SAMPLES: usize = 11;
const CLUSTER_DIST: i32 = 20;
const DELAY_RESTORE: Duration = Duration::from_millis(450);
const DELAY_FOCUS: Duration = Duration::from_millis(160);

#[derive(Default)]
struct Entry {
    color: Option<Option<u32>>,
    due: Option<Instant>,
    recently_shown: bool,
}

/// Per-HWND delayed colour cache: defers sampling until a newly-shown/focused app finishes fading in and painting so
/// tray restores (e.g. Steam) never sample the desktop wallpaper behind them.
#[derive(Default)]
pub struct SampleCache {
    map: HashMap<isize, Entry>,
}

impl SampleCache {
    /// Returns the cached colour for `key`, or schedules a settle timer if `focused` and not sampled yet.
    pub fn resolve(&mut self, key: isize, focused: bool, active: bool, arm: impl FnOnce(u32)) -> Option<u32> {
        let e = self.map.entry(key).or_default();
        match e.color {
            Some(c) => c,
            None if focused => {
                if e.due.is_none() {
                    let delay = if e.recently_shown || !active { DELAY_RESTORE } else { DELAY_FOCUS };
                    e.due = Some(Instant::now() + delay);
                    arm(delay.as_millis() as u32);
                }
                None
            }
            None => None,
        }
    }

    /// Collects foreground visible windows whose settle delay elapsed and returns `(due_hwnds, next_timer_ms)`.
    pub fn poll_due(&mut self, foreground: isize) -> (Vec<HWND>, Option<u32>) {
        let now = Instant::now();
        let mut next_ms: Option<u32> = None;
        let mut due = Vec::new();
        for (&k, e) in &mut self.map {
            let Some(t) = e.due else { continue };
            if t <= now {
                e.due = None;
                if k == foreground && unsafe { IsWindowVisible(k as HWND) } != 0 {
                    due.push(k as HWND);
                }
            } else {
                let rem = (t - now).as_millis().min(2000) as u32;
                next_ms = Some(next_ms.map_or(rem, |m| m.min(rem)));
            }
        }
        (due, next_ms)
    }

    pub fn store(&mut self, key: isize, color: Option<u32>) {
        let e = self.map.entry(key).or_default();
        e.color = Some(color);
        e.recently_shown = false;
    }

    pub fn on_hide(&mut self, key: isize) {
        let e = self.map.entry(key).or_default();
        e.color = None;
        e.due = None;
        e.recently_shown = true;
    }

    pub fn remove(&mut self, key: isize) {
        self.map.remove(&key);
    }

    pub fn clear_all(&mut self) {
        for e in self.map.values_mut() {
            e.color = None;
            e.due = None;
        }
    }
}

/// Samples the dominant top-bar chrome colour (`0xRRGGBB`) of an unobstructed foreground window at `frame`.
/// Returns `None` if the window is too narrow or the top edge has no dominant uniform colour (e.g. a video/photo).
pub fn sample_top_color(frame: Rect, scale: f32) -> Option<u32> {
    let w = frame.width();
    let h = frame.height();
    let dy = (5.0 * scale).round() as i32;
    if w < 120 || h < dy + 8 {
        return None;
    }
    let x0 = frame.left + (w as f32 * 0.15) as i32;
    let x1 = frame.left + (w as f32 * 0.70) as i32;
    let sw = (x1 - x0).max(SAMPLES as i32);
    let y = frame.top + dy;

    let mut samples = [0u32; SAMPLES];
    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(screen);
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bi.bmiHeader.biWidth = sw;
        bi.bmiHeader.biHeight = -1;
        bi.bmiHeader.biPlanes = 1;
        bi.bmiHeader.biBitCount = 32;
        bi.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let ok = !bmp.is_null() && !bits.is_null() && {
            let old = SelectObject(dc, bmp);
            let blt = BitBlt(dc, 0, 0, sw, 1, screen, x0, y, SRCCOPY) != 0;
            if blt {
                GdiFlush();
                let row = std::slice::from_raw_parts(bits as *const u32, sw as usize);
                for (i, dst) in samples.iter_mut().enumerate() {
                    let idx = i * (sw as usize - 1) / (SAMPLES - 1);
                    *dst = row[idx] & 0x00FF_FFFF;
                }
            }
            SelectObject(dc, old);
            blt
        };
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
        if !ok {
            return None;
        }
    }
    pick_dominant(&samples)
}

fn rgb_dist(a: u32, b: u32) -> i32 {
    let ch = |v: u32, s: u32| ((v >> s) & 255) as i32;
    (ch(a, 16) - ch(b, 16)).abs() + (ch(a, 8) - ch(b, 8)).abs() + (ch(a, 0) - ch(b, 0)).abs()
}

/// Pure cluster-median picker: finds the largest colour cluster within `CLUSTER_DIST` Manhattan RGB distance; returns
/// its component-wise median if at least 40% of samples agree, otherwise `None` (noisy image/video edge).
pub fn pick_dominant(samples: &[u32]) -> Option<u32> {
    if samples.is_empty() {
        return None;
    }
    let min_agree = (samples.len() * 2).div_ceil(5); // >= 40%
    let mut best_center = 0u32;
    let mut best_count = 0usize;
    for &c in samples {
        let count = samples.iter().filter(|&&p| rgb_dist(c, p) <= CLUSTER_DIST).count();
        if count > best_count {
            best_count = count;
            best_center = c;
        }
    }
    if best_count < min_agree {
        return None;
    }
    let mut rs: Vec<u32> = Vec::with_capacity(best_count);
    let mut gs: Vec<u32> = Vec::with_capacity(best_count);
    let mut bs: Vec<u32> = Vec::with_capacity(best_count);
    for &p in samples {
        if rgb_dist(best_center, p) <= CLUSTER_DIST {
            rs.push((p >> 16) & 255);
            gs.push((p >> 8) & 255);
            bs.push(p & 255);
        }
    }
    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let m = rs.len() / 2;
    Some((rs[m] << 16) | (gs[m] << 8) | bs[m])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_and_discord_bars_ignore_text_outliers_and_pick_bg() {
        // 8 samples hit Steam #171D25, 3 hit grey menu text #C8C8C8.
        let samples = [0x171D25, 0xC8C8C8, 0x171D25, 0x171D25, 0xC8C8C8, 0x171D25, 0x171D25, 0x171D25, 0x171D25, 0xB0B0B0, 0x171D25];
        assert_eq!(pick_dominant(&samples), Some(0x171D25));
    }

    #[test]
    fn subtle_gradient_returns_median_colour() {
        let samples = [0x20242C, 0x21252D, 0x22262E, 0x23272F, 0x242830];
        assert_eq!(pick_dominant(&samples), Some(0x22262E));
    }

    #[test]
    fn noisy_rainbow_image_returns_none() {
        let samples = [0xFF0000, 0x00FF00, 0x0000FF, 0xFFFF00, 0x00FFFF, 0xFF00FF, 0x111111, 0xEEEEEE, 0x804020, 0x208040, 0x402080];
        assert_eq!(pick_dominant(&samples), None);
    }
}
