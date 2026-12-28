//! Protocol v3 Hybrid RPC backend for the standalone Offline OCR Inspector WebView (`ui/index.html`).

use crate::ocr_engine::{recognize_image_with_engine, tomoyo_data_dir, EnginePref, LangPref, OcrOutput};
use base64::Engine;
use serde_json::{json, Value};
use std::path::Path;
use tomoyo_sdk::{ExecuteRequest, ExecuteResponse, OpenWebViewRequest, PluginCallRequest};

pub fn engine_status_json() -> Value {
    let st = crate::ppocr_models::ppocr_status();
    json!({
        "installed": st.installed,
        "dir": st.dir.to_string_lossy(),
        "total_bytes": st.total_bytes,
        "total_mb": (st.total_bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0,
        "missing": st.missing,
    })
}

pub fn engine_summary_label() -> String {
    let st = engine_status_json();
    let fallback = if cfg!(windows) { "WinRT" } else { "Tesseract" };
    if st.get("installed").and_then(Value::as_bool).unwrap_or(false) {
        let mb = st.get("total_mb").and_then(Value::as_f64).unwrap_or(0.0);
        format!("PP-OCRv4 ONNX（主引擎 · {mb:.1} MB）+ {fallback}（兜底）")
    } else if cfg!(windows) {
        "Windows.Media.Ocr（当前）· 输入 `ocr setup` 可加装 PP-OCRv4".into()
    } else {
        "Tesseract（当前 · 支持框选与 TSV）· 输入 `ocr setup` 可加装 PP-OCRv4".into()
    }
}

pub fn run_install_models_json() -> Result<Value, String> {
    let st = crate::ppocr_models::install_ppocr_models()?;
    Ok(json!({
        "installed": st.installed,
        "dir": st.dir.to_string_lossy(),
        "total_bytes": st.total_bytes,
        "total_mb": (st.total_bytes as f64 / (1024.0 * 1024.0) * 10.0).round() / 10.0,
        "missing": st.missing,
    }))
}

pub fn execute_re_recognize(req: &PluginCallRequest) -> Result<Value, String> {
    let img = req.params.get("image_path").and_then(Value::as_str).map(str::trim).unwrap_or("");
    if img.is_empty() || !Path::new(img).is_file() {
        return Err(format!("原图路径无效：{img}"));
    }
    let pref = match req
        .params
        .get("lang")
        .or_else(|| req.plugin_settings.get("default_lang"))
        .and_then(Value::as_str)
    {
        Some("zh") => LangPref::Zh,
        Some("en") => LangPref::En,
        _ => LangPref::Auto,
    };
    let raw_mode = req
        .params
        .get("raw")
        .or_else(|| req.plugin_settings.get("raw_output"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let eng_str = req
        .params
        .get("engine")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| req.plugin_settings.get("engine").and_then(Value::as_str));
    let eng = EnginePref::from_setting(eng_str);
    let out = recognize_image_with_engine(Path::new(img), pref, raw_mode, eng)?;
    persist_last_ocr_snapshot(Path::new(img), &out);
    Ok(load_last_ocr_payload(img))
}

/// Executes direct `ocr_file` action (e.g. from Super Panel on a selected image file),
/// runs offline OCR, persists the snapshot, copies text, and opens the reviewer.
pub fn execute_ocr_file_action(req: &ExecuteRequest) -> ExecuteResponse {
    let raw = req
        .payload
        .get("path")
        .or_else(|| req.payload.get("image_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let img_path = Path::new(raw);
    if raw.is_empty() || !img_path.is_file() {
        return ExecuteResponse {
            hide_window: false,
            toast: Some(format!("图片文件不存在: {raw}")),
            ..Default::default()
        };
    }
    let pref = match req.plugin_settings.get("default_lang").and_then(Value::as_str) {
        Some("zh") => LangPref::Zh,
        Some("en") => LangPref::En,
        _ => LangPref::Auto,
    };
    let eng = EnginePref::from_setting(req.plugin_settings.get("engine").and_then(Value::as_str));
    let raw_mode = req.plugin_settings.get("raw_output").and_then(Value::as_bool).unwrap_or(false);
    match recognize_image_with_engine(img_path, pref, raw_mode, eng) {
        Ok(out) => {
            if out.text.trim().is_empty() {
                return ExecuteResponse {
                    hide_window: false,
                    toast: Some("未在图片中识别到可读文本".into()),
                    ..Default::default()
                };
            }
            persist_last_ocr_snapshot(img_path, &out);
            ExecuteResponse {
                hide_window: true,
                copy_text: Some(out.text),
                open_webview: Some(OpenWebViewRequest {
                    entry: None,
                    title: Some("Tomoyo OCR 审校窗口".into()),
                    initial_query: raw.to_string(),
                    width: Some(1080),
                    height: Some(680),
                }),
                ..Default::default()
            }
        }
        Err(err) => ExecuteResponse {
            hide_window: false,
            toast: Some(format!("OCR 识别失败: {err}")),
            ..Default::default()
        },
    }
}

const MAX_INLINE_IMG_BYTES: u64 = 10 * 1024 * 1024;
const MAX_SERIALIZED_BOXES: usize = 1200;

pub fn build_ocr_snapshot_json(img_path: &Path, out: &OcrOutput) -> Value {
    let boxes: Vec<Value> = out
        .boxes
        .iter()
        .take(MAX_SERIALIZED_BOXES)
        .map(|b| {
            let mut obj = json!({
                "x0": b.x0,
                "y0": b.y0,
                "x1": b.x1,
                "y1": b.y1,
                "text": b.text,
                "line_idx": b.line_idx,
                "conf": (b.conf.clamp(0.0, 1.0) * 1000.0).round() / 1000.0,
            });
            if !b.char_xs.is_empty() && let Some(m) = obj.as_object_mut() {
                let cx: Vec<Value> = b.char_xs.iter()
                    .map(|p| json!([(p[0].clamp(0.0, 1.0) * 1000.0).round() / 1000.0, (p[1].clamp(0.0, 1.0) * 1000.0).round() / 1000.0]))
                    .collect();
                m.insert("cx".into(), Value::Array(cx));
            }
            obj
        })
        .collect();
    json!({
        "image_path": img_path.to_string_lossy(),
        "text": out.text,
        "raw_text": out.raw_text,
        "tsv_text": out.tsv_text,
        "boxes": boxes,
        "boxes_count": out.boxes.len(),
        "lang_tag": out.lang_tag,
        "lang_note": out.lang_note,
        "lines_count": out.lines.len(),
        "chars_count": out.text.chars().count(),
        "src_dims": [out.src_dims.0, out.src_dims.1],
        "proc_dims": [out.proc_dims.0, out.proc_dims.1],
        "elapsed_ms": out.elapsed_ms,
    })
}

pub fn persist_last_ocr_snapshot(img_path: &Path, out: &OcrOutput) {
    let dir = tomoyo_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let snap = build_ocr_snapshot_json(img_path, out);
    let _ = std::fs::write(dir.join("last_ocr.json"), snap.to_string());
}

/// Loads `logs/last_ocr.json` with embedded `data:image/...;base64,...` URI and `ppocr_installed`.
pub fn load_last_ocr_payload(fallback_img: &str) -> Value {
    let snap_path = tomoyo_data_dir().join("logs").join("last_ocr.json");
    let mut snap: Value = std::fs::read_to_string(&snap_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| json!({}));

    let img_path = snap
        .get("image_path")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(fallback_img)
        .to_string();

    let image_url = encode_image_data_uri(Path::new(&img_path));
    let ppocr_installed = engine_status_json().get("installed").and_then(Value::as_bool).unwrap_or(false);
    if let Some(obj) = snap.as_object_mut() {
        obj.insert("image_path".into(), json!(img_path));
        obj.insert("image_url".into(), json!(image_url));
        obj.insert("ppocr_installed".into(), json!(ppocr_installed));
    }
    snap
}

fn encode_image_data_uri(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_INLINE_IMG_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let mime = match path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("ico") => "image/x-icon",
        _ => "image/png",
    };
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_local_png_as_data_uri_for_hybrid_webview() {
        let tmp = std::env::temp_dir().join(format!("tomoyo_ocr_rpc_{}.png", std::process::id()));
        std::fs::write(&tmp, [0x89u8, b'P', b'N', b'G']).unwrap();
        let uri = encode_image_data_uri(&tmp).unwrap();
        assert!(uri.starts_with("data:image/png;base64,"));
        let _ = std::fs::remove_file(&tmp);
    }
}
