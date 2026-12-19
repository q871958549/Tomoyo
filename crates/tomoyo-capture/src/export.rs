#![cfg_attr(not(windows), allow(dead_code))]

//! Image persistence (`PNG / JPEG / BMP`) & OCR / Screenshot-Translate handoff.

use std::io::Write;
use std::path::{Path, PathBuf};
use tomoyo_core::{data_dir, logs_dir, TomoyoConfig};

#[cfg(windows)]
pub use crate::export_clipboard::{
    copy_bgra_to_clipboard, copy_text_to_clipboard, read_clipboard_image_bgra,
};
#[cfg(target_os = "linux")]
pub use crate::linux_clip::{
    copy_bgra_to_clipboard, copy_text_to_clipboard, read_clipboard_image_bgra,
};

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
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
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
    w: &mut dyn Write,
    width: u32,
    height: u32,
    bgra: &[u8],
    preserve_alpha: bool,
    fast: bool,
) -> Result<(), String> {
    let mut enc = png::Encoder::new(w, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    if fast {
        enc.set_compression(png::Compression::Fast);
    }
    let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
    let mut stream = writer.stream_writer().map_err(|e| format!("png stream: {e}"))?;
    let row_bytes = (width as usize) * 4;
    let mut row = vec![0u8; row_bytes];
    for y in 0..(height as usize) {
        let src_row = &bgra[y * row_bytes..(y + 1) * row_bytes];
        for (src, dst) in src_row.as_chunks::<4>().0.iter().zip(row.as_chunks_mut::<4>().0.iter_mut()) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = if preserve_alpha { src[3] } else { 255 };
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
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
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
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => {
            #[cfg(windows)]
            {
                tomoyo_core::wic_encode::save_bgra_as_jpeg(path, width, height, bgra)
            }
            #[cfg(target_os = "linux")]
            {
                save_bgra_as_jpeg_linux(path, width, height, bgra)
            }
            #[cfg(not(any(windows, target_os = "linux")))]
            {
                save_bgra_as_png(path, width, height, bgra)
            }
        }
        "bmp" => save_bgra_as_bmp(path, width, height, bgra),
        _ => save_bgra_as_png(path, width, height, bgra),
    }
}

#[cfg(target_os = "linux")]
fn save_bgra_as_jpeg_linux(path: &Path, width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    use std::ffi::{c_char, c_int, CString};
    unsafe extern "C" {
        fn tomoyo_cap_save_jpeg(
            path: *const c_char,
            bgra: *const u8,
            w: c_int,
            h: c_int,
            quality: c_int,
        ) -> c_int;
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let cpath = CString::new(path.to_string_lossy().as_ref()).map_err(|e| format!("invalid path: {e}"))?;
    let ok = unsafe {
        tomoyo_cap_save_jpeg(cpath.as_ptr(), bgra.as_ptr(), width as c_int, height as c_int, 92)
    };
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
        png::ColorType::Rgba => {
            for px in buf[..info.buffer_size()].as_chunks::<4>().0 {
                bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        png::ColorType::Rgb => {
            for px in buf[..info.buffer_size()].as_chunks::<3>().0 {
                bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in buf[..info.buffer_size()].as_chunks::<2>().0 {
                bgra.extend_from_slice(&[px[0], px[0], px[0], 255]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in &buf[..info.buffer_size()] {
                bgra.extend_from_slice(&[g, g, g, 255]);
            }
        }
        _ => return Err("Unsupported PNG color layout".into()),
    }
    Ok((w, h, bgra))
}

fn find_sibling_exe(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let debug = dir.join("target").join("release").join(name);
    if debug.is_file() {
        return Some(debug);
    }
    None
}

#[cfg(any(windows, target_os = "linux"))]
pub fn locate_plugin_ui(folder_name: &str) -> Option<PathBuf> {
    let mut dirs = vec![data_dir().join("plugins")];
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.join("plugins"));
        if let Some(p) = dir.parent() {
            dirs.push(p.join("share").join("tomoyo").join("plugins"));
        }
        if let Some(p) = dir.parent().and_then(|d| d.parent()) {
            dirs.push(p.join("plugins"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        dirs.push(cwd.join("plugins"));
    }
    #[cfg(target_os = "linux")]
    dirs.push(PathBuf::from("/usr/share/tomoyo/plugins"));
    for root in dirs {
        let ui = root.join(folder_name).join("ui").join("index.html");
        if ui.is_file() {
            return Some(ui);
        }
    }
    None
}

#[cfg(any(windows, target_os = "linux"))]
fn save_capture_png(width: u32, height: u32, bgra: &[u8]) -> Result<PathBuf, String> {
    let img_dir = data_dir().join("clipboard-images");
    let _ = std::fs::create_dir_all(&img_dir);
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S_%3f");
    let img_path = img_dir.join(format!("capture_{ts}.png"));
    save_bgra_as_png(&img_path, width, height, bgra)?;
    Ok(img_path)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn spawn_translate_hybrid_viewer(text: &str) -> Result<(), String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let cfg = TomoyoConfig::load_or_create();
    let req_dir = logs_dir();
    let _ = std::fs::create_dir_all(&req_dir);
    let payload = serde_json::json!({ "text": trimmed, "target_lang": cfg.translate.target_lang });
    let _ = std::fs::write(req_dir.join("last_translate_req.json"), payload.to_string());
    let ui_entry = locate_plugin_ui("official-translate")
        .ok_or("未安装官方翻译插件（请在设置中心→插件市场安装「多源对照翻译」）")?;
    let host_name = if cfg!(windows) { "tomoyo-webview-host.exe" } else { "tomoyo-webview-host" };
    let host_exe = find_sibling_exe(host_name).ok_or_else(|| format!("未找到 {host_name}"))?;
    let mut cmd = std::process::Command::new(host_exe);
    cmd.args([
        "--plugin-id", "dev.tomoyo.translate",
        "--entry", &ui_entry.to_string_lossy(),
        "--title", "Tomoyo 多源翻译",
        "--theme", &cfg.theme,
        "--width", "820",
        "--height", "620",
    ]);
    if trimmed.chars().count() <= 2000 {
        cmd.args(["--query", trimmed]);
    }
    cmd.spawn().map_err(|e| format!("拉起翻译窗口失败: {e}"))?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn handoff_text_to_translator(text: &str) {
    let _ = spawn_translate_hybrid_viewer(text);
}

#[cfg(any(windows, target_os = "linux"))]
fn run_offline_ocr_json(width: u32, height: u32, bgra: &[u8]) -> Result<(PathBuf, serde_json::Value), String> {
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;

    let img_path = save_capture_png(width, height, bgra)?;
    let ocr_name = if cfg!(windows) { "tomoyo-plugin-ocr.exe" } else { "tomoyo-plugin-ocr" };
    let ocr_exe = find_sibling_exe(ocr_name).ok_or_else(|| format!("未找到 {ocr_name}"))?;
    let mut cmd = std::process::Command::new(&ocr_exe);
    cmd.args(["--recognize", &img_path.to_string_lossy(), "--json"]);
    if let Some(s) = TomoyoConfig::load_or_create().plugin_settings.get("dev.tomoyo.ocr") {
        if let Some(eng) = s.get("engine").and_then(|v| v.as_str()).filter(|v| !v.is_empty()) {
            cmd.args(["--engine", eng]);
        }
        if let Some(lang) = s.get("default_lang").and_then(|v| v.as_str()).filter(|v| !v.is_empty()) {
            cmd.args(["--lang", lang]);
        }
        if s.get("raw_output").and_then(|v| v.as_bool()).unwrap_or(false) {
            cmd.arg("--raw");
        }
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().map_err(|e| format!("运行 OCR 失败: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let parsed = serde_json::from_str::<serde_json::Value>(stdout.trim()).unwrap_or_else(|_| {
        let fallback = stdout
            .lines()
            .skip_while(|l| l.trim_start().starts_with("[OCR "))
            .collect::<Vec<_>>()
            .join("\r\n");
        serde_json::json!({
            "image_path": img_path.to_string_lossy(),
            "text": fallback.trim(),
            "raw_text": fallback.trim(),
            "lang_tag": "WinRT",
            "src_dims": [width, height],
            "proc_dims": [width, height],
            "elapsed_ms": 0,
        })
    });
    let _ = std::fs::write(logs_dir().join("last_ocr.json"), parsed.to_string());
    Ok((img_path, parsed))
}

#[cfg(any(windows, target_os = "linux"))]
fn spawn_ocr_hybrid_viewer(theme: &str, img_path: &Path, recognize_now: bool) -> Result<(), String> {
    let ui_entry = locate_plugin_ui("builtin-ocr")
        .ok_or_else(|| "未检测到离线 OCR 插件前端（请在设置中心「插件市场」安装离线 OCR 插件）".to_string())?;
    let host_name = if cfg!(windows) { "tomoyo-webview-host.exe" } else { "tomoyo-webview-host" };
    let host_exe = find_sibling_exe(host_name).ok_or_else(|| format!("未找到 {host_name}"))?;
    let query = if recognize_now {
        format!("recognize:{}", img_path.display())
    } else {
        img_path.to_string_lossy().into_owned()
    };
    std::process::Command::new(host_exe)
        .args([
            "--plugin-id", "dev.tomoyo.ocr",
            "--entry", &ui_entry.to_string_lossy(),
            "--title", "Tomoyo OCR 审校",
            "--theme", theme,
            "--query", &query,
            "--width", "1080",
            "--height", "680",
        ])
        .spawn()
        .map_err(|e| format!("拉起 OCR 审校窗口失败: {e}"))?;
    Ok(())
}

#[cfg(any(windows, target_os = "linux"))]
pub fn handoff_ocr_copy_direct(width: u32, height: u32, bgra: &[u8]) -> Result<(), String> {
    let (img_path, parsed) = run_offline_ocr_json(width, height, bgra)?;
    let text = parsed.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
    if !text.is_empty() {
        copy_text_to_clipboard(text);
        return Ok(());
    }
    let cfg = TomoyoConfig::load_or_create();
    spawn_ocr_hybrid_viewer(&cfg.theme, &img_path, false)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn handoff_to_ocr_or_translate(width: u32, height: u32, bgra: &[u8], translate: bool) -> Result<(), String> {
    let cfg = TomoyoConfig::load_or_create();
    if !translate {
        let img_path = save_capture_png(width, height, bgra)?;
        return spawn_ocr_hybrid_viewer(&cfg.theme, &img_path, true);
    }
    let (img_path, parsed) = run_offline_ocr_json(width, height, bgra)?;
    let recognized = parsed.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
    if recognized.is_empty() {
        spawn_ocr_hybrid_viewer(&cfg.theme, &img_path, false)
    } else {
        spawn_translate_hybrid_viewer(recognized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_png_bmp_and_jpeg_cleanly() {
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
