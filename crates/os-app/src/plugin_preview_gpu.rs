// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Capture the disposable editor window, including GPU-composited content.
use crate::plugin_artwork::Image;
use windows::{
    core::{factory, Interface, Result},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{Direct3D::D3D_DRIVER_TYPE_HARDWARE, Direct3D11::*, Dxgi::IDXGIDevice},
        System::WinRT::{Direct3D11::*, Graphics::Capture::IGraphicsCaptureItemInterop},
    },
};

pub(super) struct EditorCapture {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

impl EditorCapture {
    pub(super) fn open(window: HWND) -> Result<Self> {
        unsafe {
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.unwrap();
            let context = context.unwrap();
            let dxgi: IDXGIDevice = device.cast()?;
            let capture_device: IDirect3DDevice =
                CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(window)?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &capture_device,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                1,
                item.Size()?,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(false)?;
            session.StartCapture()?;
            Ok(Self {
                device,
                context,
                pool,
                session,
            })
        }
    }

    pub(super) fn frame(&self) -> Result<Option<Image>> {
        let frame = self.pool.TryGetNextFrame()?;
        let size = frame.ContentSize()?;
        if !(32..=4096).contains(&size.Width) || !(24..=4096).contains(&size.Height) {
            return Ok(None);
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        unsafe {
            let surface: ID3D11Texture2D = access.GetInterface()?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            surface.GetDesc(&mut desc);
            let w = size.Width as usize;
            let h = size.Height as usize;
            if desc.Width < w as u32 || desc.Height < h as u32 {
                return Ok(None);
            }
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.MiscFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            let mut texture = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture = texture.unwrap();
            self.context.CopyResource(&texture, &surface);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&texture, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let mut pixels = Vec::with_capacity(w * h);
            if !mapped.pData.is_null() && mapped.RowPitch as usize >= w * 4 {
                for y in 0..h {
                    let row = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                    pixels.extend_from_slice(std::slice::from_raw_parts(row.cast::<u32>(), w));
                }
            }
            self.context.Unmap(&texture, 0);
            frame.Close()?;
            Ok(Some((w, h, pixels)))
        }
    }
}

impl Drop for EditorCapture {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
