//! Live & static wallpaper capture + fast O(N) Gaussian-like blur for Windows 11–style Mica title bars.
//!
//! Runs off the UI thread so `PrintWindow` never stalls drags or resizes: prefers a live wallpaper window inside
//! `Progman`/`WorkerW` (WinRust `rs-wallpaper`, Wallpaper Engine, Lively, etc.), falls back to the static wallpaper
//! file via WIC or `COLOR_DESKTOP`, and sleeps on a `Condvar` (0.00% CPU) when Mica is off or static.

mod capture;

use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

const LIVE_INTERVAL_MS: u64 = 350;

/// Virtual-screen bounds of a captured Mica texture (shared across every window on the desktop).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MicaBounds {
    pub vx: i32,
    pub vy: i32,
    pub vw: i32,
    pub vh: i32,
    pub mw: i32,
    pub mh: i32,
}

/// One ready-to-upload opaque blurred BGRA frame produced by the background worker.
pub struct MicaFrame {
    pub bounds: MicaBounds,
    pub px: Vec<u32>,
    pub live: bool,
}

struct Shared {
    ctl: Mutex<(bool, bool, u64)>, // (active, stop, kick_gen)
    cv: Condvar,
    latest: Mutex<Option<MicaFrame>>,
}

/// Background live/static wallpaper sampler; sleeps at 0% CPU when Mica is off or only a static wallpaper exists.
pub struct MicaWorker {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl MicaWorker {
    pub fn new(notify_hwnd: HWND, notify_msg: u32) -> MicaWorker {
        let shared = Arc::new(Shared {
            ctl: Mutex::new((false, false, 0)),
            cv: Condvar::new(),
            latest: Mutex::new(None),
        });
        let thread = (!notify_hwnd.is_null()).then(|| {
            let s = Arc::clone(&shared);
            let target = notify_hwnd as isize;
            thread::spawn(move || worker_loop(s, target, notify_msg))
        });
        MicaWorker { shared, thread }
    }

    /// Enables or disables Mica sampling, waking immediately to capture when turning on or refreshing.
    pub fn set_active(&self, active: bool, kick: bool) {
        if let Ok(mut g) = self.shared.ctl.lock() {
            let changed = g.0 != active;
            g.0 = active;
            if active && (changed || kick) {
                g.2 = g.2.wrapping_add(1);
                self.shared.cv.notify_one();
            }
        }
    }

    /// Takes the most recent blurred frame ready for GPU upload on the UI thread.
    pub fn take_latest(&self) -> Option<MicaFrame> {
        self.shared.latest.lock().ok()?.take()
    }
}

impl Drop for MicaWorker {
    fn drop(&mut self) {
        if let Ok(mut g) = self.shared.ctl.lock() {
            (g.0, g.1) = (false, true);
            self.shared.cv.notify_one();
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn worker_loop(shared: Arc<Shared>, target: isize, msg: u32) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
    let mut prev: Vec<u32> = Vec::new();

    loop {
        let last_gen = {
            let Ok(mut g) = shared.ctl.lock() else { return };
            while !g.0 && !g.1 {
                g = match shared.cv.wait(g) { Ok(g) => g, Err(_) => return };
            }
            if g.1 { return; }
            g.2
        };

        let live = if let Some(mut frame) = capture::capture_frame(wic.as_ref()) {
            let is_live = frame.live;
            if is_live && prev.len() == frame.px.len() {
                blend_frames(&mut prev, &frame.px, 0.55);
                frame.px.copy_from_slice(&prev);
            } else {
                prev = frame.px.clone();
            }
            if let Ok(mut slot) = shared.latest.lock() {
                *slot = Some(frame);
            }
            unsafe { PostMessageW(target as HWND, msg, 0, 0) };
            is_live
        } else {
            false
        };

        let Ok(mut g) = shared.ctl.lock() else { return };
        if g.1 { return; }
        if !g.0 || g.2 != last_gen { continue; }
        if live {
            let _ = shared.cv.wait_timeout(g, Duration::from_millis(LIVE_INTERVAL_MS));
        } else {
            while g.0 && !g.1 && g.2 == last_gen {
                g = match shared.cv.wait(g) { Ok(g) => g, Err(_) => return };
            }
        }
    }
}

/// Fast 3-pass separable O(N) box blur (Gaussian approximation) + subtle Fluent/Tahoe vibrancy boost so blurred
/// wallpaper colours stay luminous instead of turning muddy grey, forcing full opacity (`alpha = 0xFF`).
pub fn box_blur(px: &mut [u32], w: usize, h: usize, radius: usize) {
    if w == 0 || h == 0 || radius == 0 || px.len() < w * h { return; }
    let mut tmp = vec![0u32; w * h];
    let diam = (radius * 2 + 1) as u32;
    for _ in 0..3 {
        for y in 0..h {
            let row = y * w;
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for dx in -(radius as isize)..=(radius as isize) {
                let p = px[row + dx.clamp(0, w as isize - 1) as usize];
                (sr, sg, sb) = (sr + ((p >> 16) & 255), sg + ((p >> 8) & 255), sb + (p & 255));
            }
            for x in 0..w {
                tmp[row + x] = 0xFF00_0000 | ((sr / diam) << 16) | ((sg / diam) << 8) | (sb / diam);
                let old = px[row + x.saturating_sub(radius)];
                let add = px[row + (x + radius + 1).min(w - 1)];
                sr = sr + ((add >> 16) & 255) - ((old >> 16) & 255);
                sg = sg + ((add >> 8) & 255) - ((old >> 8) & 255);
                sb = sb + (add & 255) - (old & 255);
            }
        }
        for x in 0..w {
            let (mut sr, mut sg, mut sb) = (0u32, 0u32, 0u32);
            for dy in -(radius as isize)..=(radius as isize) {
                let p = tmp[dy.clamp(0, h as isize - 1) as usize * w + x];
                (sr, sg, sb) = (sr + ((p >> 16) & 255), sg + ((p >> 8) & 255), sb + (p & 255));
            }
            for y in 0..h {
                px[y * w + x] = 0xFF00_0000 | ((sr / diam) << 16) | ((sg / diam) << 8) | (sb / diam);
                let old = tmp[y.saturating_sub(radius) * w + x];
                let add = tmp[(y + radius + 1).min(h - 1) * w + x];
                sr = sr + ((add >> 16) & 255) - ((old >> 16) & 255);
                sg = sg + ((add >> 8) & 255) - ((old >> 8) & 255);
                sb = sb + (add & 255) - (old & 255);
            }
        }
    }
    boost_vibrancy(px, 1.24);
}

/// Subtle saturation boost (keeps neutral greys untouched while making blurred wallpaper tints lush like Mica/Tahoe).
fn boost_vibrancy(px: &mut [u32], sat: f32) {
    for p in px.iter_mut() {
        let (r, g, b) = (((*p >> 16) & 255) as f32, ((*p >> 8) & 255) as f32, (*p & 255) as f32);
        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        let ch = |v: f32| (luma + (v - luma) * sat).clamp(0.0, 255.0).round() as u32;
        *p = 0xFF00_0000 | (ch(r) << 16) | (ch(g) << 8) | ch(b);
    }
}

/// Smooth temporal blend (`prev = prev * (1 - alpha) + next * alpha`) for calm live-wallpaper motion.
pub fn blend_frames(prev: &mut [u32], next: &[u32], alpha: f32) {
    let a = (alpha.clamp(0.0, 1.0) * 256.0).round() as u32;
    let inv = 256 - a;
    for (p, &n) in prev.iter_mut().zip(next.iter()) {
        let r = (((*p >> 16) & 255) * inv + ((n >> 16) & 255) * a) >> 8;
        let g = (((*p >> 8) & 255) * inv + ((n >> 8) & 255) * a) >> 8;
        let b = ((*p & 255) * inv + (n & 255) * a) >> 8;
        *p = 0xFF00_0000 | (r << 16) | (g << 8) | b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_blur_preserves_solid_grey_and_forces_opaque_alpha() {
        let mut px = vec![0x0080_8080; 16 * 12];
        box_blur(&mut px, 16, 12, 3);
        assert!(px.iter().all(|&p| p == 0xFF80_8080));
    }

    #[test]
    fn box_blur_softens_sharp_step_and_blend_interpolates() {
        let mut px = vec![0xFF00_0000; 20 * 4];
        for y in 0..4 { for x in 10..20 { px[y * 20 + x] = 0xFFFF_FFFF; } }
        box_blur(&mut px, 20, 4, 3);
        let mid = px[20 + 10] & 255;
        assert!(mid > 80 && mid < 200, "edge should blur smoothly, got {mid}");

        let mut a = vec![0xFF00_0000];
        blend_frames(&mut a, &[0xFFFF_FFFF], 0.5);
        assert!((a[0] & 255) >= 127 && (a[0] & 255) <= 128);
    }
}
