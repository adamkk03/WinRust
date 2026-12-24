//! Direct2D drawing onto a 32-bit premultiplied DIB (selected in a memory DC), for UpdateLayeredWindow.
//! One factory and one DC render target serve every layer, all on the UI thread. Colours are 0xAARRGGBB.

use crate::look::Look;
use std::cell::RefCell;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_COMBINE_MODE_EXCLUDE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC;

struct Engine {
    factory: ID2D1Factory,
    rt: ID2D1DCRenderTarget,
}

/// The engine is kept when the thread ends: thread-local values drop under the loader lock, and some display drivers
/// (AMD's) wait for their own threads while the last Direct3D device goes (as in common/src/dwrite/engine.rs).
struct Kept(Option<Engine>);

impl Drop for Kept {
    fn drop(&mut self) {
        std::mem::forget(self.0.take());
    }
}

thread_local! {
    static ENGINE: RefCell<Kept> = const { RefCell::new(Kept(None)) };
}

fn engine() -> Option<Engine> {
    let factory: ID2D1Factory = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok()?;
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    let rt = unsafe { factory.CreateDCRenderTarget(&props) }.ok()?;
    Some(Engine { factory, rt })
}

/// A rectangle in the layer's own px, as floats.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Box2 {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

impl Box2 {
    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.l, top: self.t, right: self.r, bottom: self.b }
    }
}

/// What a paint callback draws with.
pub struct Canvas<'a> {
    e: &'a Engine,
}

fn color(argb: u32) -> D2D1_COLOR_F {
    let c = |shift: u32| ((argb >> shift) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: c(24) }
}

impl Canvas<'_> {
    fn brush(&self, argb: u32) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.e.rt.CreateSolidColorBrush(&color(argb), None) }.ok()
    }

    pub fn clear(&self, argb: u32) {
        unsafe { self.e.rt.Clear(Some(&color(argb))) };
    }

    pub fn fill_round(&self, b: Box2, radius: f32, argb: u32) -> Option<()> {
        let brush = self.brush(argb)?;
        let rr = D2D1_ROUNDED_RECT { rect: b.d2d(), radiusX: radius, radiusY: radius };
        unsafe { self.e.rt.FillRoundedRectangle(&rr, &brush) };
        Some(())
    }

    /// A thin rounded bar between (x0,y0) and (x1,y1), `width` px thick (axis-aligned or 45°). Used for the small
    /// marks inside the macOS dots, so no separate line primitive (and its Vector2 dependency) is needed.
    pub fn bar(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, argb: u32) -> Option<()> {
        let brush = self.brush(argb)?;
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let (dx, dy) = (x1 - x0, y1 - y0);
        let len = (dx * dx + dy * dy).sqrt().max(1.0);
        let angle = dy.atan2(dx);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: -len / 2.0, top: -width / 2.0, right: len / 2.0, bottom: width / 2.0 },
            radiusX: width / 2.0,
            radiusY: width / 2.0,
        };
        let (c, s) = (angle.cos(), angle.sin());
        let rot = windows_numerics::Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: cx, M32: cy };
        let id = windows_numerics::Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };
        unsafe {
            self.e.rt.SetTransform(&rot);
            self.e.rt.FillRoundedRectangle(&rr, &brush);
            self.e.rt.SetTransform(&id);
        }
        Some(())
    }

    /// The border ring of a `w` x `h` layer: the outer rounded rectangle minus the inner one.
    pub fn ring(&self, w: f32, h: f32, l: &Look) -> Option<()> {
        let f = &self.e.factory;
        let rounded = |left: f32, top: f32, right: f32, bottom: f32, r: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left, top, right, bottom },
            radiusX: r,
            radiusY: r,
        };
        let e = (l.pad + l.overlap) as f32;
        let brush = self.brush(l.argb)?;
        unsafe {
            let outer = f.CreateRoundedRectangleGeometry(&rounded(0.0, 0.0, w, h, l.outer_radius)).ok()?;
            let inner = f.CreateRoundedRectangleGeometry(&rounded(e, e, w - e, h - e, l.inner_radius)).ok()?;
            let path = f.CreatePathGeometry().ok()?;
            let sink = path.Open().ok()?;
            outer.CombineWithGeometry(&inner, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink).ok()?;
            sink.Close().ok()?;
            self.e.rt.FillGeometry(&path, &brush, None);
        }
        Some(())
    }
}

/// Draws with `f` into `dc` (a memory DC with a `w` x `h` 32-bit top-down DIB selected). False if Direct2D failed;
/// the engine is then rebuilt on the next call (a lost device, a driver reset).
pub fn draw(dc: *mut core::ffi::c_void, w: i32, h: i32, f: impl FnOnce(&Canvas) -> Option<()>) -> bool {
    ENGINE.with_borrow_mut(|kept| {
        if kept.0.is_none() {
            kept.0 = engine();
        }
        let Some(e) = kept.0.as_ref() else { return false };
        let ok = unsafe {
            e.rt.BindDC(HDC(dc), &RECT { left: 0, top: 0, right: w, bottom: h }).is_ok() && {
                e.rt.BeginDraw();
                let drawn = f(&Canvas { e }).is_some();
                e.rt.EndDraw(None, None).is_ok() && drawn
            }
        };
        if !ok {
            kept.0 = None;
        }
        ok
    })
}
