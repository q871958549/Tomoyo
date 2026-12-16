//! Windows clipboard DIB <-> PNG codec helpers (100% lock-free outside `OpenClipboard`).

use super::clipboard_win::{open_clipboard_owned, set_clipboard_text};
use base64::Engine;
#[cfg(windows)]
use std::sync::atomic::{AtomicU64, Ordering};
use tomoyo_core::pixel_contract::{
    audit_master_downscale, master_plan, MAX_MASTER_EDGE, MAX_MASTER_PIXELS,
};

#[cfg(windows)]
static CLIP_IMG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
fn write_bytes_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("clip");
    let seq = CLIP_IMG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{fname}.{}.{seq}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    match std::fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            if path.is_file() { Ok(()) } else { Err(e) }
        }
    }
}

#[cfg(windows)]
fn cache_rgba_png_atomic(w: u32, h: u32, rgba: Vec<u8>) -> Option<(String, u32, u32, String)> {
    let plan = master_plan(w, h);
    let (out_w, out_h, out_rgba) = if plan.scaled {
        let resized = tomoyo_core::image_decode::resize_rgba_bilinear(
            &tomoyo_core::image_decode::DecodedImage { width: w, height: h, rgba },
            plan.width,
            plan.height,
        );
        audit_master_downscale("clipboard_win_img", (w, h), (resized.width, resized.height));
        (resized.width, resized.height, resized.rgba)
    } else {
        (w, h, rgba)
    };
    let digest16 = hash_rgba16(out_w, out_h, &out_rgba);
    let path = cached_image_path(&digest16);
    if !path.is_file() {
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, out_w, out_h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::Fast);
            enc.write_header().ok()?.write_image_data(&out_rgba).ok()?;
        }
        write_bytes_atomic(&path, &png_bytes).ok()?;
    }
    Some((path.to_string_lossy().into_owned(), out_w, out_h, digest16))
}

#[cfg(windows)]
fn hash_rgba16(w: u32, h: u32, rgba: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(w.to_le_bytes());
    hasher.update(h.to_le_bytes());
    hasher.update(rgba);
    hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect()
}

#[cfg(windows)]
fn cached_image_path(digest16: &str) -> std::path::PathBuf {
    let dir = tomoyo_core::data_dir().join("clipboard-images");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("img_{digest16}.png"))
}

/// Decodes raw `CF_DIB` / `CF_DIBV5` bytes outside `OpenClipboard` into an atomic PNG cache file.
#[cfg(windows)]
pub fn decode_and_cache_dib_bytes(raw_dib: &[u8]) -> Option<(String, u32, u32, String)> {
    use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    if raw_dib.len() < hdr_size || raw_dib.len() > 64 * 1024 * 1024 {
        tracing::warn!(bytes = raw_dib.len(), "Skipped out-of-range CF_DIB clipboard payload");
        return None;
    }
    let Some((w, h, rgba)) = decode_dib_slice(raw_dib, hdr_size) else {
        tracing::warn!(bytes = raw_dib.len(), "Failed to decode clipboard CF_DIB/CF_DIBV5 bitmap");
        return None;
    };
    cache_rgba_png_atomic(w, h, rgba)
}

/// Caches a raw clipboard `"PNG"` payload outside `OpenClipboard`, downscaling only if exceeding `pixel_contract`.
#[cfg(windows)]
pub fn cache_png_bytes(raw_png: &[u8]) -> Option<(String, u32, u32, String)> {
    if raw_png.is_empty() || raw_png.len() > 64 * 1024 * 1024 {
        tracing::warn!(bytes = raw_png.len(), "Skipped out-of-range PNG clipboard payload");
        return None;
    }
    let Some((w, h, rgba)) = decode_png_reader_rgba(std::io::Cursor::new(raw_png)) else {
        tracing::warn!(bytes = raw_png.len(), "Failed to decode clipboard PNG payload");
        return None;
    };
    if master_plan(w, h).is_identity() {
        let digest16 = hash_rgba16(w, h, &rgba);
        let path = cached_image_path(&digest16);
        if !path.is_file() {
            write_bytes_atomic(&path, raw_png).ok()?;
        }
        Some((path.to_string_lossy().into_owned(), w, h, digest16))
    } else {
        cache_rgba_png_atomic(w, h, rgba)
    }
}

#[cfg(windows)]
#[inline]
fn extract_bitfield_channel(px: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = mask.count_ones();
    let val = (px & mask) >> shift;
    if bits >= 8 { (val >> (bits - 8)) as u8 } else { ((val * 255) / ((1u32 << bits) - 1).max(1)) as u8 }
}

#[cfg(windows)]
fn decode_dib_slice(slice: &[u8], hdr_size: usize) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_BITFIELDS, BI_RGB};
    if slice.len() < hdr_size {
        return None;
    }
    let mut hdr = BITMAPINFOHEADER::default();
    unsafe { std::ptr::copy_nonoverlapping(slice.as_ptr(), &mut hdr as *mut _ as *mut u8, hdr_size); }
    let bi_size = hdr.biSize as usize;
    if bi_size < hdr_size || bi_size > slice.len() || hdr.biWidth <= 0 || hdr.biHeight == 0 {
        return None;
    }
    let (w, h, bpp) = (hdr.biWidth as u32, hdr.biHeight.unsigned_abs(), hdr.biBitCount);
    if w > MAX_MASTER_EDGE || h > MAX_MASTER_EDGE || (w as u64) * (h as u64) > MAX_MASTER_PIXELS || (bpp != 24 && bpp != 32) {
        return None;
    }
    if hdr.biCompression != BI_RGB.0 && hdr.biCompression != BI_BITFIELDS.0 {
        return None;
    }

    let is_bf = hdr.biCompression == BI_BITFIELDS.0;
    let extra_masks = if is_bf && bi_size == hdr_size { 12 } else { 0 };
    let pixel_offset = bi_size.saturating_add(extra_masks).saturating_add((hdr.biClrUsed as usize).saturating_mul(4));
    let stride = ((w as usize) * (bpp as usize)).div_ceil(32) * 4;
    let needed = pixel_offset.checked_add(stride.checked_mul(h as usize)?)?;
    if needed > slice.len() {
        return None;
    }

    let mut masks = (0x00FF_0000u32, 0x0000_FF00u32, 0x0000_00FFu32, 0xFF00_0000u32);
    if is_bf && slice.len() >= hdr_size + 12 {
        let rd = |off: usize| u32::from_le_bytes(slice[off..off + 4].try_into().unwrap_or([0; 4]));
        masks.0 = rd(hdr_size);
        masks.1 = rd(hdr_size + 4);
        masks.2 = rd(hdr_size + 8);
        masks.3 = if bi_size >= 56 && slice.len() >= hdr_size + 16 { rd(hdr_size + 12) } else { 0 };
    }
    let std_bgra = masks.0 == 0x00FF_0000 && masks.1 == 0x0000_FF00 && masks.2 == 0x0000_00FF;
    let pixels = &slice[pixel_offset..needed];
    let top_down = hdr.biHeight < 0;
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    let mut any_alpha = false;
    for y in 0..h as usize {
        let src_y = if top_down { y } else { (h as usize) - 1 - y };
        let src = &pixels[src_y * stride..(src_y + 1) * stride];
        let dst = &mut rgba[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
        if bpp == 32 && std_bgra {
            for x in 0..w as usize {
                let s = x * 4;
                if src[s + 3] != 0 { any_alpha = true; }
                dst[s] = src[s + 2]; dst[s + 1] = src[s + 1]; dst[s + 2] = src[s]; dst[s + 3] = src[s + 3];
            }
        } else if bpp == 32 {
            for x in 0..w as usize {
                let s = x * 4;
                let px = u32::from_le_bytes([src[s], src[s + 1], src[s + 2], src[s + 3]]);
                let a = if masks.3 != 0 { extract_bitfield_channel(px, masks.3) } else { 255 };
                if a != 0 { any_alpha = true; }
                dst[s] = extract_bitfield_channel(px, masks.0);
                dst[s + 1] = extract_bitfield_channel(px, masks.1);
                dst[s + 2] = extract_bitfield_channel(px, masks.2);
                dst[s + 3] = a;
            }
        } else {
            for x in 0..w as usize {
                let (s, d) = (x * 3, x * 4);
                dst[d] = src[s + 2]; dst[d + 1] = src[s + 1]; dst[d + 2] = src[s]; dst[d + 3] = 255;
            }
        }
    }
    if bpp == 32 && !any_alpha {
        for px in rgba.as_chunks_mut::<4>().0 { px[3] = 255; }
    }
    Some((w, h, rgba))
}

/// Writes a PNG file back onto the Windows clipboard as a standard 32-bit `CF_DIB` bitmap.
#[cfg(windows)]
pub fn set_clipboard_image_from_png(path_str: &str) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_DIB;

    let Some((w, h, bgra)) = decode_png_to_bottom_up_bgra(path_str) else {
        return false;
    };
    let hdr = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: w as i32,
        biHeight: h as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: bgra.len() as u32,
        ..Default::default()
    };
    let hdr_size = std::mem::size_of::<BITMAPINFOHEADER>();
    unsafe {
        if !open_clipboard_owned(4) {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = match GlobalAlloc(GMEM_MOVEABLE, hdr_size + bgra.len()) {
            Ok(hmem) => {
                let ptr = GlobalLock(hmem) as *mut u8;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(&hdr as *const _ as *const u8, ptr, hdr_size);
                    std::ptr::copy_nonoverlapping(bgra.as_ptr(), ptr.add(hdr_size), bgra.len());
                    let _ = GlobalUnlock(hmem);
                    SetClipboardData(CF_DIB.0 as u32, Some(HANDLE(hmem.0))).is_ok()
                } else {
                    false
                }
            }
            Err(_) => false,
        };
        let _ = CloseClipboard();
        ok
    }
}

fn decode_png_reader_rgba<R: std::io::BufRead + std::io::Seek>(src: R) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(src);
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || w > MAX_MASTER_EDGE || h > MAX_MASTER_EDGE || (w as u64) * (h as u64) > MAX_MASTER_PIXELS {
        return None;
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..frame.buffer_size()];
    let mut rgba = vec![0u8; (w as usize) * (h as usize) * 4];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let (r, g, b, a) = match frame.color_type {
                png::ColorType::Rgba => {
                    let i = (y * w as usize + x) * 4;
                    (raw[i], raw[i + 1], raw[i + 2], raw[i + 3])
                }
                png::ColorType::Rgb => {
                    let i = (y * w as usize + x) * 3;
                    (raw[i], raw[i + 1], raw[i + 2], 255)
                }
                png::ColorType::GrayscaleAlpha => {
                    let i = (y * w as usize + x) * 2;
                    (raw[i], raw[i], raw[i], raw[i + 1])
                }
                png::ColorType::Grayscale => {
                    let v = raw[y * w as usize + x];
                    (v, v, v, 255)
                }
                _ => (0, 0, 0, 255),
            };
            let d = (y * w as usize + x) * 4;
            rgba[d] = r; rgba[d + 1] = g; rgba[d + 2] = b; rgba[d + 3] = a;
        }
    }
    Some((w, h, rgba))
}

fn decode_png_to_bottom_up_bgra(path_str: &str) -> Option<(u32, u32, Vec<u8>)> {
    let file = std::fs::File::open(path_str).ok()?;
    let (w, h, rgba) = decode_png_reader_rgba(std::io::BufReader::new(file))?;
    let mut bgra = vec![0u8; rgba.len()];
    for y in 0..h as usize {
        let dst_y = (h as usize) - 1 - y;
        let src = &rgba[y * (w as usize) * 4..(y + 1) * (w as usize) * 4];
        let dst = &mut bgra[dst_y * (w as usize) * 4..(dst_y + 1) * (w as usize) * 4];
        for (s, d) in src.as_chunks::<4>().0.iter().zip(dst.as_chunks_mut::<4>().0.iter_mut()) {
            d[0] = s[2]; d[1] = s[1]; d[2] = s[0]; d[3] = s[3];
        }
    }
    Some((w, h, bgra))
}

/// Lazily reads & Base64-encodes a PNG image (max 4 MB) into the clipboard only on user execution.
pub fn copy_image_as_base64_uri(path_str: &str) -> Result<usize, String> {
    let meta = std::fs::metadata(path_str).map_err(|e| format!("无法读取图片: {e}"))?;
    if meta.len() > 4 * 1024 * 1024 {
        return Err("图片超过 4 MB 上限，拒绝编码为 Base64".into());
    }
    let bytes = std::fs::read(path_str).map_err(|e| format!("读取失败: {e}"))?;
    let uri = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    );
    let len = uri.len();
    if set_clipboard_text(&uri) {
        Ok(len)
    } else {
        Err("写入剪贴板失败".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn tall_dib_and_v5_bitfields_decode_without_4096_drop() {
        let hdr_sz = std::mem::size_of::<windows::Win32::Graphics::Gdi::BITMAPINFOHEADER>();
        // 1) Tall 8x5000 32bpp BI_RGB DIB
        let (w, h) = (8u32, 5000u32);
        let mut dib = vec![0u8; hdr_sz + (w as usize) * (h as usize) * 4];
        dib[0..4].copy_from_slice(&(hdr_sz as u32).to_le_bytes());
        dib[4..8].copy_from_slice(&(w as i32).to_le_bytes());
        dib[8..12].copy_from_slice(&(-(h as i32)).to_le_bytes());
        dib[12..14].copy_from_slice(&1u16.to_le_bytes());
        dib[14..16].copy_from_slice(&32u16.to_le_bytes());
        dib[hdr_sz..hdr_sz + 4].copy_from_slice(&[10, 20, 30, 255]); // B,G,R,A
        let (dw, dh, rgba) = decode_dib_slice(&dib, hdr_sz).expect("tall DIB >4096px should decode");
        assert_eq!((dw, dh), (8, 5000));
        assert_eq!(&rgba[..4], &[30, 20, 10, 255]);

        // 2) BITMAPV5HEADER (biSize=124) with RGBA BI_BITFIELDS masks
        let v5_sz = 124usize;
        let mut v5 = vec![0u8; v5_sz + 4];
        v5[0..4].copy_from_slice(&(v5_sz as u32).to_le_bytes());
        v5[4..8].copy_from_slice(&1i32.to_le_bytes());
        v5[8..12].copy_from_slice(&1i32.to_le_bytes());
        v5[12..14].copy_from_slice(&1u16.to_le_bytes());
        v5[14..16].copy_from_slice(&32u16.to_le_bytes());
        v5[16..20].copy_from_slice(&3u32.to_le_bytes()); // BI_BITFIELDS
        v5[40..44].copy_from_slice(&0x0000_00FFu32.to_le_bytes()); // R
        v5[44..48].copy_from_slice(&0x0000_FF00u32.to_le_bytes()); // G
        v5[48..52].copy_from_slice(&0x00FF_0000u32.to_le_bytes()); // B
        v5[52..56].copy_from_slice(&0xFF00_0000u32.to_le_bytes()); // A
        v5[v5_sz..v5_sz + 4].copy_from_slice(&[0x11, 0x22, 0x33, 0xFF]); // LE: R=11,G=22,B=33,A=FF
        let (_, _, rgba5) = decode_dib_slice(&v5, hdr_sz).expect("V5 BI_BITFIELDS should decode");
        assert_eq!(&rgba5[..4], &[0x11, 0x22, 0x33, 0xFF]);

        // 3) PNG decode + atomic write round-trip
        let mut raw_png = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut raw_png, 1, 1);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().unwrap().write_image_data(&[9, 8, 7, 255]).unwrap();
        }
        let (pw, ph, prgba) = decode_png_reader_rgba(std::io::Cursor::new(&raw_png)).unwrap();
        assert_eq!((pw, ph, &prgba[..]), (1, 1, &[9, 8, 7, 255][..]));
        let tmp = std::env::temp_dir().join(format!("tomoyo_clip_test_{}.png", std::process::id()));
        write_bytes_atomic(&tmp, &raw_png).unwrap();
        assert_eq!(std::fs::read(&tmp).unwrap(), raw_png);
        let _ = std::fs::remove_file(&tmp);
    }
}
