//! Direct2D painting of one border ring into a 32-bit premultiplied DIB, which `overlay` then hands to
//! UpdateLayeredWindow. One factory and one DC render target serve every overlay (all on the UI thread).

use crate::look::Look;
use std::cell::RefCell;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_COMBINE_MODE_EXCLUDE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1PathGeometry,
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

impl Engine {
    fn new() -> Option<Engine> {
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

    /// The ring: the outer rounded rectangle minus the inner one.
    fn ring(&self, w: f32, h: f32, l: &Look) -> Option<ID2D1PathGeometry> {
        let rounded = |left: f32, top: f32, right: f32, bottom: f32, r: f32| D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left, top, right, bottom },
            radiusX: r,
            radiusY: r,
        };
        let e = (l.pad + l.overlap) as f32;
        unsafe {
            let outer = self.factory.CreateRoundedRectangleGeometry(&rounded(0.0, 0.0, w, h, l.outer_radius)).ok()?;
            let inner = self.factory.CreateRoundedRectangleGeometry(&rounded(e, e, w - e, h - e, l.inner_radius)).ok()?;
            let path = self.factory.CreatePathGeometry().ok()?;
            let sink = path.Open().ok()?;
            outer.CombineWithGeometry(&inner, D2D1_COMBINE_MODE_EXCLUDE, None, 0.25, &sink).ok()?;
            sink.Close().ok()?;
            Some(path)
        }
    }

    fn draw(&self, dc: HDC, w: i32, h: i32, l: &Look) -> Option<()> {
        let ring = self.ring(w as f32, h as f32, l)?;
        let c = |shift: u32| ((l.argb >> shift) & 255) as f32 / 255.0;
        let color = D2D1_COLOR_F { r: c(16), g: c(8), b: c(0), a: c(24) };
        unsafe {
            self.rt.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h }).ok()?;
            let brush = self.rt.CreateSolidColorBrush(&color, None).ok()?;
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));
            self.rt.FillGeometry(&ring, &brush, None);
            self.rt.EndDraw(None, None).ok()?;
        }
        Some(())
    }
}

/// Paints the ring for an overlay of `w` x `h` px into `dc`, a memory DC with a 32-bit top-down DIB selected.
/// False if Direct2D failed; the engine is then rebuilt on the next call (a lost device, a driver reset).
pub fn paint(dc: *mut core::ffi::c_void, w: i32, h: i32, l: &Look) -> bool {
    ENGINE.with_borrow_mut(|kept| {
        if kept.0.is_none() {
            kept.0 = Engine::new();
        }
        let ok = kept.0.as_ref().is_some_and(|e| e.draw(HDC(dc), w, h, l).is_some());
        if !ok {
            kept.0 = None;
        }
        ok
    })
}
