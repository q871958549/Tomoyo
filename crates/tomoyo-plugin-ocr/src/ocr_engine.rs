//! Dual-engine offline OCR wrapper: PP-OCRv4 Mobile (via dynamic ONNX Runtime) when installed,
//! plus multi-pass Windows WinRT `OcrEngine` with adaptive scaling & ClearType/green-channel passes.

pub use crate::ocr_postprocess::clean_cjk_spaces;
#[cfg(windows)]
use crate::ocr_postprocess::score_ocr_lines;
#[cfg(windows)]
use crate::ocr_preprocess::{
    build_cleartype_subpixel_bgra, build_green_channel_bgra, build_high_contrast_bgra,
    compute_adaptive_scale, compute_ocr_layout, estimate_bg_rgb, estimate_glyph_height_px,
    pad_bgra,
};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::time::Instant;
use std::time::SystemTime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LangPref {
    Auto,
    En,
    Zh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnginePref {
    Auto,
    Ppocr,
    Winrt,
}

impl EnginePref {
    pub fn from_setting(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("ppocr" | "v4" | "onnx") => Self::Ppocr,
            Some("winrt" | "tesseract" | "tess") => Self::Winrt,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OcrBox {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
    pub text: String,
    pub line_idx: usize,
    pub conf: f32,
    pub char_xs: Vec<[f32; 2]>,
}

#[derive(Debug, Clone)]
pub struct OcrOutput {
    pub text: String,
    pub raw_text: String,
    pub tsv_text: String,
    pub lines: Vec<String>,
    pub boxes: Vec<OcrBox>,
    pub lang_tag: String,
    pub src_dims: (u32, u32),
    pub proc_dims: (u32, u32),
    pub elapsed_ms: u64,
    pub lang_note: Option<String>,
}

/// Returns `%LOCALAPPDATA%\Tomoyo` on Windows, or XDG (`$XDG_DATA_HOME/tomoyo`,
/// legacy `~/.tomoyo` if existing, else `~/.local/share/tomoyo`) on Linux.
pub fn tomoyo_data_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("Tomoyo");
    }
    #[cfg(not(windows))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") && !xdg.trim().is_empty() {
            return PathBuf::from(xdg.trim()).join("tomoyo");
        }
        if let Ok(home) = std::env::var("HOME") {
            let legacy = PathBuf::from(&home).join(".tomoyo");
            if legacy.is_dir() { return legacy; }
            return PathBuf::from(home).join(".local").join("share").join("tomoyo");
        }
    }
    PathBuf::from(".tomoyo")
}

/// Finds the most recently saved clipboard screenshot under `%LOCALAPPDATA%\Tomoyo\clipboard-images`.
pub fn find_latest_clipboard_image() -> Option<PathBuf> {
    let dir = tomoyo_data_dir().join("clipboard-images");
    let rd = std::fs::read_dir(dir).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for ent in rd.flatten() {
        let path = ent.path();
        if !path.is_file() || !is_image_ext(&path) { continue; }
        let mtime = ent.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if best.as_ref().is_none_or(|(t, _)| mtime > *t) {
            best = Some((mtime, path));
        }
    }
    best.map(|(_, p)| p)
}

pub fn is_image_ext(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif" | "tif" | "tiff")
    })
}

#[cfg(windows)]
pub fn available_ocr_languages() -> Vec<String> {
    use windows::Media::Ocr::OcrEngine;
    let Ok(list) = OcrEngine::AvailableRecognizerLanguages() else { return Vec::new(); };
    let mut out = Vec::new();
    for i in 0..list.Size().unwrap_or(0) {
        if let Ok(lang) = list.GetAt(i) && let Ok(tag) = lang.LanguageTag() {
            out.push(tag.to_string());
        }
    }
    out
}

#[cfg(not(windows))]
pub fn available_ocr_languages() -> Vec<String> {
    crate::ocr_linux::available_ocr_languages_linux()
}

#[cfg(windows)]
pub fn recognize_image_with_engine(
    path: &Path,
    pref: LangPref,
    raw_mode: bool,
    engine_pref: EnginePref,
) -> Result<OcrOutput, String> {
    use windows::core::{h, HSTRING};
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{
        BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, SoftwareBitmap,
    };
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Storage::{FileAccessMode, StorageFile};
    use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

    let started = Instant::now();
    unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }

    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let clean = abs.to_string_lossy();
    let hpath = HSTRING::from(clean.strip_prefix(r"\\?\").unwrap_or(&clean));

    let file = StorageFile::GetFileFromPathAsync(&hpath)
        .map_err(|e| format!("打开图片失败: {e}"))?.join()
        .map_err(|e| format!("读取 StorageFile 失败: {e}"))?;
    let stream = file.OpenAsync(FileAccessMode::Read)
        .map_err(|e| format!("打开文件流失败: {e}"))?.join()
        .map_err(|e| format!("读取图像流失败: {e}"))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| format!("图像解码器初始化失败: {e}"))?.join()
        .map_err(|e| format!("图像解码失败: {e}"))?;

    let src_w = decoder.PixelWidth().unwrap_or(0);
    let src_h = decoder.PixelHeight().unwrap_or(0);
    let orig_bgra = decode_bgra(&decoder, None)?;
    let mut lang_note: Option<String> = None;

    // Route 1: Offline PP-OCRv4 ONNX engine (preferred when installed & not forced to WinRT/raw).
    let ppocr_ok = crate::ppocr_models::ppocr_status().installed;
    if !raw_mode && engine_pref != EnginePref::Winrt {
        if ppocr_ok {
            match crate::ppocr_rec::recognize_bgra_with_ppocr(&orig_bgra, src_w, src_h) {
                Ok(res) if !res.lines.is_empty() => {
                    let text = res.lines.join("\r\n");
                    return Ok(OcrOutput {
                        raw_text: text.clone(), text, tsv_text: res.tsv_text, lines: res.lines, boxes: res.boxes,
                        lang_tag: "PP-OCRv4".into(), src_dims: (src_w, src_h), proc_dims: (src_w, src_h),
                        elapsed_ms: started.elapsed().as_millis() as u64, lang_note: None,
                    });
                }
                Ok(_) => {}
                Err(e) => {
                    lang_note = Some(format!("PP-OCRv4 推理异常，已自动回退 WinRT：{e}"));
                }
            }
        } else if engine_pref == EnginePref::Ppocr {
            lang_note = Some("尚未安装离线 PP-OCRv4 模型包，已回退 WinRT 引擎（可在审校窗口或输入 `ocr setup` 一键安装）。".into());
        }
    }

    // Route 2: Multi-pass Windows WinRT OcrEngine fallback / raw / forced mode.
    let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600).max(1024);
    let (scaled_w, scaled_h, pad, use_transform) = compute_ocr_layout(src_w, src_h, max_dim, raw_mode);
    let base_bgra = if use_transform {
        let tf = BitmapTransform::new().map_err(|e| format!("BitmapTransform 失败: {e}"))?;
        let _ = tf.SetScaledWidth(scaled_w);
        let _ = tf.SetScaledHeight(scaled_h);
        let _ = tf.SetInterpolationMode(if scaled_w > src_w || scaled_h > src_h {
            BitmapInterpolationMode::Cubic
        } else {
            BitmapInterpolationMode::Fant
        });
        decode_bgra(&decoder, Some(&tf))?
    } else {
        orig_bgra.clone()
    };

    let installed = available_ocr_languages();
    let engine = match pref {
        LangPref::En => {
            if let Some(tag) = installed.iter().find(|t| t.to_ascii_lowercase().starts_with("en")) {
                Language::CreateLanguage(&HSTRING::from(tag))
                    .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
                    .map_err(|e| format!("初始化英文 OCR 引擎失败: {e}"))?
            } else {
                if lang_note.is_none() {
                    lang_note = Some(format!("系统尚未安装英文 OCR 语言包（当前仅 {:?}），已回退默认引擎。", installed));
                }
                OcrEngine::TryCreateFromUserProfileLanguages()
                    .or_else(|_| Language::CreateLanguage(h!("zh-Hans-CN")).and_then(|l| OcrEngine::TryCreateFromLanguage(&l)))
                    .map_err(|e| format!("未找到可用的 Windows OCR 语言包: {e}"))?
            }
        }
        LangPref::Zh => Language::CreateLanguage(h!("zh-Hans-CN"))
            .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
            .or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())
            .map_err(|e| format!("未找到中文 OCR 语言包: {e}"))?,
        LangPref::Auto => OcrEngine::TryCreateFromUserProfileLanguages()
            .or_else(|_| Language::CreateLanguage(h!("zh-Hans-CN")).and_then(|l| OcrEngine::TryCreateFromLanguage(&l)))
            .or_else(|_| Language::CreateLanguage(h!("en-US")).and_then(|l| OcrEngine::TryCreateFromLanguage(&l)))
            .map_err(|e| format!("未找到可用的 Windows OCR 语言包: {e}"))?,
    };

    let mut lang_tag = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).map(|s| s.to_string()).unwrap_or_else(|_| "WinRT".into());
    let run_with_engine = |eng: &OcrEngine, w: u32, h: u32, bytes: &[u8], bpad: u32, bsx: f32, bsy: f32| -> Result<(Vec<String>, Vec<OcrBox>), String> {
        let writer = DataWriter::new().map_err(|e| format!("DataWriter 失败: {e}"))?;
        writer.WriteBytes(bytes).map_err(|e| format!("写入位图缓冲失败: {e}"))?;
        let ibuf = writer.DetachBuffer().map_err(|e| format!("DetachBuffer 失败: {e}"))?;
        let bmp = SoftwareBitmap::CreateCopyFromBuffer(&ibuf, BitmapPixelFormat::Bgra8, w as i32, h as i32)
            .map_err(|e| format!("创建 SoftwareBitmap 失败: {e}"))?;
        let res = eng.RecognizeAsync(&bmp).map_err(|e| format!("OCR 识别调用失败: {e}"))?.join()
            .map_err(|e| format!("OCR 识别失败: {e}"))?;
        let mut out_lines = Vec::new();
        if let Ok(list) = res.Lines() {
            for i in 0..list.Size().unwrap_or(0) {
                if let Ok(ln) = list.GetAt(i) && let Ok(txt) = ln.Text() {
                    let s = txt.to_string();
                    if !s.trim().is_empty() { out_lines.push(s); }
                }
            }
        }
        if out_lines.is_empty() && let Ok(full) = res.Text() {
            let s = full.to_string();
            if !s.trim().is_empty() { out_lines.push(s); }
        }
        let wboxes = crate::ocr_winrt_boxes::extract_winrt_word_boxes(&res, bpad, bsx, bsy, src_w, src_h);
        Ok((out_lines, wboxes))
    };

    let bg_rgb = estimate_bg_rgb(&base_bgra, scaled_w, scaled_h);
    let base_sx = scaled_w as f32 / src_w.max(1) as f32;
    let base_sy = scaled_h as f32 / src_h.max(1) as f32;
    let (mut proc_w, mut proc_h, mut best_buf) = pad_bgra(&base_bgra, scaled_w, scaled_h, pad, bg_rgb);
    let (mut best_pad, mut best_sx, mut best_sy) = (pad, base_sx, base_sy);
    let (mut best_lines, mut best_boxes) = run_with_engine(&engine, proc_w, proc_h, &best_buf, best_pad, best_sx, best_sy)?;
    let mut best_score = score_ocr_lines(&best_lines);

    let orig_bg = estimate_bg_rgb(&orig_bgra, src_w, src_h);
    let glyph_h = estimate_glyph_height_px(&orig_bgra, src_w, src_h, orig_bg);
    let (adap_w, adap_h, adap_pad) = compute_adaptive_scale(src_w, src_h, max_dim, glyph_h);
    let px_count = (src_w as u64) * (src_h as u64);
    if !raw_mode && px_count <= 450_000 && src_w * 3 + adap_pad * 2 <= max_dim && src_h * 3 + adap_pad * 2 <= max_dim {
        let (w, h, buf) = build_cleartype_subpixel_bgra(&orig_bgra, src_w, src_h, adap_pad, orig_bg);
        if let Ok((lines, boxes)) = run_with_engine(&engine, w, h, &buf, adap_pad, 3.0, 3.0) {
            let sc = score_ocr_lines(&lines);
            if (!lines.is_empty() && best_lines.is_empty()) || sc > best_score { best_lines = lines; best_boxes = boxes; best_score = sc; proc_w = w; proc_h = h; best_buf = buf; (best_pad, best_sx, best_sy) = (adap_pad, 3.0, 3.0); }
        }
    }
    if !raw_mode && px_count <= 600_000 && adap_w + adap_pad * 2 <= max_dim && adap_h + adap_pad * 2 <= max_dim {
        let (w, h, buf) = build_green_channel_bgra(&orig_bgra, src_w, src_h, adap_w, adap_h, adap_pad, orig_bg);
        let (asx, asy) = (adap_w as f32 / src_w.max(1) as f32, adap_h as f32 / src_h.max(1) as f32);
        if let Ok((lines, boxes)) = run_with_engine(&engine, w, h, &buf, adap_pad, asx, asy) {
            let sc = score_ocr_lines(&lines);
            if (!lines.is_empty() && best_lines.is_empty()) || sc > best_score { best_lines = lines; best_boxes = boxes; best_score = sc; proc_w = w; proc_h = h; best_buf = buf; (best_pad, best_sx, best_sy) = (adap_pad, asx, asy); }
        }
    }
    if !raw_mode && px_count <= 1_600_000 && (best_lines.is_empty() || orig_bg != (255, 255, 255) || best_score < 200) {
        let (w, h, buf) = build_high_contrast_bgra(&base_bgra, scaled_w, scaled_h, pad, bg_rgb);
        if let Ok((lines, boxes)) = run_with_engine(&engine, w, h, &buf, pad, base_sx, base_sy) {
            let sc = score_ocr_lines(&lines);
            if (!lines.is_empty() && best_lines.is_empty()) || sc > best_score { best_lines = lines; best_boxes = boxes; best_score = sc; proc_w = w; proc_h = h; best_buf = buf; (best_pad, best_sx, best_sy) = (pad, base_sx, base_sy); }
        }
    }

    if pref == LangPref::Auto
        && !lang_tag.to_ascii_lowercase().starts_with("en")
        && let Some(en_tag) = installed.iter().find(|t| t.to_ascii_lowercase().starts_with("en"))
    {
        let total_non_ws = best_lines.iter().flat_map(|l| l.chars()).filter(|c| !c.is_whitespace()).count();
        let han_cnt = best_lines.iter().flat_map(|l| l.chars()).filter(|c| matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}')).count();
        let ascii_cnt = best_lines.iter().flat_map(|l| l.chars()).filter(char::is_ascii_alphanumeric).count();
        if ascii_cnt >= 4 && han_cnt * 10 <= total_non_ws.max(1)
            && let Ok(lang) = Language::CreateLanguage(&HSTRING::from(en_tag))
            && let Ok(en_eng) = OcrEngine::TryCreateFromLanguage(&lang)
            && let Ok((en_lines, en_boxes)) = run_with_engine(&en_eng, proc_w, proc_h, &best_buf, best_pad, best_sx, best_sy)
            && score_ocr_lines(&en_lines) > best_score
        {
            best_lines = en_lines;
            best_boxes = en_boxes;
            lang_tag = en_tag.clone();
        }
    }

    let raw_lines = best_lines;
    let raw_text = raw_lines.join("\r\n");
    let lines: Vec<String> = if raw_mode { raw_lines } else { raw_lines.iter().map(|l| clean_cjk_spaces(l)).collect() };
    let text = lines.join("\r\n");
    Ok(OcrOutput {
        tsv_text: text.clone(), text, raw_text, lines, boxes: best_boxes, lang_tag,
        src_dims: (src_w, src_h), proc_dims: (proc_w, proc_h), elapsed_ms: started.elapsed().as_millis() as u64, lang_note,
    })
}

#[cfg(windows)]
fn decode_bgra(
    decoder: &windows::Graphics::Imaging::BitmapDecoder,
    transform: Option<&windows::Graphics::Imaging::BitmapTransform>,
) -> Result<Vec<u8>, String> {
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    };
    let tf_owned;
    let tf_ref = match transform {
        Some(t) => t,
        None => {
            tf_owned = BitmapTransform::new().map_err(|e| format!("BitmapTransform 失败: {e}"))?;
            &tf_owned
        }
    };
    let px = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Straight,
            tf_ref,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .map_err(|e| format!("图像像素解码调用失败: {e}"))?
        .join()
        .map_err(|e| format!("图像像素解码失败: {e}"))?;
    Ok(px.DetachPixelData().map_err(|e| format!("提取像素缓冲失败: {e}"))?.to_vec())
}

#[cfg(not(windows))]
pub fn recognize_image_with_engine(
    path: &Path,
    pref: LangPref,
    raw_mode: bool,
    engine_pref: EnginePref,
) -> Result<OcrOutput, String> {
    crate::ocr_linux::recognize_image_linux(path, pref, raw_mode, engine_pref)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ocr_preprocess::compute_ocr_layout;

    #[test]
    fn cleans_spurious_cjk_spaces_while_preserving_english_words() {
        assert_eq!(clean_cjk_spaces("离 线 识 图 取 字"), "离线识图取字");
        assert_eq!(clean_cjk_spaces("Security Posture Awareness"), "Security Posture Awareness");
        assert_eq!(clean_cjk_spaces("华为 防 火 墙 192.168.1.7"), "华为防火墙 192.168.1.7");
        assert_eq!(clean_cjk_spaces("192 ． 168 ． 1 ． 7：60186"), "192.168.1.7:60186");
        assert_eq!(clean_cjk_spaces("2026 ／ 11 ／ 20 14：49：51"), "2026/11/20 14:49:51");
        assert_eq!(clean_cjk_spaces("内存 34 ． 2 MB"), "内存 34.2 MB");
    }

    #[test]
    fn computes_bounded_upscale_and_downscale_dimensions() {
        assert_eq!(compute_ocr_layout(305, 57, 2600, false), (1220, 228, 48, true));
        assert_eq!(compute_ocr_layout(1200, 600, 4096, false), (2400, 1200, 24, true));
        assert_eq!(compute_ocr_layout(1920, 953, 4096, true), (1920, 953, 0, false));
        assert_eq!(compute_ocr_layout(5120, 2160, 4096, false), (4096, 1728, 0, true));
    }
}
