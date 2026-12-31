//! MyMemory chunked translation adapter with quota checks, strict total deadline, and Youdao rescue.

use crate::engines::{map_mymemory_lang, EngineOk};
use crate::http_curl::{http_get, url_encode_component};
use std::time::{Duration, Instant};

const MYMEMORY_MAX_BYTES: usize = 420;
const MYMEMORY_MAX_CHUNKS: usize = 4;
const MYMEMORY_BUDGET_MS: u64 = 7500;

pub(crate) fn guess_mymemory_src(text: &str, mm_dst: &str) -> &'static str {
    let (mut total, mut cjk, mut ja, mut ko, mut ru) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for ch in text.chars() {
        if ch.is_whitespace() { continue; }
        total += 1;
        match ch {
            '\u{3040}'..='\u{30FF}' => ja += 1,
            '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' => ko += 1,
            '\u{0400}'..='\u{04FF}' => ru += 1,
            '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}' => cjk += 1,
            _ => {}
        }
    }
    let total = total.max(1);
    let mut guess = if ja > 0 && ja >= ko && ja * 10 >= total {
        "ja"
    } else if ko > 0 && ko * 10 >= total {
        "ko"
    } else if ru > 0 && ru * 5 >= total {
        "ru"
    } else if cjk * 5 >= total {
        "zh-CN"
    } else {
        "en"
    };
    if guess == mm_dst {
        guess = if mm_dst == "en" { "zh-CN" } else { "en" };
    }
    guess
}

pub(crate) fn split_mymemory_chunks(text: &str, max_bytes: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() { return Vec::new(); }
    if trimmed.len() <= max_bytes { return vec![trimmed.to_string()]; }
    let mut pieces = Vec::new();
    let mut buf = String::new();
    for ch in trimmed.chars() {
        buf.push(ch);
        if matches!(ch, '\n' | '。' | '！' | '？' | '.' | '!' | '?') {
            pieces.push(std::mem::take(&mut buf));
        }
    }
    if !buf.is_empty() { pieces.push(buf); }
    let mut sub = Vec::new();
    for p in pieces {
        if p.len() <= max_bytes { sub.push(p); continue; }
        let mut cur = String::new();
        for ch in p.chars() {
            if cur.len() + ch.len_utf8() > max_bytes && !cur.is_empty() {
                let split_at = cur.rfind(|c: char| c.is_whitespace() || matches!(c, '，' | '；' | '：' | ',' | ';' | ':'))
                    .map(|idx| idx + cur[idx..].chars().next().map_or(1, char::len_utf8))
                    .filter(|&i| i > max_bytes / 3);
                if let Some(i) = split_at {
                    let tail = cur.split_off(i);
                    sub.push(cur);
                    cur = tail;
                } else {
                    sub.push(std::mem::take(&mut cur));
                }
            }
            cur.push(ch);
        }
        if !cur.is_empty() { sub.push(cur); }
    }
    let mut chunks: Vec<String> = Vec::new();
    for s in sub {
        if let Some(last) = chunks.last_mut() && last.len() + s.len() <= max_bytes {
            last.push_str(&s);
        } else {
            let t = s.trim_start();
            if !t.is_empty() { chunks.push(t.to_string()); }
        }
    }
    chunks.truncate(MYMEMORY_MAX_CHUNKS);
    chunks
}

pub(crate) fn parse_mymemory_json(raw: &str) -> Result<String, String> {
    let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| format!("JSON 解析失败: {e}"))?;
    let status = v.get("responseStatus").and_then(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok()));
    if status.is_some_and(|s| s != 200) {
        let details = v.get("responseDetails").and_then(|s| s.as_str()).unwrap_or("API error");
        return Err(format!("MyMemory {}: {details}", status.unwrap_or(0)));
    }
    if v.get("quotaFinished").and_then(|b| b.as_bool()) == Some(true) {
        return Err("MyMemory 免费额度已用尽".into());
    }
    let translated = v.pointer("/responseData/translatedText").and_then(|s| s.as_str()).ok_or("MyMemory 缺少译文")?;
    let upper = translated.to_ascii_uppercase();
    if upper.contains("MYMEMORY WARNING") || upper.contains("QUERY LENGTH LIMIT EXCEEDED") || upper.contains("INVALID LANGUAGE PAIR") {
        let details = v.get("responseDetails").and_then(|s| s.as_str()).unwrap_or(translated);
        return Err(format!("MyMemory 限制: {details}"));
    }
    Ok(translated.to_string())
}

pub(crate) fn is_echoed_translation(src: &str, dst: &str) -> bool {
    let (a, b) = (src.trim(), dst.trim());
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

pub(crate) fn run_mymemory(text: &str, src: &str, dst: &str) -> Result<EngineOk, String> {
    let deadline = Instant::now() + Duration::from_millis(MYMEMORY_BUDGET_MS);
    let mm_dst = map_mymemory_lang(dst);
    let mm_src = if src.is_empty() || src == "auto" { guess_mymemory_src(text, mm_dst) } else { map_mymemory_lang(src) };
    let chunks = split_mymemory_chunks(text, MYMEMORY_MAX_BYTES);
    let mut joined = Vec::with_capacity(chunks.len());
    let mut mm_err: Option<String> = None;

    for chunk in &chunks {
        let rem = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
        if rem < 1200 {
            mm_err = Some("MyMemory 超出内联翻译预算".into());
            break;
        }
        let url = format!(
            "https://api.mymemory.translated.net/get?q={}&langpair={}%7C{}",
            url_encode_component(chunk),
            mm_src,
            mm_dst
        );
        match http_get(&url, rem.clamp(1200, 3800) as u32, 128 * 1024) {
            Ok(resp) if resp.status_code == 200 => match parse_mymemory_json(&resp.text_lossy()) {
                Ok(t) => joined.push(t),
                Err(e) => { mm_err = Some(e); break; }
            },
            Ok(resp) => { mm_err = Some(format!("MyMemory HTTP {}", resp.status_code)); break; }
            Err(e) => { mm_err = Some(e); break; }
        }
    }

    let rem_ms = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
    let dict_res = if rem_ms >= 1400 { maybe_lookup_dict(text, rem_ms.min(1800) as u32, deadline) } else { (None, None, None) };
    let (phonetic, dict, primary_def) = dict_res;

    if mm_err.is_none() && !joined.is_empty() {
        let out = joined.join(if mm_dst == "zh-CN" { "" } else { " " });
        if is_echoed_translation(text, &out) && let Some(rescue) = primary_def {
            return Ok(EngineOk { text: rescue, detected: Some(mm_src.into()), phonetic, dict });
        }
        return Ok(EngineOk { text: out, detected: Some(mm_src.into()), phonetic, dict });
    }
    if let Some(rescue) = primary_def {
        return Ok(EngineOk { text: rescue, detected: Some(mm_src.into()), phonetic, dict });
    }
    Err(mm_err.unwrap_or_else(|| "MyMemory 无响应".into()))
}

fn maybe_lookup_dict(text: &str, timeout_ms: u32, deadline: Instant) -> (Option<String>, Option<String>, Option<String>) {
    let w = text.trim();
    let chars = w.chars().count();
    if w.is_empty() || w.contains('\n') || chars > 16 { return (None, None, None); }
    let is_en_word = w.bytes().all(|b| b.is_ascii_alphabetic() || b == b'-');
    let is_cjk_word = w.chars().all(|c| matches!(c, '\u{4E00}'..='\u{9FFF}' | '\u{3400}'..='\u{4DBF}'));
    if !is_en_word && !is_cjk_word { return (None, None, None); }
    if let Some(yd) = lookup_youdao_word(w, timeout_ms) { return yd; }
    let rem = deadline.saturating_duration_since(Instant::now()).as_millis() as u64;
    if !is_en_word || rem < 1200 { return (None, None, None); }
    lookup_dictionary_api(w, rem.min(1600) as u32)
}

fn lookup_youdao_word(word: &str, timeout_ms: u32) -> Option<(Option<String>, Option<String>, Option<String>)> {
    let q = if word.is_ascii() { word.to_ascii_lowercase() } else { word.to_string() };
    let url = format!(
        "https://dict.youdao.com/jsonapi?q={}&dicts=%7B%22count%22%3A2%2C%22dicts%22%3A%5B%5B%22ec%22%2C%22ce%22%5D%5D%7D",
        url_encode_component(&q)
    );
    let resp = http_get(&url, timeout_ms, 64 * 1024).ok()?;
    if resp.status_code != 200 { return None; }
    let v: serde_json::Value = serde_json::from_str(&resp.text_lossy()).ok()?;
    let simple = v.pointer("/simple/word/0");
    let us = simple.and_then(|w| w.get("usphone")).and_then(|s| s.as_str()).filter(|s| !s.is_empty());
    let uk = simple.and_then(|w| w.get("ukphone")).and_then(|s| s.as_str()).filter(|s| !s.is_empty());
    let phonetic = match (us, uk) {
        (Some(u), Some(k)) if u != k => Some(format!("US /{u}/ · UK /{k}/")),
        (Some(u), _) => Some(format!("/{u}/")),
        (None, Some(k)) => Some(format!("UK /{k}/")),
        _ => None,
    };
    let mut defs = Vec::new();
    if let Some(trs) = v.pointer("/ec/word/0/trs").and_then(|x| x.as_array()) {
        for item in trs.iter().take(4) {
            if let Some(line) = item.pointer("/tr/0/l/i/0").and_then(|s| s.as_str()) { defs.push(line.to_string()); }
        }
    }
    if defs.is_empty() && let Some(trs) = v.pointer("/ce/word/0/trs").and_then(|x| x.as_array()) {
        for item in trs.iter().take(4) {
            if let Some(line) = item.pointer("/tr/0/l/i/1").or_else(|| item.pointer("/tr/0/l/i/0")).and_then(|s| s.as_str()) {
                defs.push(line.to_string());
            }
        }
    }
    if phonetic.is_none() && defs.is_empty() { return None; }
    let primary = defs.first().cloned();
    Some((phonetic, (!defs.is_empty()).then(|| defs.join("\n")), primary))
}

fn lookup_dictionary_api(word: &str, timeout_ms: u32) -> (Option<String>, Option<String>, Option<String>) {
    let url = format!("https://api.dictionaryapi.dev/api/v2/entries/en/{}", word.to_ascii_lowercase());
    let Ok(resp) = http_get(&url, timeout_ms, 64 * 1024) else { return (None, None, None) };
    if resp.status_code != 200 { return (None, None, None); }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&resp.text_lossy()) else { return (None, None, None) };
    let Some(entry) = v.as_array().and_then(|a| a.first()) else { return (None, None, None) };
    let phonetic = entry.get("phonetic").and_then(|s| s.as_str()).map(String::from).or_else(|| {
        entry.get("phonetics").and_then(|p| p.as_array()).and_then(|a| a.iter().find_map(|x| x.get("text").and_then(|s| s.as_str()))).map(String::from)
    });
    let mut defs = Vec::new();
    if let Some(meanings) = entry.get("meanings").and_then(|m| m.as_array()) {
        for m in meanings.iter().take(3) {
            let pos = m.get("partOfSpeech").and_then(|s| s.as_str()).unwrap_or("");
            if let Some(def) = m.pointer("/definitions/0/definition").and_then(|s| s.as_str()) { defs.push(format!("[{pos}] {def}")); }
        }
    }
    let primary = defs.first().cloned();
    (phonetic, (!defs.is_empty()).then(|| defs.join("\n")), primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_cjk_under_utf8_byte_limit_and_rejects_quota_warnings() {
        let cjk = "这是一段用于测试长文本分块的中文句子。".repeat(12);
        let chunks = split_mymemory_chunks(&cjk, 420);
        assert!(chunks.len() >= 2 && chunks.len() <= 4);
        assert!(chunks.iter().all(|c| c.len() <= 420));

        assert!(parse_mymemory_json(r#"{"responseStatus":429,"responseDetails":"Too Many Requests","responseData":{"translatedText":"err"}}"#).is_err());
        assert!(parse_mymemory_json(r#"{"responseStatus":200,"quotaFinished":true,"responseData":{"translatedText":"x"}}"#).is_err());
        assert!(parse_mymemory_json(r#"{"responseStatus":200,"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE"}}"#).is_err());
        assert_eq!(parse_mymemory_json(r#"{"responseStatus":200,"responseData":{"translatedText":"你好"}}"#).unwrap(), "你好");
    }

    #[test]
    fn detects_cjk_ratio_and_echoed_outputs() {
        assert_eq!(guess_mymemory_src("こんにちは", "zh-CN"), "ja");
        assert_eq!(guess_mymemory_src("안녕하세요", "en"), "ko");
        assert_eq!(guess_mymemory_src("中文测试", "en"), "zh-CN");
        assert_eq!(guess_mymemory_src("hello world test中", "zh-CN"), "en");
        assert!(is_echoed_translation("Agent", "agent"));
        assert!(!is_echoed_translation("Agent", "代理"));
    }
}
