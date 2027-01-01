//! Shared OCR data types, preference enums, path lookup & unit tests.

use std::path::{Path, PathBuf};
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

/// Finds the most recently saved clipboard screenshot under `<data_dir>/clipboard-images`.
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

#[cfg(test)]
mod tests {
    use crate::ocr_postprocess::clean_cjk_spaces;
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
