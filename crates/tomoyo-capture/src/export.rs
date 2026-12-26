#![cfg_attr(not(windows), allow(dead_code))]

//! Image persistence (`PNG / JPEG / BMP`), compact local wall-clock timestamps, & handoff re-exports.

use std::io::Write;
use std::path::{Path, PathBuf};
use tomoyo_core::data_dir;

#[cfg(windows)]
pub use crate::export_clipboard::{
    copy_bgra_to_clipboard, copy_text_to_clipboard, read_clipboard_image_bgra,
};
#[cfg(any(windows, target_os = "linux"))]
pub use crate::export_handoff::{handoff_ocr_copy_direct, handoff_to_ocr_or_translate};
#[cfg(target_os = "linux")]
pub use crate::export_handoff::handoff_text_to_translator;
#[cfg(windows)]
pub use crate::export_handoff::spawn_translate_hybrid_viewer;
#[cfg(target_os = "linux")]
pub use crate::linux_clip::{
    copy_bgra_to_clipboard, copy_text_to_clipboard, read_clipboard_image_bgra,
};

#[cfg(target_os = "linux")]
pub(crate) fn local_timestamp_compact(with_ms: bool) -> String {
    use std::ffi::{c_char, c_int};
    unsafe extern "C" {
        fn tomoyo_cap_local_timestamp(with_ms: c_int, out: *mut c_char, cap: usize) -> c_int;
    }
    let mut buf = [0u8; 32];
    let n = unsafe {
        tomoyo_cap_local_timestamp(c_int::from(with_ms), buf.as_mut_ptr().cast(), buf.len())
    };
    if n > 0 && (n as usize) < buf.len() {
        return String::from_utf8_lossy(&buf[..n as usize]).into_owned();
    }
    "19700101_000000".into()
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn local_timestamp_compact(with_ms: bool) -> String {
    use chrono::{Datelike, Local, Timelike};
    let n = Local::now();
    let (y, m, d, hh, mm, ss) = (n.year(), n.month(), n.day(), n.hour(), n.minute(), n.second());
    if with_ms {
        format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}_{:03}", n.timestamp_subsec_millis() % 1000)
    } else {
        format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}")
    }
}

pub fn default_save_dir(custom_dir: &str) -> PathBuf {
    let dir = if !custom_dir.trim().is_empty() && Path::new(custom_dir.trim()).is_dir() {
        PathBuf::from(custom_dir.trim())
    } else if cfg!(target_os = "linux") {
        std::env::var_os("XDG_PICTURES_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Pictures")))
            .map(|p| p.join("Tomoyo"))
            .unwrap_or_else(|| data_dir().join("screenshots"))
    } else if let Ok(profile) = std::env::var("USERPROFILE") {
        PathBuf::from(profile).join("Pictures").join("Tomoyo")
    } else {
        data_dir().join("screenshots")
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[cfg_attr(windows, allow(dead_code))]
pub fn default_save_path(custom_dir: &str) -> PathBuf {
    let dir = default_save_dir(custom_dir);
    let ts = local_timestamp_compact(false);
    dir.join(format!("Tomoyo_{ts}.png"))
}

pub(crate) fn write_rgba_png_to(w: &mut dyn Write, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let mut enc = png::Encoder::new(w, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
    writer.write_image_data(rgba).map_err(|e| format!("png data: {e}"))
}

pub(crate) fn write_bgra_png_to(
    w: &mut dyn Write, width: u32, height: u32, bgra: &[u8], preserve_alpha: bool, fast: bool,
) -> Result<(), String> {
    let mut enc = png::Encoder::new(w, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    if fast { enc.set_compression(png::Compression::Fast); }
    let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
    let mut stream = writer.stream_writer().map_err(|e| format!("png stream: {e}"))?;
    let row_bytes = (width as usize) * 4;
    let mut row = vec![0u8; row_bytes];
    for y in 0..(height as usize) {
        let src_row = &bgra[y * row_bytes..(y + 1) * row_bytes];
        for (src, dst) in src_row.as_chunks::<4>().0.iter().zip(row.as_chunks_mut::<4>().0.iter_mut()) {
            *dst = [src[2], src[1], src[0], if preserve_alpha { src[3] } else { 255 }];
        }
        stream.write_all(&row).map_err(|e| format!("png row: {e}"))?;
    }
    stream.finish().map_err(|e| format!("png finish: {e}"))
}

pub fn save_bgra_as_png(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let file = std::fs::File::create(path).map_err(|e| format!("create png: {e}"))?;
    let mut bw = std::io::BufWriter::new(file);
    write_bgra_png_to(&mut bw, width, height, bgra, false, false)?;
    bw.flush().map_err(|e| format!("flush png: {e}"))
}

/// Pure-Rust 24-bit uncompressed BMP encoder (4-byte aligned bottom-up BGR rows).
pub fn save_bgra_as_bmp(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    if width == 0 || height == 0 || bgra.len() < (width as usize) * (height as usize) * 4 {
        return Err("invalid image buffer for BMP".into());
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let row_stride = (width as usize * 3 + 3) & !3;
    let img_bytes = row_stride * (height as usize);
    let file_size = 54 + img_bytes as u32;
    let mut out = Vec::with_capacity(file_size as usize);
    out.extend_from_slice(b"BM");
    for v in [file_size, 0, 54, 40, width, height] { out.extend_from_slice(&v.to_le_bytes()); }
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&(img_bytes as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);
    let pad = row_stride - (width as usize) * 3;
    for y in (0..(height as usize)).rev() {
        let row = &bgra[y * (width as usize) * 4..(y + 1) * (width as usize) * 4];
        for px in row.as_chunks::<4>().0 {
            out.extend_from_slice(&px[..3]);
        }
        out.extend(std::iter::repeat_n(0u8, pad));
    }
    let mut f = std::fs::File::create(path).map_err(|e| format!("create bmp: {e}"))?;
    f.write_all(&out).map_err(|e| format!("write bmp: {e}"))
}

/// Dispatches saving a BGRA buffer by destination path extension (`.jpg`/`.jpeg`, `.bmp`, or `.png`).
pub fn save_bgra_by_path(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg") {
        #[cfg(windows)]
        return tomoyo_core::wic_encode::save_bgra_as_jpeg(path, width, height, bgra);
        #[cfg(target_os = "linux")]
        return save_bgra_as_jpeg_linux(path, width, height, bgra);
        #[cfg(not(any(windows, target_os = "linux")))]
        return save_bgra_as_png(path, width, height, bgra);
    }
    if ext.eq_ignore_ascii_case("bmp") {
        return save_bgra_as_bmp(path, width, height, bgra);
    }
    save_bgra_as_png(path, width, height, bgra)
}

#[cfg(target_os = "linux")]
fn save_bgra_as_jpeg_linux(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    use std::ffi::{c_char, c_int, CString};
    unsafe extern "C" {
        fn tomoyo_cap_save_jpeg(path: *const c_char, bgra: *const u8, w: c_int, h: c_int, quality: c_int) -> c_int;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let cpath = CString::new(path.to_string_lossy().as_ref()).map_err(|e| format!("invalid path: {e}"))?;
    let ok = unsafe { tomoyo_cap_save_jpeg(cpath.as_ptr(), bgra.as_ptr(), width as c_int, height as c_int, 92) };
    if ok != 0 {
        Ok(())
    } else {
        Err(format!("Failed to save JPEG via GdkPixbuf: {}", path.display()))
    }
}

/// Decodes PNG bytes into BGRA pixels.
pub fn load_png_as_bgra(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let file = std::fs::File::open(path).map_err(|e| format!("open png: {e}"))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| format!("decode png info: {e}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size().unwrap_or(0)];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("decode png frame: {e}"))?;
    let (w, h) = (info.width, info.height);
    let mut bgra = Vec::with_capacity((w as usize) * (h as usize) * 4);
    match info.color_type {
        png::ColorType::Rgba => for px in buf[..info.buffer_size()].as_chunks::<4>().0 { bgra.extend_from_slice(&[px[2], px[1], px[0], 255]); },
        png::ColorType::Rgb => for px in buf[..info.buffer_size()].as_chunks::<3>().0 { bgra.extend_from_slice(&[px[2], px[1], px[0], 255]); },
        png::ColorType::GrayscaleAlpha => for px in buf[..info.buffer_size()].as_chunks::<2>().0 { bgra.extend_from_slice(&[px[0], px[0], px[0], 255]); },
        png::ColorType::Grayscale => for &g in &buf[..info.buffer_size()] { bgra.extend_from_slice(&[g, g, g, 255]); },
        _ => return Err("Unsupported PNG color layout".into()),
    }
    Ok((w, h, bgra))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_png_bmp_and_jpeg_cleanly_and_formats_timestamps() {
        let ts = local_timestamp_compact(false);
        let ts_ms = local_timestamp_compact(true);
        assert_eq!(ts.len(), 15);
        assert_eq!(ts_ms.len(), 19);

        let _gui_guard = crate::PROCESS_GUI_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tomoyo_exp_fmt_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let (w, h) = (17u32, 9u32);
        let bgra = vec![0x66u8; (w * h * 4) as usize];

        let png_p = dir.join("out.png");
        save_bgra_by_path(&png_p, w, h, &bgra).unwrap();
        assert_eq!(&std::fs::read(&png_p).unwrap()[..4], b"\x89PNG");

        let bmp_p = dir.join("out.bmp");
        save_bgra_by_path(&bmp_p, w, h, &bgra).unwrap();
        let bmp_raw = std::fs::read(&bmp_p).unwrap();
        assert_eq!(&bmp_raw[..2], b"BM");
        assert_eq!(bmp_raw.len(), 54 + (((w as usize * 3 + 3) & !3) * h as usize));

        #[cfg(any(windows, target_os = "linux"))]
        {
            let jpg_p = dir.join("out.jpg");
            save_bgra_by_path(&jpg_p, w, h, &bgra).unwrap();
            assert_eq!(&std::fs::read(&jpg_p).unwrap()[..2], &[0xFF, 0xD8]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
