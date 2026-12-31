//! Parallel multi-engine translation adapters (Google, MyMemory+Youdao, DeepL, OpenAI, Ollama).

use crate::engines_llm::{run_deepl, run_ollama, run_openai};
use crate::http_curl::{http_get_with_headers, url_encode_component};
use crate::mymemory::run_mymemory;
use crate::store::{TranslateRuntimeConfig, TranslateStore};
use crate::style_prompt::{normalize_style, style_label_zh};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::Instant;

const MAX_INPUT_CHARS: usize = 4000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineTranslation {
    pub engine_id: String,
    pub engine_name: String,
    pub ok: bool,
    pub translated: String,
    pub detected_lang: Option<String>,
    pub phonetic: Option<String>,
    pub extra_dict: Option<String>,
    pub error: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranslateBatchResponse {
    pub source_text: String,
    pub target_lang: String,
    pub results: Vec<EngineTranslation>,
}

pub fn resolve_target_lang(text: &str, target: &str) -> String {
    let t = target.trim();
    if !t.is_empty() && t != "auto" {
        return t.to_string();
    }
    let total = text.chars().filter(|c| !c.is_whitespace()).count().max(1);
    let cjk = text
        .chars()
        .filter(|c| matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}'))
        .count();
    if cjk * 5 >= total { "en".into() } else { "zh-Hans".into() }
}

pub fn translate_parallel(
    cfg: &TranslateRuntimeConfig,
    secrets: &BTreeMap<String, String>,
    raw_text: &str,
    source_lang: &str,
    requested_target: &str,
    requested_style: &str,
) -> (TranslateBatchResponse, TranslateStore) {
    let style = normalize_style(requested_style);
    let text: String = raw_text.trim().chars().take(MAX_INPUT_CHARS).collect();
    let eff_target = resolve_target_lang(
        &text,
        if requested_target.is_empty() { &cfg.target_lang } else { requested_target },
    );
    let mut store = TranslateStore::load_default();
    if text.is_empty() {
        return (
            TranslateBatchResponse { source_text: text, target_lang: eff_target, results: Vec::new() },
            store,
        );
    }

    let engine_ids = if cfg.engines.is_empty() {
        vec!["google".into(), "mymemory".into()]
    } else {
        cfg.engines.clone()
    };

    let results: Vec<EngineTranslation> = std::thread::scope(|s| {
        let handles: Vec<_> = engine_ids
            .iter()
            .map(|id| {
                let id_ref = id.as_str();
                let txt_ref = text.as_str();
                let tgt_ref = eff_target.as_str();
                s.spawn(move || run_engine(id_ref, cfg, secrets, txt_ref, source_lang, tgt_ref, style))
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });

    if let Some(first_ok) = results.iter().find(|r| r.ok && !r.translated.trim().is_empty()) {
        store.record_history(&text, &first_ok.translated, &eff_target, &first_ok.engine_name);
        store.save_default();
    }

    (
        TranslateBatchResponse { source_text: text, target_lang: eff_target, results },
        store,
    )
}

fn run_engine(
    engine_id: &str,
    cfg: &TranslateRuntimeConfig,
    secrets: &BTreeMap<String, String>,
    text: &str,
    source_lang: &str,
    target_lang: &str,
    style: &str,
) -> EngineTranslation {
    let started = Instant::now();
    let suffix = if style == "standard" { String::new() } else { format!(" · {}", style_label_zh(style)) };
    let (name, res) = match engine_id {
        "google" | "bing" => ("Google 翻译".to_string(), run_google(text, source_lang, target_lang)),
        "mymemory" => ("MyMemory / 有道词典".to_string(), run_mymemory(text, source_lang, target_lang)),
        "deepl" => ("DeepL".to_string(), run_deepl(secrets, text, source_lang, target_lang)),
        "openai" => (format!("OpenAI 兼容{suffix}"), run_openai(cfg, secrets, text, target_lang, style)),
        "ollama" => (format!("Ollama 本地模型{suffix}"), run_ollama(cfg, text, target_lang, style)),
        _ => ("Unknown".to_string(), Err(format!("未知翻译引擎: {engine_id}"))),
    };
    let elapsed_ms = started.elapsed().as_millis() as u64;
    match res {
        Ok(ok) => EngineTranslation {
            engine_id: engine_id.into(),
            engine_name: name,
            ok: true,
            translated: ok.text,
            detected_lang: ok.detected,
            phonetic: ok.phonetic,
            extra_dict: ok.dict,
            error: None,
            elapsed_ms,
        },
        Err(err) => EngineTranslation {
            engine_id: engine_id.into(),
            engine_name: name,
            ok: false,
            translated: String::new(),
            detected_lang: None,
            phonetic: None,
            extra_dict: None,
            error: Some(err),
            elapsed_ms,
        },
    }
}

pub(crate) struct EngineOk {
    pub text: String,
    pub detected: Option<String>,
    pub phonetic: Option<String>,
    pub dict: Option<String>,
}

fn run_google(text: &str, src: &str, dst: &str) -> Result<EngineOk, String> {
    const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
    let sl = if src.is_empty() || src == "auto" { "auto" } else { map_mymemory_lang(src) };
    let tl = map_mymemory_lang(dst);
    let mut last_status = 0u16;
    for client in ["gtx", "dict-chrome-ex"] {
        let url = format!(
            "https://translate.googleapis.com/translate_a/single?client={client}&sl={}&tl={}&dt=t&q={}",
            url_encode_component(sl),
            url_encode_component(tl),
            url_encode_component(text)
        );
        let resp = http_get_with_headers(&url, &[("User-Agent", UA)], 8000, 256 * 1024)?;
        if resp.status_code == 200 {
            return parse_google_response(&resp.text_lossy());
        }
        last_status = resp.status_code;
        if resp.status_code != 429 {
            break;
        }
    }
    Err(format!("Google HTTP {last_status}"))
}

fn parse_google_response(raw: &str) -> Result<EngineOk, String> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| format!("Google JSON 解析失败: {e}"))?;
    let segs = v.as_array().and_then(|a| a.first()).and_then(|s| s.as_array()).ok_or("Google 返回空结果")?;
    let mut translated = String::new();
    for seg in segs {
        if let Some(piece) = seg.as_array().and_then(|a| a.first()).and_then(|x| x.as_str()) {
            translated.push_str(piece);
        }
    }
    if translated.trim().is_empty() {
        return Err("Google 缺少译文字段".into());
    }
    let detected = v.as_array().and_then(|a| a.get(2)).and_then(|x| x.as_str()).map(String::from);
    Ok(EngineOk { text: translated, detected, phonetic: None, dict: None })
}

pub(crate) fn map_mymemory_lang(code: &str) -> &'static str {
    match code {
        "zh-Hans" | "zh" | "zh-CN" => "zh-CN",
        "ja" => "ja",
        "ko" => "ko",
        "fr" => "fr",
        "de" => "de",
        _ => "en",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_auto_target_lang_and_parses_google_json() {
        assert_eq!(resolve_target_lang("人工智能启动器", "auto"), "en");
        assert_eq!(resolve_target_lang("Hello plugin world", "auto"), "zh-Hans");
        let parsed = parse_google_response(r#"[[["你好","Hello",null,null,10]],null,"en"]"#).unwrap();
        assert_eq!(parsed.text, "你好");
        assert_eq!(parsed.detected.as_deref(), Some("en"));
    }
}
