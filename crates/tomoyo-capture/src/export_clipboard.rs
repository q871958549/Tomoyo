//! Win32 clipboard (`CF_DIB` / `CF_UNICODETEXT`) read & write helpers for `tomoyo-capture`.

use tomoyo_core::pixel_contract::{MAX_MASTER_EDGE, MAX_MASTER_PIXELS};

#[cfg(windows)]
fn open_clipboard_with_retry() -> Result<(), String> {
    use windows::Win32::System::DataExchange::OpenClipboard;
    for attempt in 0..8 {
        if unsafe { OpenClipboard(None) }.is_ok() {
            return Ok(());
        }
        if attempt < 7 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    Err("OpenClipboard failed".into())
}

#[cfg(windows)]
pub fn copy_bgra_to_clipboard(width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    let row_bytes = (width as usize) * 4;
    let total = hdr_size + row_bytes * (height as usize);
    let bmi = BITMAPINFOHEADER {
        biSize: hdr_size as u32,
        biWidth: width as i32,
        biHeight: height as i32, // bottom-up standard CF_DIB for maximum app compatibility
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: (row_bytes * height as usize) as u32,
        ..Default::default()
    };

    open_clipboard_with_retry()?;
    unsafe {
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, total) else {
            let _ = CloseClipboard();
            return Err("GlobalAlloc CF_DIB failed".into());
        };
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(&bmi as *const _ as *const u8, ptr, hdr_size);
        let dst_pixels = std::slice::from_raw_parts_mut(ptr.add(hdr_size), row_bytes * height as usize);
        for y in 0..(height as usize) {
            let src_y = (height as usize - 1) - y;
            let src = &bgra[src_y * row_bytes..(src_y + 1) * row_bytes];
            dst_pixels[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src);
        }
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(8, Some(HANDLE(hmem.0))).is_ok(); // CF_DIB = 8
        let _ = CloseClipboard();
        if ok { Ok(()) } else { Err("SetClipboardData(CF_DIB) failed".into()) }
    }
}

#[cfg(windows)]
pub fn copy_text_to_clipboard(text: &str) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    if open_clipboard_with_retry().is_err() {
        return;
    }
    unsafe {
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(13, Some(HANDLE(hmem.0))); // CF_UNICODETEXT = 13
            }
        }
        let _ = CloseClipboard();
    }
}

#[cfg(windows)]
pub fn read_clipboard_image_bgra() -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    unsafe {
        if IsClipboardFormatAvailable(8).is_err() {
            return None;
        }
        if open_clipboard_with_retry().is_err() {
            return None;
        }
        let res = (|| -> Option<(u32, u32, Vec<u8>)> {
            let h = GetClipboardData(8).ok()?;
            let hg = HGLOBAL(h.0);
            let total = GlobalSize(hg);
            let min_hdr = std::mem::size_of::<BITMAPINFOHEADER>();
            if total < min_hdr {
                return None;
            }
            let ptr = GlobalLock(hg) as *const u8;
            if ptr.is_null() {
                return None;
            }
            let hdr = &*(ptr as *const BITMAPINFOHEADER);
            let w = hdr.biWidth.unsigned_abs();
            let h_px = hdr.biHeight.unsigned_abs();
            let bpp = hdr.biBitCount as usize;
            let top_down = hdr.biHeight < 0;
            let pixels = (w as u64) * (h_px as u64);
            let out = if (bpp == 24 || bpp == 32)
                && w > 0
                && h_px > 0
                && w <= MAX_MASTER_EDGE
                && h_px <= MAX_MASTER_EDGE
                && pixels <= MAX_MASTER_PIXELS
            {
                let mut offset = hdr.biSize as usize;
                if hdr.biCompression == 3 && hdr.biSize == 40 {
                    offset += 12;
                }
                let src_stride = (w as usize * bpp).div_ceil(32) * 4;
                if offset + src_stride * (h_px as usize) <= total {
                    let pixels = std::slice::from_raw_parts(ptr.add(offset), src_stride * (h_px as usize));
                    let mut bgra = vec![0u8; (w as usize) * (h_px as usize) * 4];
                    for y in 0..(h_px as usize) {
                        let sy = if top_down { y } else { (h_px as usize - 1) - y };
                        let row = &pixels[sy * src_stride..(sy + 1) * src_stride];
                        for x in 0..(w as usize) {
                            let s = x * (bpp / 8);
                            let d = (y * (w as usize) + x) * 4;
                            bgra[d] = row[s];
                            bgra[d + 1] = row[s + 1];
                            bgra[d + 2] = row[s + 2];
                            bgra[d + 3] = 255;
                        }
                    }
                    Some((w, h_px, bgra))
                } else {
                    None
                }
            } else {
                None
            };
            let _ = GlobalUnlock(hg);
            out
        })();
        let _ = CloseClipboard();
        res
    }
}
