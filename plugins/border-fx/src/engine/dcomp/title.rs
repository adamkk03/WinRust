//! The title bar as a pure DirectComposition visual subtree under the unified `Host` (no window of its own).
//!
//! Two child visuals under a positioned, clipped container `root`:
//! - `bg` — the shared 4x4 solid-colour tile (`Devices::solid`) scaled on the GPU across the **ENTIRE `geo.bar`**
//!   (behind BOTH the title text AND the caption buttons) so a black gap between title and buttons is impossible.
//! - `fg` — a persistent virtual surface holding the icon + title text on a transparent background, clipped to
//!   `geo.title().width()` so text never overlaps the buttons. Measured once per content change to its natural width:
//!   while the title fits, resizing NEVER repaints `fg` at all (`fast_layout` does zero `BeginDraw`).

use super::bar_paint::{BAR_H, BAR_W, BarBgKey};
use super::device::{Devices, SOLID_TEX};
use super::text;
use crate::geometry::Rect;
use crate::mica::MicaBounds;
use crate::theme::Colors;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_INTERPOLATION_MODE_LINEAR, ID2D1DeviceContext};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR, IDCompositionVirtualSurface, IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_numerics::Matrix3x2;
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

/// Everything needed to update a window's title visual for one frame.
pub struct TitleSpec<'a> {
    /// Full title-bar rect (`geo.bar`, including behind the caption buttons).
    pub bar: Rect,
    /// Title-only width (`geo.title().width()`, stopping before the buttons).
    pub title_w: i32,
    pub text: &'a str,
    pub icon: HICON,
    pub focused: bool,
    pub colors: Colors,
    pub scale: f32,
    /// Optional effect-styled / translucent Mica overlay key; `None` reuses the 4x4 solid `colors.bg` tile.
    pub bar_bg: Option<BarBgKey>,
    /// True to show the shared world-locked blurred live/static wallpaper Mica surface behind `bg_vis`.
    pub mica: bool,
    /// True when an injected real-time DWM `GlassStrip` sits behind `Host` (keeps `bg_vis` translucent without opaque Mica).
    pub true_glass: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BgKind {
    Solid(u32),
    Styled(BarBgKey),
}

#[derive(Clone, PartialEq)]
struct Painted {
    h: i32,
    text: String,
    icon: isize,
    fg: u32,
    scale: u32,
}

/// Pure decision: returns the width to render `fg` at, or `None` if the existing GPU surface stays as-is.
fn fg_repaint_width(content_changed: bool, title_w: i32, natural_w: i32, drawn_w: i32) -> Option<i32> {
    let want = title_w.min(natural_w).max(1);
    if content_changed || want != drawn_w { Some(want) } else { None }
}

/// The GPU-composited title bar visual subtree owned by a `Host`.
pub struct TitleVisual {
    root: IDCompositionVisual2,
    mica_vis: IDCompositionVisual2,
    mica_bounds: Option<MicaBounds>,
    bg_vis: IDCompositionVisual2,
    bg_kind: Option<BgKind>,
    fg_vis: IDCompositionVisual2,
    fg_surf: IDCompositionVirtualSurface,
    fg_cap: (i32, i32),
    painted: Option<Painted>,
    natural_w: i32,
    drawn_w: i32,
    last_h: i32,
}

impl TitleVisual {
    pub fn new(dev: &Devices) -> Option<TitleVisual> {
        let make = || -> windows::core::Result<TitleVisual> {
            let root = unsafe { dev.dcomp.CreateVisual() }?;
            let mica_vis = unsafe { dev.dcomp.CreateVisual() }?;
            let bg_vis = unsafe { dev.dcomp.CreateVisual() }?;
            unsafe {
                mica_vis.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                root.AddVisual(&mica_vis, false, None)?;
                bg_vis.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                root.AddVisual(&bg_vis, true, &mica_vis)?;
            }
            let fg_vis = unsafe { dev.dcomp.CreateVisual() }?;
            let fg_surf = unsafe {
                dev.dcomp.CreateVirtualSurface(1, 1, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
            }?;
            unsafe {
                fg_vis.SetContent(&fg_surf)?;
                root.AddVisual(&fg_vis, true, &bg_vis)?;
            }
            Ok(TitleVisual {
                root, mica_vis, mica_bounds: None, bg_vis, bg_kind: None, fg_vis, fg_surf,
                fg_cap: (0, 0), painted: None, natural_w: 1, drawn_w: 0, last_h: 0,
            })
        };
        make().ok()
    }

    pub fn visual(&self) -> &IDCompositionVisual2 {
        &self.root
    }

    /// Zero-paint resize fast path: updates `root` offset/clip and `bg_vis` scale on the GPU. Returns `false` only if
    /// height changed or truncation/ellipsis state changed (so the caller falls back to full `update`).
    pub fn fast_layout(&mut self, lx: f32, ly: f32, bar: Rect, title_w: i32) -> bool {
        let (bar_w, h) = (bar.width(), bar.height());
        if self.painted.is_none() || h != self.last_h || bar_w <= 0 || h <= 0 { return false; }
        if fg_repaint_width(false, title_w, self.natural_w, self.drawn_w).is_some() { return false; }
        self.apply_geometry(lx, ly, bar, title_w);
        true
    }

    /// Full update: positions the bar, binds Mica + tint/solid background, and repaints `fg` only on content change.
    pub fn update(&mut self, dev: &mut Devices, lx: f32, ly: f32, spec: &TitleSpec) -> bool {
        let (bar_w, h) = (spec.bar.width(), spec.bar.height());
        if bar_w <= 0 || h <= 0 {
            let _ = unsafe { self.root.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 }) };
            return true;
        }
        match if spec.mica { dev.mica() } else { None } {
            Some((surf, b)) => if self.mica_bounds != Some(b) {
                let _ = unsafe { self.mica_vis.SetContent(&surf) };
                self.mica_bounds = Some(b);
            },
            None => if self.mica_bounds.is_some() {
                let _ = unsafe { self.mica_vis.SetContent(None) };
                self.mica_bounds = None;
            },
        }
        let want_bg = match spec.bar_bg {
            Some(mut k) => { k.mica = self.mica_bounds.is_some() || spec.true_glass; BgKind::Styled(k) }
            None => BgKind::Solid(spec.colors.bg),
        };
        if self.bg_kind != Some(want_bg) {
            let surf = match want_bg {
                BgKind::Styled(k) => dev.bar_bg(k),
                BgKind::Solid(rgb) => dev.solid(0xFF00_0000 | rgb),
            };
            if let Some(tile) = surf {
                if unsafe { self.bg_vis.SetContent(&tile) }.is_ok() { self.bg_kind = Some(want_bg); }
            }
        }
        self.apply_geometry(lx, ly, spec.bar, spec.title_w);

        let fg_rgb = if spec.focused { spec.colors.text } else { spec.colors.dim };
        let want = Painted {
            h,
            text: spec.text.to_string(),
            icon: spec.icon as isize,
            fg: fg_rgb,
            scale: (spec.scale * 100.0) as u32,
        };
        let content_changed = self.painted.as_ref() != Some(&want);

        let sc = |v: f32| (v * spec.scale).round() as i32;
        let x0 = sc(10.0);
        let icon_size = if !spec.icon.is_null() { sc(16.0) } else { 0 };
        let text_x = if icon_size > 0 { x0 + icon_size + sc(8.0) } else { x0 };
        let pad_r = sc(8.0);

        let mut fmt = None;
        if content_changed {
            let f = text::make_format(&dev.dw, winrust_common::style::ui_face(), 12.0 * spec.scale, DWRITE_TEXT_ALIGNMENT_LEADING, true);
            let tw = f.as_ref().map_or(0.0, |f| text::measure_width(&dev.dw, f, spec.text)).ceil() as i32;
            self.natural_w = (text_x + tw + pad_r).max(1);
            fmt = f;
        }

        let Some(target_w) = fg_repaint_width(content_changed, spec.title_w, self.natural_w, self.drawn_w) else {
            self.last_h = h;
            return true;
        };

        let fmt = fmt.or_else(|| {
            text::make_format(&dev.dw, winrust_common::style::ui_face(), 12.0 * spec.scale, DWRITE_TEXT_ALIGNMENT_LEADING, true)
        });
        let Some(fmt) = fmt else { return false };

        if !self.paint_fg(dev, target_w, h, x0, icon_size, text_x, pad_r, spec, fg_rgb, &fmt) {
            return false;
        }
        self.painted = Some(want);
        self.drawn_w = target_w;
        self.last_h = h;
        true
    }

    fn apply_geometry(&self, lx: f32, ly: f32, bar: Rect, title_w: i32) {
        let (bar_w, h) = (bar.width(), bar.height());
        let bar_clip = D2D_RECT_F { left: 0.0, top: 0.0, right: bar_w as f32, bottom: h as f32 };
        let fg_clip = D2D_RECT_F { left: 0.0, top: 0.0, right: title_w.max(0).min(self.drawn_w.max(title_w)) as f32, bottom: h as f32 };
        let (scale_mat, bg_clip) = match self.bg_kind {
            Some(BgKind::Styled(_)) => {
                let (sx, sy) = (bar_w as f32 / BAR_W as f32, h as f32 / BAR_H as f32);
                (Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: -sx, M32: 0.0 }, D2D_RECT_F { left: 1.0, top: 0.0, right: (BAR_W + 1) as f32, bottom: BAR_H as f32 })
            }
            _ => (
                Matrix3x2 { M11: bar_w as f32 / SOLID_TEX as f32, M12: 0.0, M21: 0.0, M22: h as f32 / SOLID_TEX as f32, M31: 0.0, M32: 0.0 },
                D2D_RECT_F { left: 0.0, top: 0.0, right: SOLID_TEX as f32, bottom: SOLID_TEX as f32 },
            ),
        };
        unsafe {
            let _ = (self.root.SetOffsetX2(lx), self.root.SetOffsetY2(ly), self.root.SetClip2(&bar_clip));
            if let Some(b) = self.mica_bounds {
                let m = Matrix3x2 {
                    M11: b.vw as f32 / b.mw as f32, M12: 0.0, M21: 0.0, M22: b.vh as f32 / b.mh as f32,
                    M31: (b.vx - bar.left) as f32, M32: (b.vy - bar.top) as f32,
                };
                let mc = D2D_RECT_F { left: 0.0, top: 0.0, right: b.mw as f32, bottom: b.mh as f32 };
                let _ = (self.mica_vis.SetTransform2(&m), self.mica_vis.SetClip2(&mc));
            } else {
                let _ = self.mica_vis.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 });
            }
            let _ = (self.bg_vis.SetTransform2(&scale_mat), self.bg_vis.SetClip2(&bg_clip), self.fg_vis.SetClip2(&fg_clip));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_fg(
        &mut self,
        dev: &Devices,
        w: i32,
        h: i32,
        x0: i32,
        icon_size: i32,
        text_x: i32,
        pad_r: i32,
        spec: &TitleSpec,
        fg_rgb: u32,
        fmt: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) -> bool {
        if w > self.fg_cap.0 || h > self.fg_cap.1 {
            let (nw, nh) = (w.max(self.fg_cap.0), h.max(self.fg_cap.1));
            if unsafe { self.fg_surf.Resize(nw as u32, nh as u32) }.is_err() {
                return false;
            }
            self.fg_cap = (nw, nh);
        }
        let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: w.min(spec.title_w.max(0)) as f32, bottom: h as f32 };
        let _ = unsafe { self.fg_vis.SetClip2(&clip) };

        let draw = || -> windows::core::Result<()> {
            let update = RECT { left: 0, top: 0, right: w, bottom: h };
            let mut off = POINT { x: 0, y: 0 };
            let dc: ID2D1DeviceContext =
                unsafe { self.fg_surf.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }?;
            let (ox, oy) = (off.x as f32, off.y as f32);
            unsafe {
                dc.SetDpi(96.0, 96.0);
                dc.Clear(Some(&text::color(0)));
            }
            if icon_size > 0 {
                if let Some(wic) = dev.wic.as_ref() {
                    if let Some(bmp) = text::icon_bitmap(&dc, wic, spec.icon) {
                        let iy = (h - icon_size) as f32 / 2.0;
                        let dst = D2D_RECT_F {
                            left: ox + x0 as f32,
                            top: oy + iy,
                            right: ox + (x0 + icon_size) as f32,
                            bottom: oy + iy + icon_size as f32,
                        };
                        unsafe { dc.DrawBitmap(&bmp, Some(&dst), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None) };
                    }
                }
            }
            let text_r = D2D_RECT_F {
                left: ox + text_x as f32,
                top: oy,
                right: ox + (w - pad_r).max(text_x) as f32,
                bottom: oy + h as f32,
            };
            let ok = text::draw_text(&dc, fmt, spec.text, text_r, 0xFF00_0000 | fg_rgb);
            unsafe { self.fg_surf.EndDraw() }?;
            if !ok {
                return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
            }
            Ok(())
        };
        draw().is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widening_past_natural_width_never_repaints() {
        assert_eq!(fg_repaint_width(true, 600, 180, 0), Some(180));
        assert_eq!(fg_repaint_width(false, 900, 180, 180), None);
        assert_eq!(fg_repaint_width(false, 200, 180, 180), None);
        assert_eq!(fg_repaint_width(false, 180, 180, 180), None);
    }

    #[test]
    fn shrinking_below_natural_width_repaints_for_ellipsis_and_recovers() {
        assert_eq!(fg_repaint_width(false, 120, 180, 180), Some(120));
        assert_eq!(fg_repaint_width(false, 90, 180, 120), Some(90));
        assert_eq!(fg_repaint_width(false, 400, 180, 90), Some(180));
        assert_eq!(fg_repaint_width(false, 500, 180, 180), None);
    }

    #[test]
    fn title_visual_and_host_build_and_render_hidden() {
        let Some(mut dev) = Devices::create() else { return };
        let host = super::super::window::Host::new(&dev).expect("Host::new");
        let mut tv = TitleVisual::new(&dev).expect("TitleVisual::new");
        let spec = TitleSpec {
            bar: Rect { left: 10, top: 10, right: 560, bottom: 42 },
            title_w: 380,
            text: "BorderFX — unified DComp title visual test",
            icon: std::ptr::null_mut(),
            focused: true,
            colors: crate::theme::current(),
            scale: 1.25,
            bar_bg: None,
            mica: false,
            true_glass: false,
        };
        assert!(tv.update(&mut dev, 2.0, 2.0, &spec));
        assert!(tv.fast_layout(2.0, 2.0, Rect { left: 10, top: 10, right: 710, bottom: 42 }, 520));
        assert!(dev.commit());
        drop(host);
    }
}
