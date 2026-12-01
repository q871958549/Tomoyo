//! CLI `--recognize`, `--install-models`, `--models-status`, and fallback hint/error card builders.

use crate::ocr_engine::{available_ocr_languages, recognize_image_with_engine, EnginePref, LangPref};
use crate::ocr_rpc;
use std::path::Path;
use tomoyo_sdk::{ActionKind, ActionSpec, IconSpec, PreviewSpec, ResultCategory, ResultItem};

pub(crate) fn hint_item() -> ResultItem {
    let langs = available_ocr_languages().join(", ");
    let eng_info = ocr_rpc::engine_summary_label();
    ResultItem {
        id: "ocr:hint".into(),
        provider_id: "dev.tomoyo.ocr".into(),
        title: "离线 WinRT / PP-OCRv4 双引擎文字识别（免贴图直识最近截图）".into(),
        subtitle: "用法：截图后输入 ocr / ocr en / ocr zh / ocr ppocr / ocr winrt / ocr setup".into(),
        category: ResultCategory::Plugin,
        score: 9_100,
        icon: IconSpec::Monogram("OCR".into()),
        badge: Some("OCR".into()),
        copy_text: None,
        actions: vec![],
        preview: Some(PreviewSpec::KeyValue {
            title: "Tomoyo Offline OCR".into(),
            entries: vec![
                ("Engines".into(), eng_info),
                ("Idle RAM".into(), "0 MB (Auto-reaped after 15s)".into()),
                ("Languages".into(), if langs.is_empty() { "None detected".into() } else { langs }),
                ("Options".into(), "ocr | ocr en | ocr zh | ocr ppocr | ocr winrt | ocr setup".into()),
            ],
        }),
    }
}

pub(crate) fn setup_item() -> ResultItem {
    let st = ocr_rpc::engine_status_json();
    let installed = st.get("installed").and_then(|v| v.as_bool()).unwrap_or(false);
    let dir = st.get("dir").and_then(|v| v.as_str()).unwrap_or("");
    let total_mb = st.get("total_mb").and_then(|v| v.as_f64()).unwrap_or(0.0);
    ResultItem {
        id: "ocr:setup".into(),
        provider_id: "dev.tomoyo.ocr".into(),
        title: if installed {
            format!("PP-OCRv4 高精度离线引擎已就绪（{total_mb:.1} MB）")
        } else {
            "一键下载安装 PP-OCRv4 离线高精度 OCR 引擎（约 15-18 MB）".into()
        },
        subtitle: if installed {
            format!("模型目录：{dir} · 已默认启用，识别彩色背景与极小字准确率 99%+")
        } else {
            format!("将下载至 {dir}，安装后免联网即开即用，闲置 15s 仍保持 0 MB 内存")
        },
        category: ResultCategory::Plugin,
        score: 9_900,
        icon: IconSpec::Monogram("V4".into()),
        badge: Some(if installed { "已安装" } else { "安装引擎" }.into()),
        copy_text: None,
        actions: if installed {
            vec![]
        } else {
            vec![ActionSpec {
                id: "install_ppocr_models".into(),
                label: "立即下载安装 PP-OCRv4 模型包 (~16 MB)".into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: "dev.tomoyo.ocr".into(),
                    action_id: "install_ppocr_models".into(),
                    payload: serde_json::json!({}),
                },
            }]
        },
        preview: Some(PreviewSpec::KeyValue {
            title: "PP-OCRv4 Mobile ONNX 离线包".into(),
            entries: vec![
                ("状态".into(), if installed { "已安装" } else { "未安装（当前由 WinRT 兜底）" }.into()),
                ("安装目录".into(), dir.to_string()),
                ("组件".into(), "onnxruntime.dll + PP-OCRv4_det + PP-OCRv4_rec + 6623 字词典".into()),
            ],
        }),
    }
}

pub(crate) fn error_item(msg: &str) -> ResultItem {
    ResultItem {
        id: "ocr:err".into(),
        provider_id: "dev.tomoyo.ocr".into(),
        title: "OCR 识别提示".into(),
        subtitle: msg.to_string(),
        category: ResultCategory::Plugin,
        score: 9_000,
        icon: IconSpec::Monogram("OCR".into()),
        badge: Some("ERR".into()),
        copy_text: Some(msg.to_string()),
        actions: vec![],
        preview: Some(PreviewSpec::Text {
            title: "OCR 异常详情".into(),
            body: msg.to_string(),
        }),
    }
}

pub(crate) fn run_cli_action(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--models-status") {
        println!("{}", ocr_rpc::engine_status_json());
        return true;
    }
    if args.iter().any(|a| a == "--install-models") {
        match ocr_rpc::run_install_models_json() {
            Ok(v) => {
                println!("{v}");
                return true;
            }
            Err(e) => {
                eprintln!("[OCR INSTALL ERROR] {e}");
                std::process::exit(1);
            }
        }
    }
    false
}

pub(crate) fn run_recognize_cli(args: &[String]) {
    let raw_mode = args.iter().any(|a| a == "--raw");
    let json_mode = args.iter().any(|a| a == "--json");
    let lang_flag = args.windows(2).find(|w| w[0] == "--lang").map(|w| w[1].to_ascii_lowercase());
    let eng_flag = args.windows(2).find(|w| w[0] == "--engine").map(|w| w[1].to_ascii_lowercase());
    let pref = if args.iter().any(|a| a == "--en") || lang_flag.as_deref() == Some("en") {
        LangPref::En
    } else if args.iter().any(|a| a == "--zh") || lang_flag.as_deref() == Some("zh") {
        LangPref::Zh
    } else {
        LangPref::Auto
    };
    let engine_pref = EnginePref::from_setting(eng_flag.as_deref());
    let img_path = Path::new(&args[1]);
    match recognize_image_with_engine(img_path, pref, raw_mode, engine_pref) {
        Ok(out) => {
            ocr_rpc::persist_last_ocr_snapshot(img_path, &out);
            if json_mode {
                let snap = serde_json::json!({
                    "image_path": img_path.to_string_lossy(),
                    "text": out.text,
                    "raw_text": out.raw_text,
                    "lang_tag": out.lang_tag,
                    "lang_note": out.lang_note,
                    "lines_count": out.lines.len(),
                    "chars_count": out.text.chars().count(),
                    "src_dims": [out.src_dims.0, out.src_dims.1],
                    "proc_dims": [out.proc_dims.0, out.proc_dims.1],
                    "elapsed_ms": out.elapsed_ms,
                });
                println!("{snap}");
            } else {
                println!(
                    "[OCR {} | {} line(s) | {}x{}->{}x{} | {} ms]\n{}",
                    out.lang_tag, out.lines.len(), out.src_dims.0, out.src_dims.1,
                    out.proc_dims.0, out.proc_dims.1, out.elapsed_ms, out.text
                );
            }
        }
        Err(e) => {
            eprintln!("[OCR ERROR] {e}");
            std::process::exit(1);
        }
    }
}
