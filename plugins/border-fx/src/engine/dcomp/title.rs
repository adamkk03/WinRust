//! The title bar as a pure DirectComposition visual subtree under the border host (no window of its own).
//!
//! Two child visuals under a positioned, clipped container `root`:
//! - `bg` — a tiny 4x4 solid-colour surface scaled on the GPU to `(w, h)` with nearest-neighbour sampling. Resizing
//!   the window only updates its 2D scale transform — zero CPU repaint.
//! - `fg` — a persistent virtual surface holding the icon + title text on a transparent background. Measured once per
//!   content change to its natural width: while the title bar is at least that wide, resizing NEVER repaints `fg` at
//!   all. Only when the window shrinks narrower than the title (so character ellipsis kicks in) does `fg` repaint at
//!   the clamped width.

use super::device::Devices;
use super::text;
use crate::geometry::Rect;
use crate::theme::Colors;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_INTERPOLATION_MODE_LINEAR, ID2D1DeviceContext};
use windows::Win32::Graphics::DirectComposition::{
    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, IDCompositionSurface, IDCompositionVirtualSurface,
    IDCompositionVisual2,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows_numerics::Matrix3x2;
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

const BG_TEX: i32 = 4;

/// Everything needed to update a window's title visual for one frame.
pub struct TitleSpec<'a> {
    pub rect: Rect,
    pub text: &'a str,
    pub icon: HICON,
    pub focused: bool,
    pub colors: Colors,
    pub scale: f32,
}

/// Content key for `fg`; a repaint happens only when this changes or truncation width changes.
#[derive(Clone, PartialEq)]
struct Painted {
    h: i32,
    text: String,
    icon: isize,
    fg: u32,
    scale: u32,
}

/// Pure decision: given the bar width `bar_w`, the title's natural width `natural_w`, and the width `drawn_w` last
/// rendered into `fg`, returns the width to render at (`Some(w)`) or `None` if the existing GPU surface stays as-is.
fn fg_repaint_width(content_changed: bool, bar_w: i32, natural_w: i32, drawn_w: i32) -> Option<i32> {
    let want = bar_w.min(natural_w).max(1);
    if content_changed || want != drawn_w { Some(want) } else { None }
}

/// The GPU-composited title bar visual subtree owned by a `Host`.
pub struct TitleVisual {
    root: IDCompositionVisual2,
    bg_vis: IDCompositionVisual2,
    bg_surf: IDCompositionSurface,
    bg_color: Option<u32>,
    fg_vis: IDCompositionVisual2,
    fg_surf: IDCompositionVirtualSurface,
    fg_cap: (i32, i32),
    painted: Option<Painted>,
    natural_w: i32,
    drawn_w: i32,
}

impl TitleVisual {
    /// Builds the `root -> [bg, fg]` visual subtree (not yet attached to the host's root).
    pub fn new(dev: &Devices) -> Option<TitleVisual> {
        let make = || -> windows::core::Result<TitleVisual> {
            let root = unsafe { dev.dcomp.CreateVisual() }?;
            let bg_vis = unsafe { dev.dcomp.CreateVisual() }?;
            let bg_surf = unsafe {
                dev.dcomp.CreateSurface(BG_TEX as u32, BG_TEX as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
            }?;
            unsafe {
                bg_vis.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR)?;
                bg_vis.SetContent(&bg_surf)?;
                root.AddVisual(&bg_vis, false, None)?;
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
                root,
                bg_vis,
                bg_surf,
                bg_color: None,
                fg_vis,
                fg_surf,
                fg_cap: (0, 0),
                painted: None,
                natural_w: 1,
                drawn_w: 0,
            })
        };
        make().ok()
    }

    pub fn visual(&self) -> &IDCompositionVisual2 {
        &self.root
    }

    /// Positions the title at host-local `(lx, ly)` with size `(w, h)` and updates its surfaces only when needed.
    pub fn update(&mut self, dev: &Devices, lx: f32, ly: f32, spec: &TitleSpec) -> bool {
        let (w, h) = (spec.rect.width(), spec.rect.height());
        if w <= 0 || h <= 0 {
            let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
            let _ = unsafe { self.root.SetClip2(&clip) };
            return true;
        }
        let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
        let scale_mat = Matrix3x2 { M11: w as f32 / BG_TEX as f32, M12: 0.0, M21: 0.0, M22: h as f32 / BG_TEX as f32, M31: 0.0, M32: 0.0 };
        unsafe {
            let _ = self.root.SetOffsetX2(lx);
            let _ = self.root.SetOffsetY2(ly);
            let _ = self.root.SetClip2(&clip);
            let _ = self.bg_vis.SetTransform2(&scale_mat);
        }

        if self.bg_color != Some(spec.colors.bg) && self.paint_bg(spec.colors.bg) {
            self.bg_color = Some(spec.colors.bg);
        }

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

        let Some(target_w) = fg_repaint_width(content_changed, w, self.natural_w, self.drawn_w) else {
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
        true
    }

    fn paint_bg(&self, rgb: u32) -> bool {
        let draw = || -> windows::core::Result<()> {
            let update = RECT { left: 0, top: 0, right: BG_TEX, bottom: BG_TEX };
            let mut off = POINT { x: 0, y: 0 };
            let dc: ID2D1DeviceContext =
                unsafe { self.bg_surf.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }?;
            unsafe { dc.Clear(Some(&text::color(0xFF00_0000 | rgb))) };
            unsafe { self.bg_surf.EndDraw() }
        };
        draw().is_ok()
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
        let clip = D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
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
        // First draw at natural width 180 inside a 600 px bar.
        assert_eq!(fg_repaint_width(true, 600, 180, 0), Some(180));
        // Widening or shrinking while still >= 180 needs no repaint.
        assert_eq!(fg_repaint_width(false, 900, 180, 180), None);
        assert_eq!(fg_repaint_width(false, 200, 180, 180), None);
        assert_eq!(fg_repaint_width(false, 180, 180, 180), None);
    }

    #[test]
    fn shrinking_below_natural_width_repaints_for_ellipsis_and_recovers() {
        assert_eq!(fg_repaint_width(false, 120, 180, 180), Some(120));
        assert_eq!(fg_repaint_width(false, 90, 180, 120), Some(90));
        // Growing back above 180 repaints once at 180, then stops again.
        assert_eq!(fg_repaint_width(false, 400, 180, 90), Some(180));
        assert_eq!(fg_repaint_width(false, 500, 180, 180), None);
    }

    #[test]
    fn title_visual_and_host_build_and_render_hidden() {
        let Some(dev) = Devices::create() else { return };
        // Hidden host window: verifies WS_EX_NOREDIRECTIONBITMAP|WS_EX_LAYERED|WS_EX_TRANSPARENT + DComp target.
        let host = super::super::window::Host::new(&dev).expect("Host::new");
        let mut tv = TitleVisual::new(&dev).expect("TitleVisual::new");
        let spec = TitleSpec {
            rect: Rect { left: 10, top: 10, right: 410, bottom: 42 },
            text: "BorderFX — M3.3a title visual test",
            icon: std::ptr::null_mut(),
            focused: true,
            colors: crate::theme::current(),
            scale: 1.25,
        };
        assert!(tv.update(&dev, 2.0, 2.0, &spec));
        assert!(dev.commit());
        drop(host);
    }
}
