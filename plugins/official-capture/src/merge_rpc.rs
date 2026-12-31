//! Multi-image merge execution (`tomoyo/execute`) and Merge Studio Hybrid RPC (`tomoyo/call`).

use crate::{locate_capture_bin, spawn_capture_args};
use base64::Engine;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use tomoyo_sdk::{ExecuteRequest, ExecuteResponse, OpenWebViewRequest, PluginCallRequest};

const MAX_STAGE_BYTES: usize = 25 * 1024 * 1024;

struct TempSpecFile(PathBuf);
impl Drop for TempSpecFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn tomoyo_data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("TOMOYO_DATA_DIR")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom.trim());
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local).join("Tomoyo");
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg.trim()).join("tomoyo");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".local").join("share").join("tomoyo");
    }
    std::env::temp_dir().join("tomoyo")
}

fn run_capture_cli_json(flag: &str, payload: &Value) -> Result<Value, String> {
    let exe = locate_capture_bin()?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = std::env::temp_dir().join(format!("tomoyo_merge_{}_{nanos}.json", std::process::id()));
    std::fs::write(&tmp_path, payload.to_string()).map_err(|e| format!("写临时参数失败: {e}"))?;
    let _guard = TempSpecFile(tmp_path.clone());

    let spec_arg = tmp_path.to_string_lossy().into_owned();
    let run_with_flags = |flags: u32| -> std::io::Result<std::process::Output> {
        let mut cmd = Command::new(&exe);
        cmd.args([flag, &spec_arg]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(flags);
        }
        #[cfg(not(windows))]
        let _ = flags;
        cmd.output()
    };
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let out = match run_with_flags(CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB) {
        Ok(o) => o,
        Err(_) => run_with_flags(CREATE_NO_WINDOW).map_err(|e| format!("执行合并进程失败: {e}"))?,
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let last_line = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if last_line.is_empty() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let err_tail = stderr.trim();
        return Err(format!(
            "合并进程未返回输出 (exit={}{}{})",
            out.status,
            if err_tail.is_empty() { "" } else { ", stderr=" },
            err_tail
        ));
    }
    let val: Value = serde_json::from_str(last_line).map_err(|e| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let err_tail = stderr.trim();
        if err_tail.is_empty() {
            format!("解析合并输出失败 ({e}): {last_line}")
        } else {
            format!("解析合并输出失败 ({e}): {last_line} | stderr={err_tail}")
        }
    })?;
    if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        Ok(val)
    } else {
        let msg = val.get("error").and_then(|v| v.as_str()).unwrap_or("合并图片失败");
        Err(msg.to_string())
    }
}

fn collect_recent_clipboard_images(limit: usize, newest_first: bool) -> Vec<(PathBuf, u64, u64)> {
    let dir = tomoyo_data_dir().join("clipboard-images");
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut rows: Vec<(PathBuf, u64, u64)> = rd
        .flatten()
        .filter_map(|ent| {
            let p = ent.path();
            if !p.is_file() { return None; }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "bmp") { return None; }
            let meta = ent.metadata().ok()?;
            let bytes = meta.len();
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some((p, bytes, mtime))
        })
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.2));
    rows.truncate(limit);
    if !newest_first {
        rows.reverse();
    }
    rows
}

fn format_bytes(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.1} MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{} KB", (b / 1024).max(1))
    } else {
        format!("{b} B")
    }
}

fn merge_save_dir(req: &ExecuteRequest) -> String {
    req.plugin_settings
        .get("save_dir")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

pub(crate) fn attached_image_paths(attached: Option<&tomoyo_sdk::AttachedContext>) -> Vec<String> {
    let Some(tomoyo_sdk::AttachedContext::Files { paths }) = attached else {
        return Vec::new();
    };
    paths
        .iter()
        .filter(|p| {
            matches!(
                Path::new(p).extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref(),
                Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" | "ico")
            )
        })
        .cloned()
        .collect()
}

pub(crate) fn handle_merge_execute(req: &ExecuteRequest) -> Option<ExecuteResponse> {
    let act = req.action_id.as_str();
    if act == "open_merge_studio" {
        let mut paths: Vec<String> = req
            .payload
            .get("paths")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default();
        if paths.is_empty() {
            paths = collect_recent_clipboard_images(4, false)
                .into_iter()
                .map(|(p, _, _)| p.to_string_lossy().into_owned())
                .collect();
        }
        let layout = req.payload.get("layout").and_then(|v| v.as_str()).unwrap_or("vertical");
        let init = json!({ "paths": paths, "layout": layout }).to_string();
        return Some(ExecuteResponse {
            hide_window: true,
            open_webview: Some(OpenWebViewRequest {
                entry: Some("ui/merge.html".into()),
                title: Some("Tomoyo 拼图工作台 · Image Merge Studio".into()),
                initial_query: init,
                width: Some(1020),
                height: Some(700),
            }),
            ..Default::default()
        });
    }

    if !matches!(
        act,
        "merge_vertical" | "merge_horizontal" | "merge_grid" | "merge_recent_clipboard"
    ) {
        return None;
    }

    let mut payload = req.payload.clone();
    let obj = payload.as_object_mut()?;
    if obj.get("save_dir").and_then(|v| v.as_str()).unwrap_or("").is_empty() {
        obj.insert("save_dir".into(), json!(merge_save_dir(req)));
    }
    let paths_empty = obj
        .get("paths")
        .and_then(|v| v.as_array())
        .is_none_or(|a| a.len() < 2);
    if paths_empty {
        let n = obj.get("recent_count").and_then(|v| v.as_u64()).unwrap_or(2).clamp(2, 8) as usize;
        let recent: Vec<String> = collect_recent_clipboard_images(n, false)
            .into_iter()
            .map(|(p, _, _)| p.to_string_lossy().into_owned())
            .collect();
        if recent.len() < 2 {
            return Some(ExecuteResponse {
                toast: Some("至少需要 2 张图片（可复制图片文件进 Tomoyo，或打开拼图工作台添加）".into()),
                ..Default::default()
            });
        }
        obj.insert("paths".into(), json!(recent));
    }
    if !obj.contains_key("layout") {
        let def_l = match act {
            "merge_horizontal" => "horizontal",
            "merge_grid" => "grid",
            _ => "vertical",
        };
        obj.insert("layout".into(), json!(def_l));
    }
    let save_enabled = obj.get("save").and_then(|v| v.as_bool()).unwrap_or(true);
    let pin_after = obj.get("pin").and_then(|v| v.as_bool()).unwrap_or(false);
    let reveal_after = default_reveal_enabled(
        save_enabled,
        pin_after,
        obj.get("reveal").and_then(|v| v.as_bool()),
    );
    if !obj.contains_key("reveal") && reveal_after {
        obj.insert("reveal".into(), json!(true));
    }

    match run_capture_cli_json("--merge-spec", &payload) {
        Ok(res) => {
            let count = res.get("count").and_then(|v| v.as_u64()).unwrap_or(2);
            let w = res.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
            let h = res.get("height").and_then(|v| v.as_u64()).unwrap_or(0);
            let bytes = res.get("bytes").and_then(|v| v.as_u64()).unwrap_or(0);
            let copied = res.get("copied").and_then(|v| v.as_bool()).unwrap_or(false);
            let saved_path = res.get("path").and_then(|v| v.as_str()).map(String::from);

            if pin_after && let Some(ref sp) = saved_path {
                let _ = spawn_capture_args(&["--pin", sp], false);
            }
            let should_hide = should_hide_after_merge(pin_after, reveal_after, saved_path.is_some());
            let sz = if bytes > 0 { format!(" · {}", format_bytes(bytes)) } else { String::new() };
            let tail = match (copied, saved_path.is_some(), pin_after, reveal_after) {
                (_, _, true, _) => " · 已贴图置顶并保存",
                (true, true, false, true) => " · 已复制剪贴板并定位成品",
                (false, true, false, true) => " · 已保存并定位成品",
                (true, true, false, false) => " · 已复制到剪贴板并保存",
                (true, false, false, _) => " · 已复制到剪贴板",
                (false, true, false, false) => " · 已保存到图片目录",
                _ => "",
            };
            Some(ExecuteResponse {
                hide_window: should_hide,
                toast: Some(format!("✓ 已拼接 {count} 张图片（{w}×{h}{sz}）{tail}")),
                ..Default::default()
            })
        }
        Err(e) => Some(ExecuteResponse {
            toast: Some(format!("合并失败: {e}")),
            ..Default::default()
        }),
    }
}

fn handle_stage_image(params: &Value) -> Result<Value, String> {
    let data_url = params
        .get("data_url")
        .and_then(|v| v.as_str())
        .ok_or("缺少 data_url")?;
    let (header, b64_body) = data_url.split_once(',').unwrap_or(("", data_url));
    let ext = if header.contains("jpeg") || header.contains("jpg") {
        "jpg"
    } else if header.contains("webp") {
        "webp"
    } else {
        "png"
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64_body.trim())
        .map_err(|e| format!("图片编码解析失败: {e}"))?;
    if bytes.is_empty() || bytes.len() > MAX_STAGE_BYTES {
        return Err("单张图片大小超出 25 MB 限制".into());
    }
    let stage_dir = std::env::temp_dir().join("tomoyo-merge-stage");
    let _ = std::fs::create_dir_all(&stage_dir);
    let raw_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("image");
    let stem: String = Path::new(raw_name)
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(32)
        .collect();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let out = stage_dir.join(format!("{}_{}.{ext}", if stem.is_empty() { "img" } else { &stem }, nanos));
    std::fs::write(&out, &bytes).map_err(|e| format!("缓存图片失败: {e}"))?;
    Ok(json!({ "ok": true, "path": out.to_string_lossy() }))
}

fn default_reveal_enabled(save_enabled: bool, pin_after: bool, explicit_reveal: Option<bool>) -> bool {
    explicit_reveal.unwrap_or(save_enabled && !pin_after)
}

fn should_hide_after_merge(pin_after: bool, reveal_after: bool, has_saved_path: bool) -> bool {
    pin_after || (reveal_after && has_saved_path)
}

pub(crate) fn handle_merge_call(req: &PluginCallRequest) -> Result<Value, String> {
    match req.method.as_str() {
        "inspect_images" => run_capture_cli_json("--merge-inspect", &req.params),
        "render_preview" => run_capture_cli_json("--merge-preview", &req.params),
        "execute_merge" => {
            let mut spec = req.params.clone();
            if let Some(obj) = spec.as_object_mut()
                && obj.get("save_dir").and_then(|v| v.as_str()).unwrap_or("").is_empty()
                && let Some(sd) = req.plugin_settings.get("save_dir").and_then(|v| v.as_str())
            {
                obj.insert("save_dir".into(), json!(sd));
            }
            let pin_after = spec.get("pin").and_then(|v| v.as_bool()).unwrap_or(false);
            let res = run_capture_cli_json("--merge-spec", &spec)?;
            if pin_after && let Some(sp) = res.get("path").and_then(|v| v.as_str()) {
                let _ = spawn_capture_args(&["--pin", sp], false);
            }
            Ok(res)
        }
        "recent_clipboard_images" => {
            let lim = req.params.get("limit").and_then(|v| v.as_u64()).unwrap_or(12).clamp(1, 24) as usize;
            let items: Vec<Value> = collect_recent_clipboard_images(lim, true)
                .into_iter()
                .map(|(p, bytes, mtime)| {
                    json!({
                        "path": p.to_string_lossy(),
                        "name": p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                        "bytes": bytes,
                        "mtime_secs": mtime,
                    })
                })
                .collect();
            Ok(json!({ "ok": true, "items": items }))
        }
        "stage_image_data" => handle_stage_image(&req.params),
        other => Err(format!("unsupported capture RPC method `{other}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_reveal_and_hide_rules_match_export_modes() {
        assert!(default_reveal_enabled(true, false, None));
        assert!(!default_reveal_enabled(true, true, None));
        assert!(!default_reveal_enabled(false, false, None));
        assert!(!default_reveal_enabled(true, false, Some(false)));
        assert!(default_reveal_enabled(true, true, Some(true)));

        assert!(should_hide_after_merge(false, true, true));
        assert!(!should_hide_after_merge(false, true, false));
        assert!(should_hide_after_merge(true, false, true));
        assert!(!should_hide_after_merge(false, false, true));
    }
}
