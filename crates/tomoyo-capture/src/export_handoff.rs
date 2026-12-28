//! Offline OCR subprocess & Hybrid WebView (`dev.tomoyo.ocr` / `dev.tomoyo.translate`) handoff.

use crate::export::{copy_text_to_clipboard, local_timestamp_compact, save_bgra_as_png};
use std::path::{Path, PathBuf};
use std::process::Command;
use tomoyo_core::{data_dir, logs_dir, TomoyoConfig};

fn find_sibling_exe(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let direct = dir.join(name);
    if direct.is_file() {
        return Some(direct);
    }
    let debug = dir.join("target").join("release").join(name);
    debug.is_file().then_some(debug)
}

fn locate_plugin_ui(folder_name: &str) -> Option<PathBuf> {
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

fn save_capture_png(width: u32, height: u32, bgra: &[u8]) -> Result<PathBuf, String> {
    let img_dir = data_dir().join("clipboard-images");
    let _ = std::fs::create_dir_all(&img_dir);
    let ts = local_timestamp_compact(true);
    let img_path = img_dir.join(format!("capture_{ts}.png"));
    save_bgra_as_png(&img_path, width, height, bgra)?;
    Ok(img_path)
}

fn spawn_webview_host(
    plugin_id: &str,
    ui_entry: &Path,
    title: &str,
    theme: &str,
    query: Option<&str>,
    size: (&str, &str),
) -> Result<(), String> {
    let host_name = if cfg!(windows) { "tomoyo-webview-host.exe" } else { "tomoyo-webview-host" };
    let host_exe = find_sibling_exe(host_name).ok_or_else(|| format!("未找到 {host_name}"))?;
    let mut cmd = Command::new(host_exe);
    cmd.args([
        "--plugin-id", plugin_id,
        "--entry", &ui_entry.to_string_lossy(),
        "--title", title,
        "--theme", theme,
        "--width", size.0,
        "--height", size.1,
    ]);
    if let Some(q) = query {
        if plugin_id == "dev.tomoyo.translate" {
            return tomoyo_core::workbench_query::launch(&mut cmd, q)
                .map_err(|e| format!("无法向翻译窗口发送识别结果: {e}"));
        }
        cmd.args(["--query", q]);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("拉起 {title} 窗口失败: {e}"))
}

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
    // The request file above remains for compatibility only. Always pass
    // this capture's own payload, including OCR text that looks like JSON.
    spawn_webview_host("dev.tomoyo.translate", &ui_entry, "Tomoyo 多源翻译", &cfg.theme, Some(&payload.to_string()), ("820", "620"))
}

#[cfg(target_os = "linux")]
pub fn handoff_text_to_translator(text: &str) {
    let _ = spawn_translate_hybrid_viewer(text);
}

fn run_offline_ocr_json(width: u32, height: u32, bgra: &[u8]) -> Result<(PathBuf, serde_json::Value), String> {
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;

    let img_path = save_capture_png(width, height, bgra)?;
    let ocr_name = if cfg!(windows) { "tomoyo-plugin-ocr.exe" } else { "tomoyo-plugin-ocr" };
    let ocr_exe = find_sibling_exe(ocr_name).ok_or_else(|| format!("未找到 {ocr_name}"))?;
    let mut cmd = Command::new(&ocr_exe);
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
        let mut fallback = String::new();
        let mut body = false;
        for line in stdout.lines() {
            if !body && line.trim_start().starts_with("[OCR ") {
                continue;
            }
            body = true;
            if !fallback.is_empty() {
                fallback.push_str("\r\n");
            }
            fallback.push_str(line);
        }
        let clean = fallback.trim();
        serde_json::json!({
            "image_path": img_path.to_string_lossy(),
            "text": clean,
            "raw_text": clean,
            "lang_tag": "WinRT",
            "src_dims": [width, height],
            "proc_dims": [width, height],
            "elapsed_ms": 0,
        })
    });
    let _ = std::fs::write(logs_dir().join("last_ocr.json"), parsed.to_string());
    Ok((img_path, parsed))
}

fn spawn_ocr_hybrid_viewer(theme: &str, img_path: &Path, recognize_now: bool) -> Result<(), String> {
    let ui_entry = locate_plugin_ui("builtin-ocr")
        .ok_or_else(|| "未检测到离线 OCR 插件前端（请在设置中心「插件市场」安装离线 OCR 插件）".to_string())?;
    let query = if recognize_now {
        format!("recognize:{}", img_path.display())
    } else {
        img_path.to_string_lossy().into_owned()
    };
    spawn_webview_host("dev.tomoyo.ocr", &ui_entry, "Tomoyo OCR 审校", theme, Some(&query), ("1080", "680"))
}

pub(crate) fn run_offline_ocr_boxes(width: u32, height: u32, bgra: &[u8]) -> Result<serde_json::Value, String> {
    let (_, parsed) = run_offline_ocr_json(width, height, bgra)?;
    Ok(parsed)
}

pub(crate) fn run_offline_ocr_copy_text(width: u32, height: u32, bgra: &[u8]) -> Result<usize, String> {
    let (_, parsed) = run_offline_ocr_json(width, height, bgra)?;
    let text = parsed.get("text").and_then(|v| v.as_str()).unwrap_or("").trim();
    if text.is_empty() {
        return Ok(0);
    }
    copy_text_to_clipboard(text);
    Ok(text.chars().count())
}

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
