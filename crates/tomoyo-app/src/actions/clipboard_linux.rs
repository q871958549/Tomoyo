//! Native Linux GTK3/GDK clipboard capture, image PNG storage, privacy guard & restore.

use base64::Engine;
use sha2::{Digest, Sha256};
use std::ffi::{c_char, c_int, CStr, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use tomoyo_core::image_decode::{resize_rgba_bilinear, DecodedImage};
use tomoyo_core::pixel_contract::{
    audit_master_downscale, master_plan, MAX_MASTER_EDGE, MAX_MASTER_PIXELS,
};

static WL_CLIP_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" {
    fn tomoyo_linux_clipboard_set_text(text: *const c_char) -> c_int;
    fn tomoyo_linux_clipboard_get_text() -> *mut c_char;
    fn tomoyo_linux_clipboard_get_primary_text() -> *mut c_char;
    fn tomoyo_linux_clipboard_has_rich() -> c_int;
    fn tomoyo_linux_clipboard_is_confidential() -> c_int;
    fn tomoyo_linux_clipboard_get_uris() -> *mut c_char;
    fn tomoyo_linux_clipboard_get_wl_image(out_kind: *mut c_int, out_len: *mut usize) -> *mut u8;
    fn tomoyo_linux_clipboard_get_image_rgba(
        out_w: *mut u32,
        out_h: *mut u32,
        out_len: *mut usize,
    ) -> *mut u8;
    fn tomoyo_linux_clipboard_set_image_png(path: *const c_char) -> c_int;
    fn tomoyo_linux_clipboard_set_file_uri(path: *const c_char) -> c_int;
    fn tomoyo_wl_clip_active() -> c_int;
    fn tomoyo_linux_active_app_name() -> *mut c_char;
    fn tomoyo_linux_free_ptr(ptr: *mut std::ffi::c_void);
}

fn take_c_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    unsafe { tomoyo_linux_free_ptr(ptr.cast()); }
    Some(s)
}

pub fn set_clipboard_text(text: &str) -> bool {
    let Ok(cs) = CString::new(text) else { return false; };
    unsafe { tomoyo_linux_clipboard_set_text(cs.as_ptr()) != 0 }
}

pub fn read_clipboard_text() -> Option<String> {
    if clipboard_has_rich_attachment() {
        return None;
    }
    let s = take_c_string(unsafe { tomoyo_linux_clipboard_get_text() })
        .filter(|s| !s.trim().is_empty());
    if s.is_some() || unsafe { tomoyo_wl_clip_active() != 0 } {
        return s;
    }
    tomoyo_core::linux_sys::dbus_klipper_get().filter(|s| !s.trim().is_empty())
}

pub fn read_primary_selection_text() -> Option<String> {
    take_c_string(unsafe { tomoyo_linux_clipboard_get_primary_text() }).and_then(|s| {
        let trimmed: String = s.trim().chars().take(4000).collect();
        (!trimmed.is_empty()).then_some(trimmed)
    })
}

pub fn clipboard_has_rich_attachment() -> bool {
    unsafe { tomoyo_linux_clipboard_has_rich() != 0 }
}

pub fn clipboard_has_image() -> bool {
    clipboard_has_rich_attachment() && read_clipboard_files().is_none()
}

pub fn read_clipboard_files() -> Option<Vec<String>> {
    let raw = take_c_string(unsafe { tomoyo_linux_clipboard_get_uris() })?;
    let files: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.strip_prefix("file://").map(percent_decode).unwrap_or_else(|| l.to_string()))
        .take(64)
        .collect();
    (!files.is_empty()).then_some(files)
}

fn write_bytes_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("clip");
    let seq = WL_CLIP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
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

fn decode_png_bytes_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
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

fn decode_wl_other_image(raw: &[u8], kind: c_int) -> Option<(u32, u32, Vec<u8>)> {
    let ext = match kind { 2 => "jpg", 3 => "webp", 4 => "bmp", _ => return None };
    let seq = WL_CLIP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("tomoyo_wlclip_{}_{seq}.{ext}", std::process::id()));
    std::fs::write(&tmp, raw).ok()?;
    let decoded = tomoyo_core::linux_sys::decode_image_rgba(&tmp, MAX_MASTER_EDGE, MAX_MASTER_EDGE);
    let _ = std::fs::remove_file(&tmp);
    let (_, _, w, h, rgba) = decoded?;
    Some((w, h, rgba))
}

pub fn read_clipboard_image_png() -> Option<(String, u32, u32, String)> {
    let (w, h, rgba, raw_png) = if unsafe { tomoyo_wl_clip_active() != 0 } {
        let (mut kind, mut plen) = (0 as c_int, 0usize);
        let ptr = unsafe { tomoyo_linux_clipboard_get_wl_image(&mut kind, &mut plen) };
        if ptr.is_null() || plen == 0 {
            return None;
        }
        let raw_bytes = unsafe { std::slice::from_raw_parts(ptr, plen) }.to_vec();
        unsafe { tomoyo_linux_free_ptr(ptr.cast()); }
        if kind == 1 {
            let Some((w, h, rgba)) = decode_png_bytes_rgba(&raw_bytes) else {
                tracing::warn!(bytes = raw_bytes.len(), "Failed to decode Wayland clipboard PNG payload");
                return None;
            };
            (w, h, rgba, Some(raw_bytes))
        } else {
            let Some((w, h, rgba)) = decode_wl_other_image(&raw_bytes, kind) else {
                tracing::warn!(kind, bytes = raw_bytes.len(), "Failed to decode non-PNG Wayland clipboard image");
                return None;
            };
            (w, h, rgba, None)
        }
    } else {
        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = unsafe { tomoyo_linux_clipboard_get_image_rgba(&mut w, &mut h, &mut len) };
        if ptr.is_null() || w == 0 || h == 0 || len == 0 {
            return None;
        }
        let rgba = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
        unsafe { tomoyo_linux_free_ptr(ptr.cast()); }
        (w, h, rgba, None)
    };

    let plan = master_plan(w, h);
    let (out_w, out_h, out_rgba, out_raw_png) = if plan.scaled {
        let resized = resize_rgba_bilinear(&DecodedImage { width: w, height: h, rgba }, plan.width, plan.height);
        audit_master_downscale("clipboard_linux", (w, h), (resized.width, resized.height));
        (resized.width, resized.height, resized.rgba, None)
    } else {
        (w, h, rgba, raw_png)
    };

    let mut hasher = Sha256::new();
    hasher.update(out_w.to_le_bytes());
    hasher.update(out_h.to_le_bytes());
    hasher.update(&out_rgba);
    let hex: String = hasher.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect();
    let dir = tomoyo_core::data_dir().join("clipboard-images");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("img_{hex}.png"));
    if !path.is_file() {
        if let Some(png_bytes) = out_raw_png {
            write_bytes_atomic(&path, &png_bytes).ok()?;
        } else {
            let mut png_buf = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut png_buf, out_w, out_h);
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
                enc.set_compression(png::Compression::Fast);
                enc.write_header().ok()?.write_image_data(&out_rgba).ok()?;
            }
            write_bytes_atomic(&path, &png_buf).ok()?;
        }
    }
    Some((path.to_string_lossy().into_owned(), out_w, out_h, hex))
}

pub fn set_clipboard_image_from_png(path_str: &str) -> bool {
    let Ok(cs) = CString::new(path_str) else { return false; };
    unsafe { tomoyo_linux_clipboard_set_image_png(cs.as_ptr()) != 0 }
}

pub fn set_clipboard_file_uri(path_str: &str) -> bool {
    let Ok(cs) = CString::new(path_str) else { return false; };
    unsafe { tomoyo_linux_clipboard_set_file_uri(cs.as_ptr()) != 0 }
}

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

pub fn is_clipboard_confidential() -> bool {
    unsafe { tomoyo_linux_clipboard_is_confidential() != 0 }
}

pub fn clipboard_source_app_name() -> String {
    take_c_string(unsafe { tomoyo_linux_active_app_name() })
        .map(|s| s.trim().to_ascii_lowercase())
        .unwrap_or_default()
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((h << 4) | l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}
