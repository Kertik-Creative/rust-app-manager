use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL};

use crate::platform::{to_wide_null, StaComGuard};

/// Extracted icon pixel data in premultiplied BGRA format suitable for Direct2D bitmaps.
pub struct ExtractedIcon {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// Decodes a PNG (or ICO/BMP/JPEG) image file into premultiplied BGRA via WIC.
pub fn decode_png_icon(path: &Path) -> Option<ExtractedIcon> {
    if !path.exists() {
        return None;
    }
    let _com = StaComGuard::new();
    let factory: IWICImagingFactory =
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()? };
    let wide = to_wide_null(path.as_os_str());
    let decoder = unsafe {
        factory
            .CreateDecoderFromFilename(
                PCWSTR(wide.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnLoad,
            )
            .ok()?
    };
    let frame = unsafe { decoder.GetFrame(0).ok()? };
    let converter = unsafe { factory.CreateFormatConverter().ok()? };
    unsafe {
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
    }
    let mut w = 0u32;
    let mut h = 0u32;
    unsafe {
        converter.GetSize(&mut w, &mut h).ok()?;
    }
    if w == 0 || h == 0 || w > 1024 || h > 1024 {
        return None;
    }
    let stride = w * 4;
    let mut bgra = vec![0u8; (stride * h) as usize];
    unsafe {
        converter.CopyPixels(std::ptr::null(), stride, &mut bgra).ok()?;
    }
    Some(ExtractedIcon {
        width: w,
        height: h,
        bgra,
    })
}

/// Extracts the shell icon for an `.exe`, `.lnk`, or `.ico` file and renders it into
/// a `size × size` premultiplied BGRA buffer (suitable for `ID2D1Bitmap`).
pub fn extract_file_icon(path: &Path, size: u32) -> Option<ExtractedIcon> {
    if !path.exists() {
        return None;
    }
    let wide = to_wide_null(path.as_os_str());
    let mut shfi = SHFILEINFOW::default();
    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        )
    };
    if res == 0 || shfi.hIcon.is_invalid() {
        return None;
    }
    let hicon = shfi.hIcon;

    let result = unsafe {
        let hdc = CreateCompatibleDC(None);
        if hdc.is_invalid() {
            let _ = DestroyIcon(hicon);
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits_ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(hbmp) = CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
        else {
            let _ = DeleteDC(hdc);
            let _ = DestroyIcon(hicon);
            return None;
        };
        if bits_ptr.is_null() {
            let _ = DeleteObject(hbmp.into());
            let _ = DeleteDC(hdc);
            let _ = DestroyIcon(hicon);
            return None;
        }

        let byte_len = (size * size * 4) as usize;
        std::ptr::write_bytes(bits_ptr.cast::<u8>(), 0, byte_len);

        let old = SelectObject(hdc, hbmp.into());
        let drawn = DrawIconEx(
            hdc,
            0,
            0,
            hicon,
            size as i32,
            size as i32,
            0,
            None,
            DI_NORMAL,
        )
        .is_ok();
        let mut bgra = Vec::new();
        if drawn {
            bgra = std::slice::from_raw_parts(bits_ptr.cast::<u8>(), byte_len).to_vec();
            // Ensure non-empty alpha; legacy icons sometimes leave alpha=0.
            let any_alpha = bgra.chunks_exact(4).any(|p| p[3] != 0);
            if any_alpha {
                // Convert straight alpha to premultiplied alpha for D2D1_ALPHA_MODE_PREMULTIPLIED.
                for p in bgra.chunks_exact_mut(4) {
                    let a = p[3] as u16;
                    p[0] = ((p[0] as u16 * a + 127) / 255) as u8;
                    p[1] = ((p[1] as u16 * a + 127) / 255) as u8;
                    p[2] = ((p[2] as u16 * a + 127) / 255) as u8;
                }
            }
        }
        let _ = SelectObject(hdc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(hdc);
        let _ = DestroyIcon(hicon);

        if drawn && bgra.chunks_exact(4).any(|p| p[3] != 0) {
            Some(ExtractedIcon {
                width: size,
                height: size,
                bgra,
            })
        } else {
            None
        }
    };
    result
}
