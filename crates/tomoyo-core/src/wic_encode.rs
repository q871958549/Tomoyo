//! Zero-dependency Windows Imaging Component (WIC) JPEG encoder for 32-bit BGRA buffers.

use std::path::Path;

struct ComGuard(bool);

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

/// Encodes a top-down 32-bit BGRA buffer to a standard baseline JPEG file via Windows WIC.
#[cfg(windows)]
pub fn save_bgra_as_jpeg(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
        IWICImagingFactory, WICBitmapEncoderNoCache,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };

    if width == 0 || height == 0 {
        return Err("empty image".into());
    }
    let expected = (width as usize) * (height as usize) * 4;
    if bgra.len() < expected {
        return Err("short BGRA buffer".into());
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let stride24 = (width as usize * 3 + 3) & !3;
    let mut bgr24 = vec![0u8; stride24 * (height as usize)];
    for y in 0..(height as usize) {
        let srow = &bgra[y * (width as usize) * 4..(y + 1) * (width as usize) * 4];
        let drow = &mut bgr24[y * stride24..y * stride24 + (width as usize) * 3];
        for (px, dst) in srow.as_chunks::<4>().0.iter().zip(drow.as_chunks_mut::<3>().0.iter_mut()) {
            dst[0] = px[0];
            dst[1] = px[1];
            dst[2] = px[2];
        }
    }

    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _com = ComGuard(hr.is_ok());

        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC factory: {e}"))?;
        let stream = factory
            .CreateStream()
            .map_err(|e| format!("WIC CreateStream: {e}"))?;
        let path_w = HSTRING::from(path.to_string_lossy().as_ref());
        stream
            .InitializeFromFilename(&path_w, GENERIC_WRITE.0)
            .map_err(|e| format!("WIC open output: {e}"))?;

        let encoder = factory
            .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
            .map_err(|e| format!("WIC JPEG encoder: {e}"))?;
        encoder
            .Initialize(&stream, WICBitmapEncoderNoCache)
            .map_err(|e| format!("WIC encoder init: {e}"))?;

        let mut frame = None;
        encoder
            .CreateNewFrame(&mut frame, std::ptr::null_mut())
            .map_err(|e| format!("WIC CreateNewFrame: {e}"))?;
        let frame = frame.ok_or_else(|| "WIC missing frame".to_string())?;
        frame
            .Initialize(None)
            .map_err(|e| format!("WIC frame init: {e}"))?;
        frame
            .SetSize(width, height)
            .map_err(|e| format!("WIC SetSize: {e}"))?;
        let mut pf = GUID_WICPixelFormat24bppBGR;
        frame
            .SetPixelFormat(&mut pf)
            .map_err(|e| format!("WIC SetPixelFormat: {e}"))?;
        frame
            .WritePixels(height, stride24 as u32, &bgr24)
            .map_err(|e| format!("WIC WritePixels: {e}"))?;
        frame.Commit().map_err(|e| format!("WIC frame commit: {e}"))?;
        encoder.Commit().map_err(|e| format!("WIC encoder commit: {e}"))?;
    }
    Ok(())
}
