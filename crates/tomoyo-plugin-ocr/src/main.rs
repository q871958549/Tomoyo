//! On-demand offline OCR plugin (`ocr` trigger & Super Match image OCR):
//! dual-engine WinRT + optional PP-OCRv4 Mobile ONNX, 0 MB idle RAM, split-pane WebView inspector.

mod ocr_cli;
mod ocr_engine;
#[cfg(not(windows))]
mod ocr_linux;
mod ocr_net_tokens;
mod ocr_postprocess;
mod ocr_preprocess;
mod ocr_rpc;
#[cfg(windows)]
mod ocr_tsv;
#[cfg(windows)]
mod ort_ffi;
#[cfg(windows)]
mod ppocr_det;
#[cfg(windows)]
mod ppocr_layout;
#[cfg(windows)]
mod ppocr_models;
#[cfg(windows)]
mod ppocr_rec;

use ocr_cli::{error_item, hint_item, run_cli_action, run_recognize_cli, setup_item};
use ocr_engine::{
    available_ocr_languages, find_latest_clipboard_image, is_image_ext,
    recognize_image_with_engine, EnginePref, LangPref, OcrOutput,
};
use std::path::{Path, PathBuf};
use tomoyo_sdk::{
    ActionKind, ActionSpec, AttachedContext, ExecuteRequest, ExecuteResponse, IconSpec,
    OpenWebViewRequest, PluginCallRequest, PluginMeta, PreviewSpec, QueryContext, ResultCategory,
    ResultItem, TomoyoPlugin,
};

struct OcrPlugin;

impl TomoyoPlugin for OcrPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("Offline OCR (WinRT + PP-OCRv4)", env!("CARGO_PKG_VERSION"))
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let (pref, raw_mode, engine_pref, setup_mode, explicit_path) = resolve_ocr_options(ctx);
        if setup_mode {
            return vec![setup_item()];
        }
        let Some((img_path, source_label)) = resolve_target_image(ctx, explicit_path.as_deref()) else {
            return vec![setup_item(), hint_item()];
        };
        if !img_path.is_file() {
            return vec![error_item(&format!("图片文件不存在：{}", img_path.display()))];
        }

        match recognize_image_with_engine(&img_path, pref, raw_mode, engine_pref) {
            Ok(out) => {
                eprintln!(
                    "[ocr] source={source_label} dims={}x{}->{}x{} lang={} lines={} chars={} ms={}",
                    out.src_dims.0, out.src_dims.1, out.proc_dims.0, out.proc_dims.1,
                    out.lang_tag, out.lines.len(), out.text.chars().count(), out.elapsed_ms
                );
                if out.text.trim().is_empty() {
                    return vec![error_item("未在图片中识别到可读文本（可尝试 `ocr setup` 安装 PP-OCRv4 或放大截图）")];
                }
                ocr_rpc::persist_last_ocr_snapshot(&img_path, &out);
                build_ocr_result_items(&img_path, &out, source_label)
            }
            Err(err) => {
                eprintln!("[ocr] error path={} detail={err}", img_path.display());
                vec![error_item(&err)]
            }
        }
    }

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
        if req.action_id == "ocr_file" {
            return ocr_rpc::execute_ocr_file_action(req);
        }
        if req.action_id == "install_ppocr_models" {
            return match ocr_rpc::run_install_models_json() {
                Ok(v) => {
                    let mb = v.get("total_mb").and_then(|x| x.as_f64()).unwrap_or(16.0);
                    ExecuteResponse {
                        hide_window: false,
                        toast: Some(format!("✓ 已安装 PP-OCRv4 高精度引擎（{mb:.1} MB），下次 `ocr` 自动生效")),
                        ..Default::default()
                    }
                }
                Err(e) => ExecuteResponse {
                    hide_window: false,
                    toast: Some(format!("PP-OCRv4 下载安装失败：{e}")),
                    ..Default::default()
                },
            };
        }
        if req.action_id == "open_viewer" {
            let img_path = req.payload.get("image_path").and_then(|v| v.as_str()).unwrap_or("").to_string();
            return ExecuteResponse {
                hide_window: true,
                open_webview: Some(OpenWebViewRequest {
                    entry: None,
                    title: Some("Tomoyo OCR 审校窗口".into()),
                    initial_query: img_path,
                    width: Some(1080),
                    height: Some(680),
                }),
                ..Default::default()
            };
        }
        ExecuteResponse::default()
    }

    fn call(&self, req: &PluginCallRequest) -> Result<serde_json::Value, String> {
        match req.method.as_str() {
            "get_last_ocr" => {
                let fallback = req.params.get("image_path").and_then(|v| v.as_str()).unwrap_or("");
                Ok(ocr_rpc::load_last_ocr_payload(fallback))
            }
            "get_engine_status" => Ok(ocr_rpc::engine_status_json()),
            "install_ppocr_models" => ocr_rpc::run_install_models_json(),
            "re_recognize" => ocr_rpc::execute_re_recognize(req),
            other => Err(format!("unsupported OCR RPC method `{other}`")),
        }
    }
}

fn resolve_ocr_options(ctx: &QueryContext) -> (LangPref, bool, EnginePref, bool, Option<String>) {
    let (mut pref, mut raw_mode, explicit_engine, setup_mode, explicit_path) = parse_ocr_flags(&ctx.args);
    let tokens: Vec<String> = ctx.args.split_whitespace().map(|s| s.to_ascii_lowercase()).collect();
    let has_lang_arg = tokens.iter().any(|t| matches!(t.as_str(), "en" | "eng" | "english" | "zh" | "cn" | "chinese"));
    if !has_lang_arg {
        match ctx.plugin_settings.get("default_lang").and_then(|v| v.as_str()) {
            Some("zh") => pref = LangPref::Zh,
            Some("en") => pref = LangPref::En,
            _ => {}
        }
    }
    if !raw_mode && ctx.plugin_settings.get("raw_output").and_then(|v| v.as_bool()) == Some(true) {
        raw_mode = true;
    }
    let engine_pref = explicit_engine.unwrap_or_else(|| {
        EnginePref::from_setting(ctx.plugin_settings.get("engine").and_then(|v| v.as_str()))
    });
    (pref, raw_mode, engine_pref, setup_mode, explicit_path)
}

fn parse_ocr_flags(raw: &str) -> (LangPref, bool, Option<EnginePref>, bool, Option<String>) {
    let mut pref = LangPref::Auto;
    let mut raw_mode = false;
    let mut engine = None;
    let mut setup_mode = false;
    let mut rest_parts: Vec<&str> = Vec::new();
    for tok in raw.split_whitespace() {
        match tok.to_ascii_lowercase().as_str() {
            "en" | "eng" | "english" if rest_parts.is_empty() => pref = LangPref::En,
            "zh" | "cn" | "chinese" if rest_parts.is_empty() => pref = LangPref::Zh,
            "raw" if rest_parts.is_empty() => raw_mode = true,
            "ppocr" | "v4" | "onnx" if rest_parts.is_empty() => engine = Some(EnginePref::Ppocr),
            "winrt" if rest_parts.is_empty() => engine = Some(EnginePref::Winrt),
            "setup" | "install" | "models" if rest_parts.is_empty() => setup_mode = true,
            _ => rest_parts.push(tok),
        }
    }
    let cleaned = rest_parts.join(" ").trim().trim_matches('"').to_string();
    (pref, raw_mode, engine, setup_mode, (!cleaned.is_empty()).then_some(cleaned))
}

#[cfg(test)]
fn parse_ocr_args(raw: &str) -> (LangPref, bool, Option<String>) {
    let (p, r, _, _, s) = parse_ocr_flags(raw);
    (p, r, s)
}

fn resolve_target_image(ctx: &QueryContext, explicit_path: Option<&str>) -> Option<(PathBuf, &'static str)> {
    if let Some(p) = explicit_path {
        return Some((PathBuf::from(p), "路径参数"));
    }
    if let Some(att) = ctx.attached.as_ref() {
        match att {
            AttachedContext::Image { path, .. } => return Some((PathBuf::from(path), "粘贴图片")),
            AttachedContext::Files { paths } => {
                if let Some(p) = paths.iter().map(PathBuf::from).find(|p| is_image_ext(p)) {
                    return Some((p, "粘贴文件"));
                }
            }
        }
    }
    find_latest_clipboard_image().map(|p| (p, "最近剪贴板截图"))
}

fn build_ocr_result_items(img_path: &Path, out: &OcrOutput, source_label: &str) -> Vec<ResultItem> {
    let lines_n = out.lines.len();
    let chars_n = out.text.chars().count();
    let merged_single: String = out.lines.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
    let preview_body = match &out.lang_note {
        Some(note) => format!("⚠ {note}\n\n{}", out.text),
        None => out.text.clone(),
    };
    let scale_tag = if out.proc_dims != out.src_dims {
        format!("{}×{}→{}×{}", out.src_dims.0, out.src_dims.1, out.proc_dims.0, out.proc_dims.1)
    } else {
        format!("{}×{}", out.src_dims.0, out.src_dims.1)
    };

    let mut items = Vec::with_capacity(8);
    items.push(ResultItem {
        id: "ocr:viewer".into(),
        provider_id: "dev.tomoyo.ocr".into(),
        title: format!("打开 OCR 审校与编辑窗口（{lines_n} 行 · {chars_n} 字）"),
        subtitle: format!("{source_label} · {scale_tag} · {} · {} ms · 原图对照 / 自由划选复制 / 切引擎重识", out.lang_tag, out.elapsed_ms),
        category: ResultCategory::Plugin,
        score: 10_800,
        icon: IconSpec::Monogram("OCR".into()),
        badge: Some(out.lang_tag.clone()),
        copy_text: Some(out.text.clone()),
        actions: vec![
            ActionSpec {
                id: "open_viewer".into(),
                label: "打开原图对照与可编辑窗口".into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: "dev.tomoyo.ocr".into(),
                    action_id: "open_viewer".into(),
                    payload: serde_json::json!({ "image_path": img_path.to_string_lossy() }),
                },
            },
            ActionSpec {
                id: "copy_all".into(),
                label: "复制全部识别文本".into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::CopyText { text: out.text.clone(), paste_immediately: false },
            },
            ActionSpec {
                id: "copy_single_line".into(),
                label: "合并为单行并复制".into(),
                shortcut: Some("Shift+Enter".into()),
                kind: ActionKind::CopyText { text: merged_single.clone(), paste_immediately: false },
            },
        ],
        preview: Some(PreviewSpec::Text { title: format!("OCR 识别全文 ({lines_n} 行 · {})", out.lang_tag), body: preview_body.clone() }),
    });

    let first_snippet: String = merged_single.chars().take(60).collect();
    items.push(ResultItem {
        id: "ocr:copy_all".into(),
        provider_id: "dev.tomoyo.ocr".into(),
        title: format!("复制全文：{first_snippet}"),
        subtitle: "Enter 复制到剪贴板 · Ctrl+Enter 直接贴回原窗口 · Shift+Enter 复制单行".into(),
        category: ResultCategory::Clipboard,
        score: 10_600,
        icon: IconSpec::Monogram("TXT".into()),
        badge: Some(format!("{lines_n} 行")),
        copy_text: Some(out.text.clone()),
        actions: vec![
            ActionSpec { id: "copy_only".into(), label: "复制全部文本到剪贴板".into(), shortcut: Some("Enter".into()), kind: ActionKind::CopyText { text: out.text.clone(), paste_immediately: false } },
            ActionSpec { id: "paste_all".into(), label: "复制并直接粘贴到原窗口".into(), shortcut: Some("Ctrl+Enter".into()), kind: ActionKind::CopyText { text: out.text.clone(), paste_immediately: true } },
            ActionSpec { id: "copy_merged".into(), label: "去除换行合并为单行复制".into(), shortcut: Some("Shift+Enter".into()), kind: ActionKind::CopyText { text: merged_single, paste_immediately: false } },
        ],
        preview: Some(PreviewSpec::Text { title: format!("OCR 识别全文 ({lines_n} 行 · {})", out.lang_tag), body: preview_body }),
    });

    let mut seen = std::collections::HashSet::new();
    for (idx, line) in out.lines.iter().map(|l| l.trim()).filter(|l| l.chars().count() >= 3 && seen.insert((*l).to_string())).take(6).enumerate() {
        items.push(ResultItem {
            id: format!("ocr:line:{idx}"),
            provider_id: "dev.tomoyo.ocr".into(),
            title: line.chars().take(76).collect(),
            subtitle: format!("第 {} 条识别行 · Enter 复制该行 · Ctrl+Enter 直贴该行", idx + 1),
            category: ResultCategory::Clipboard,
            score: 10_400 - (idx as i64 * 10),
            icon: IconSpec::Monogram("LN".into()),
            badge: Some(format!("L{}", idx + 1)),
            copy_text: Some(line.to_string()),
            actions: vec![
                ActionSpec { id: "copy_line".into(), label: "复制该行".into(), shortcut: Some("Enter".into()), kind: ActionKind::CopyText { text: line.to_string(), paste_immediately: false } },
                ActionSpec { id: "paste_line".into(), label: "直贴该行到原窗口".into(), shortcut: Some("Ctrl+Enter".into()), kind: ActionKind::CopyText { text: line.to_string(), paste_immediately: true } },
            ],
            preview: Some(PreviewSpec::Text { title: format!("单行内容 (#{})", idx + 1), body: line.to_string() }),
        });
    }
    items
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--self-test") {
        let langs = available_ocr_languages();
        let engine_kind = if cfg!(windows) { "WinRT+PP-OCRv4" } else { "Tesseract" };
        println!("[OK] tomoyo-plugin-ocr {engine_kind} languages: {:?}", langs);
        return;
    }
    if run_cli_action(&args) {
        return;
    }
    if args.len() >= 2 && args[0] == "--recognize" {
        run_recognize_cli(&args);
        return;
    }
    tomoyo_sdk::run(OcrPlugin);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_available_ocr_languages_without_panicking() {
        let langs = available_ocr_languages();
        assert!(!langs.is_empty() || cfg!(not(windows)));
    }

    #[test]
    fn parses_ocr_language_and_raw_flags() {
        assert_eq!(parse_ocr_args("en"), (LangPref::En, false, None));
        assert_eq!(parse_ocr_args("raw C:\\a.png"), (LangPref::Auto, true, Some("C:\\a.png".into())));
        assert_eq!(parse_ocr_args("zh \"D:\\my shot.png\""), (LangPref::Zh, false, Some("D:\\my shot.png".into())));
        let mut ctx = QueryContext::new("ocr", 1, 10);
        ctx.args.clear();
        ctx.plugin_settings.insert("default_lang".into(), serde_json::json!("en"));
        ctx.plugin_settings.insert("raw_output".into(), serde_json::json!(true));
        ctx.plugin_settings.insert("engine".into(), serde_json::json!("winrt"));
        let (lang, raw, eng, setup, path) = resolve_ocr_options(&ctx);
        assert_eq!((lang, raw, eng, setup, path), (LangPref::En, true, EnginePref::Winrt, false, None));
    }
}
