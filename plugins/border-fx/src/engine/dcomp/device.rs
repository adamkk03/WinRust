//! The shared GPU devices and tiny surface caches BorderFX's DirectComposition engine draws with, created once and
//! held on the UI thread.
//!
//! Sharing 4x4 solid tiles and 9-slice ring corner surfaces across EVERY decorated window cuts border VRAM from
//! ~9 MB per window to ~4 KB for the entire desktop, and makes every resize a pure GPU transform + `Commit()`.

use super::bar_paint::{self, BarBgKey};
use super::ring::{self, RingAssets, RingKey};
use super::text;
use crate::look::Look;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::{D2D1CreateFactory, D2D1_FACTORY_TYPE_SINGLE_THREADED, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice3, IDCompositionDesktopDevice, IDCompositionDevice, IDCompositionSurface,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx};
use windows::core::Interface;
use windows_sys::Win32::Foundation::{POINT, RECT};

/// Size of the shared solid-colour tile scaled on the GPU for straight edges and title-bar fills.
pub const SOLID_TEX: i32 = 4;

const MAX_CACHE: usize = 72;

/// The devices and tiny shared surface caches used by every decorated window.
pub struct Devices {
    _d3d: ID3D11Device,
    _d2d: ID2D1Device,
    pub dcomp: IDCompositionDesktopDevice,
    pub dw: IDWriteFactory,
    pub wic: Option<IWICImagingFactory>,
    solids: HashMap<u32, IDCompositionSurface>,
    rings: HashMap<RingKey, RingAssets>,
    bar_bgs: HashMap<BarBgKey, IDCompositionSurface>,
}

impl Devices {
    /// Builds the device stack, trying the GPU first and falling back to the WARP software renderer.
    pub fn create() -> Option<Devices> {
        let d3d = make_d3d(D3D_DRIVER_TYPE_HARDWARE).or_else(|| make_d3d(D3D_DRIVER_TYPE_WARP))?;
        let dxgi: IDXGIDevice = d3d.cast().ok()?;

        let factory: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }.ok()?;
        let d2d: ID2D1Device = unsafe { factory.CreateDevice(&dxgi) }.ok()?;

        let base: IDCompositionDevice = unsafe { DCompositionCreateDevice3(&d2d) }.ok()?;
        let dcomp: IDCompositionDesktopDevice = base.cast().ok()?;
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.ok()?;

        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let wic = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();

        Some(Devices { _d3d: d3d, _d2d: d2d, dcomp, dw, wic, solids: HashMap::new(), rings: HashMap::new(), bar_bgs: HashMap::new() })
    }

    /// Returns a cached 4x4 solid-colour surface (64 bytes VRAM, shared across all windows).
    pub fn solid(&mut self, argb: u32) -> Option<IDCompositionSurface> {
        if let Some(s) = self.solids.get(&argb) {
            return Some(s.clone());
        }
        if self.solids.len() >= MAX_CACHE {
            self.solids.clear();
        }
        let surf = make_solid(&self.dcomp, argb)?;
        self.solids.insert(argb, surf.clone());
        Some(surf)
    }

    /// Returns cached 9-slice corner + edge surfaces for `look` (shared across all windows).
    pub fn ring_assets(&mut self, look: Look) -> Option<RingAssets> {
        let key = RingKey::from(&look);
        if let Some(a) = self.rings.get(&key) {
            return Some(a.clone());
        }
        if self.rings.len() >= MAX_CACHE {
            self.rings.clear();
        }
        let assets = ring::build_assets(&self.dcomp, &look)?;
        self.rings.insert(key, assets.clone());
        Some(assets)
    }

    /// Returns a cached clamp-padded styled title-bar background surface (16 KB VRAM, shared across all windows).
    pub fn bar_bg(&mut self, key: BarBgKey) -> Option<IDCompositionSurface> {
        if let Some(s) = self.bar_bgs.get(&key) {
            return Some(s.clone());
        }
        if self.bar_bgs.len() >= MAX_CACHE {
            self.bar_bgs.clear();
        }
        let surf = bar_paint::build(&self.dcomp, key)?;
        self.bar_bgs.insert(key, surf.clone());
        Some(surf)
    }

    /// Flushes all pending visual-tree changes to DWM in a single atomic commit.
    pub fn commit(&self) -> bool {
        unsafe { self.dcomp.Commit() }.is_ok()
    }
}

fn make_solid(dcomp: &IDCompositionDesktopDevice, argb: u32) -> Option<IDCompositionSurface> {
    let make = || -> windows::core::Result<IDCompositionSurface> {
        let surf = unsafe {
            dcomp.CreateSurface(SOLID_TEX as u32, SOLID_TEX as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)
        }?;
        let update = RECT { left: 0, top: 0, right: SOLID_TEX, bottom: SOLID_TEX };
        let mut off = POINT { x: 0, y: 0 };
        let dc: ID2D1DeviceContext =
            unsafe { surf.BeginDraw(Some(&update as *const _ as *const _), &mut off as *mut _ as *mut _) }?;
        unsafe { dc.Clear(Some(&text::color(argb))) };
        unsafe { surf.EndDraw() }?;
        Ok(surf)
    };
    make().ok()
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
