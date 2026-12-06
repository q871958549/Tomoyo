//! DeepL, OpenAI-compatible & local Ollama translation backends (`official-translate`).

use crate::engines::EngineOk;
use crate::http_curl::http_post_bytes;
use crate::store::TranslateRuntimeConfig;
use crate::style_prompt::build_llm_system_prompt;
use std::collections::BTreeMap;

pub(crate) fn run_deepl(
    secrets: &BTreeMap<String, String>,
    text: &str,
    src: &str,
    dst: &str,
) -> Result<EngineOk, String> {
    let key = secrets
        .get("deepl_api_key")
        .filter(|s| !s.trim().is_empty())
        .ok_or("未配置 DeepL API Key（请在设置中心→已安装插件→多源对照翻译中加密填入）")?;
    let endpoint = if key.ends_with(":fx") {
        "https://api-free.deepl.com/v2/translate"
    } else {
        "https://api.deepl.com/v2/translate"
    };
    let mut payload = serde_json::json!({ "text": [text], "target_lang": map_deepl_lang(dst) });
    if !src.is_empty() && src != "auto" {
        payload["source_lang"] = serde_json::json!(map_deepl_lang(src));
    }
    let auth = format!("DeepL-Auth-Key {key}");
    let resp = http_post_bytes(
        endpoint,
        &[("Authorization", &auth), ("Content-Type", "application/json")],
        payload.to_string().as_bytes(),
        9000,
        256 * 1024,
    )?;
    if resp.status_code != 200 {
        return Err(format!("DeepL HTTP {}", resp.status_code));
    }
    let v: serde_json::Value = serde_json::from_str(&resp.text_lossy()).map_err(|e| format!("DeepL JSON 解析失败: {e}"))?;
    let first = v.pointer("/translations/0").ok_or("DeepL 返回空结果")?;
    let out = first.get("text").and_then(|s| s.as_str()).ok_or("DeepL 缺少译文")?.to_string();
    let detected = first.get("detected_source_language").and_then(|s| s.as_str()).map(String::from);
    Ok(EngineOk { text: out, detected, phonetic: None, dict: None })
}

pub(crate) fn run_openai(
    cfg: &TranslateRuntimeConfig,
    secrets: &BTreeMap<String, String>,
    text: &str,
    dst: &str,
    style: &str,
) -> Result<EngineOk, String> {
    let key = secrets
        .get("openai_api_key")
        .filter(|s| !s.trim().is_empty())
        .ok_or("未配置 OpenAI 兼容 API Key（请在设置中心→已安装插件→多源对照翻译中加密填入）")?;
    let url = format!("{}/chat/completions", cfg.openai_base_url.trim_end_matches('/'));
    let sys = build_llm_system_prompt(lang_display_name(dst), style);
    let payload = serde_json::json!({
        "model": cfg.openai_model,
        "temperature": 0.1,
        "messages": [
            { "role": "system", "content": sys },
            { "role": "user", "content": text }
        ]
    });
    let auth = format!("Bearer {key}");
    let resp = http_post_bytes(
        &url,
        &[("Authorization", &auth), ("Content-Type", "application/json")],
        payload.to_string().as_bytes(),
        15_000,
        256 * 1024,
    )?;
    if resp.status_code != 200 {
        return Err(format!("OpenAI HTTP {}", resp.status_code));
    }
    let v: serde_json::Value = serde_json::from_str(&resp.text_lossy()).map_err(|e| format!("OpenAI JSON 解析失败: {e}"))?;
    let out = v
        .pointer("/choices/0/message/content")
        .and_then(|s| s.as_str())
        .ok_or("OpenAI 响应缺少译文内容")?
        .trim()
        .to_string();
    Ok(EngineOk { text: out, detected: None, phonetic: None, dict: None })
}

pub(crate) fn run_ollama(cfg: &TranslateRuntimeConfig, text: &str, dst: &str, style: &str) -> Result<EngineOk, String> {
    let url = format!("{}/api/chat", cfg.ollama_url.trim_end_matches('/'));
    let sys = build_llm_system_prompt(lang_display_name(dst), style);
    let payload = serde_json::json!({
        "model": cfg.ollama_model,
        "stream": false,
        "messages": [
            { "role": "system", "content": sys },
            { "role": "user", "content": text }
        ]
    });
    let resp = http_post_bytes(
        &url,
        &[("Content-Type", "application/json")],
        payload.to_string().as_bytes(),
        18_000,
        256 * 1024,
    )?;
    if resp.status_code != 200 {
        return Err(format!("Ollama HTTP {}（请确认本地 Ollama 服务已启动）", resp.status_code));
    }
    let v: serde_json::Value = serde_json::from_str(&resp.text_lossy()).map_err(|e| format!("Ollama JSON 解析失败: {e}"))?;
    let out = v
        .pointer("/message/content")
        .and_then(|s| s.as_str())
        .ok_or("Ollama 响应缺少译文")?
        .trim()
        .to_string();
    Ok(EngineOk { text: out, detected: None, phonetic: None, dict: None })
}

fn map_deepl_lang(code: &str) -> &'static str {
    match code {
        "zh-Hans" | "zh" | "zh-CN" => "ZH",
        "ja" => "JA",
        "ko" => "KO",
        "fr" => "FR",
        "de" => "DE",
        _ => "EN",
    }
}

fn lang_display_name(code: &str) -> &'static str {
    match code {
        "zh-Hans" | "zh" => "Simplified Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "fr" => "French",
        "de" => "German",
        _ => "English",
    }
}
