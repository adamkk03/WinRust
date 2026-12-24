//! The shared GPU devices BorderFX's DirectComposition engine draws with, created once and held on the UI thread.
//!
//! One D3D11 device (BGRA so Direct2D can draw on it), the DirectComposition desktop device built over it (the
//! compositor the DWM shares), a Direct2D device whose contexts render into DComp surfaces, a DirectWrite factory for
//! title/button text, and a WIC factory to convert window HICONs into Direct2D bitmaps (DComp surfaces are not
//! GDI-compatible, so `GetDC` returns `D2DERR_TARGET_NOT_GDI_COMPATIBLE`). If the core GPU stack fails (no GPU,
//! remote desktop, a policy block) the whole thing fails and the engine falls back to the layered path.

use windows::Win32::Graphics::Direct2D::{D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED, ID2D1Device, ID2D1Factory1};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice3, IDCompositionDesktopDevice, IDCompositionDevice,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::Interface;

/// The devices shared by every decorated window. `dcomp` owns the visual tree and commits it; `dw` and `wic` paint
/// text and window icons directly into DComp surfaces' Direct2D device contexts.
pub struct Devices {
    /// Kept alive so the DXGI/DComp devices stay valid; not otherwise used after setup.
    _d3d: ID3D11Device,
    /// DirectComposition was created from this D2D device, so it must outlive `dcomp`; the drawing context comes from
    /// `IDCompositionSurface::BeginDraw`, so nothing reads it again.
    _d2d: ID2D1Device,
    pub dcomp: IDCompositionDesktopDevice,
    pub dw: IDWriteFactory,
    /// Optional so a WIC failure merely omits window icons rather than disabling DirectComposition.
    pub wic: Option<IWICImagingFactory>,
}

impl Devices {
    /// Builds the device stack, trying the GPU first and falling back to the WARP software renderer. `None` if even
    /// WARP cannot be created or DirectComposition is unavailable.
    ///
    /// DirectComposition is created over the **Direct2D** device (not the DXGI device): that is what lets
    /// `IDCompositionSurface::BeginDraw` hand back an `ID2D1DeviceContext` so surfaces are drawn straight with D2D.
    pub fn create() -> Option<Devices> {
        let d3d = make_d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|| make_d3d(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice = d3d.cast().ok()?;

        let factory: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok()?;
        let d2d: ID2D1Device = unsafe { factory.CreateDevice(&dxgi) }.ok()?;

        // IDCompositionDevice from the D2D device, then the desktop device (CreateTargetForHwnd + SetRoot live there).
        let base: IDCompositionDevice = unsafe { DCompositionCreateDevice3(&d2d) }.ok()?;
        let dcomp: IDCompositionDesktopDevice = base.cast().ok()?;
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok()?;

        // COM may already be initialized on the UI thread (S_FALSE or RPC_E_CHANGED_MODE); either way WIC works.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();

        Some(Devices { _d3d: d3d, _d2d: d2d, dcomp, dw, wic })
    }

    /// Flushes the pending visual-tree changes to the compositor (one call per batch of updates).
    pub fn commit(&self) -> bool {
        unsafe { self.dcomp.Commit() }.is_ok()
    }
}

fn make_d3d(kind: D3D_DRIVER_TYPE) -> Option<ID3D11Device> {
    let mut device: Option<ID3D11Device> = None;
    let hr = unsafe {
        D3D11CreateDevice(
            None,
            kind,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )
    };
    hr.ok().and(device)
}
