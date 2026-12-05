//! Cross-platform one-shot inline translation runner and response parser shared by Windows and Linux Super Panels.

use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tomoyo_core::Lang;
use tomoyo_plugin_host::StdioOneShotSpec;

const QUICK_TRANSLATE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
pub enum InlineTransState {
    #[cfg_attr(not(windows), allow(dead_code))]
    Hidden,
    #[cfg_attr(not(windows), allow(dead_code))]
    Loading,
    Ready {
        translated: String,
        engine_name: String,
        phonetic: Option<String>,
        dict: Option<String>,
    },
    Error {
        message: String,
    },
}

/// Returns true when selected text is suitable for automatic inline translation in the Super Panel.
pub fn should_auto_inline_translate(text: &str, kind_str: &str, auto_translate: bool) -> bool {
    if !auto_translate || matches!(kind_str, "url" | "path" | "color") {
        return false;
    }
    let n = text.trim().chars().count();
    n > 0 && n <= 400
}

pub fn run_plugin_quick_translate(
    spec: &StdioOneShotSpec,
    text: &str,
    lang: Lang,
) -> InlineTransState {
    let mut cmd = Command::new(&spec.program);
    cmd.args(&spec.args)
        .arg("--quick-translate")
        .current_dir(&spec.workdir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in &spec.env {
        cmd.env(k, v);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(program = %spec.program, "Super Panel inline translate spawn failed: {e}");
            return InlineTransState::Error {
                message: lang
                    .pick("翻译插件启动失败", "Failed to start translate plugin")
                    .into(),
            };
        }
    };

    let payload = json!({
        "text": text,
        "source_lang": "auto",
        "target_lang": "",
        "plugin_settings": spec.plugin_settings,
        "plugin_secrets": spec.plugin_secrets,
    });
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(payload.to_string().as_bytes());
    }

    let deadline = Instant::now() + QUICK_TRANSLATE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                tracing::warn!("Super Panel inline translate timed out after 10s");
                return InlineTransState::Error {
                    message: lang
                        .pick("翻译请求超时，请点击「对照」重试", "Translation timed out")
                        .into(),
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(_) => break,
        }
    }

    let Ok(output) = child.wait_with_output() else {
        return InlineTransState::Error {
            message: lang
                .pick("读取翻译结果失败", "Failed to read translation output")
                .into(),
        };
    };
    let raw = String::from_utf8_lossy(&output.stdout);
    let Ok(val) = serde_json::from_str::<Value>(raw.trim()) else {
        return InlineTransState::Error {
            message: lang
                .pick("翻译插件返回格式异常", "Invalid response from translate plugin")
                .into(),
        };
    };
    parse_translate_json(&val, lang)
}

fn first_trimmed_field<'a>(arr: &'a [Value], key: &str, primary_idx: usize) -> Option<&'a str> {
    let pick = |v: &'a Value| {
        v.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    arr.get(primary_idx)
        .and_then(pick)
        .or_else(|| arr.iter().find_map(pick))
}

fn format_concise_dict(raw: &str) -> Option<String> {
    let lines: Vec<String> = raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(2)
        .map(|line| {
            let count = line.chars().count();
            if count > 72 {
                let head: String = line.chars().take(71).collect();
                format!("{head}…")
            } else {
                line.to_string()
            }
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

pub fn parse_translate_json(val: &Value, lang: Lang) -> InlineTransState {
    let results = val.get("results").and_then(Value::as_array);
    if let Some(arr) = results {
        for (idx, r) in arr.iter().enumerate() {
            let ok = r.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let translated = r.get("translated").and_then(Value::as_str).unwrap_or("").trim();
            if ok && !translated.is_empty() {
                let engine_name = r
                    .get("engine_name")
                    .and_then(Value::as_str)
                    .unwrap_or("Translate")
                    .to_string();
                let phonetic = first_trimmed_field(arr, "phonetic", idx).map(ToString::to_string);
                let dict = first_trimmed_field(arr, "extra_dict", idx).and_then(format_concise_dict);
                return InlineTransState::Ready {
                    translated: translated.to_string(),
                    engine_name,
                    phonetic,
                    dict,
                };
            }
        }
        for r in arr {
            if let Some(err) = r.get("error").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                return InlineTransState::Error { message: err.to_string() };
            }
        }
    }
    InlineTransState::Error {
        message: lang
            .pick("所有翻译引擎暂未返回结果", "No translation engine returned a result")
            .into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_first_successful_engine_translation_with_phonetic() {
        let val = json!({
            "trace_id": "TRN-1",
            "source_text": "hello",
            "target_lang": "zh-Hans",
            "results": [
                { "engine_id": "deepl", "engine_name": "DeepL", "ok": false, "translated": "", "error": "missing key" },
                { "engine_id": "google", "engine_name": "Google", "ok": true, "translated": "你好，世界", "phonetic": "həˈloʊ" }
            ]
        });
        match parse_translate_json(&val, Lang::Zh) {
            InlineTransState::Ready { translated, engine_name, phonetic, dict } => {
                assert_eq!(translated, "你好，世界");
                assert_eq!(engine_name, "Google");
                assert_eq!(phonetic.as_deref(), Some("həˈloʊ"));
                assert_eq!(dict, None);
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn merges_cross_engine_phonetic_and_truncates_dict_to_two_concise_lines() {
        let long_line = format!("adj. {}", "a".repeat(80));
        let val = json!({
            "results": [
                { "engine_id": "google", "engine_name": "Google 翻译", "ok": true, "translated": "正确的", "phonetic": null, "extra_dict": null },
                { "engine_id": "mymemory", "engine_name": "MyMemory / 有道词典", "ok": true, "translated": "对了", "phonetic": "/kəˈrekt/", "extra_dict": format!("{long_line}\nv. 改正，纠正\nn. 第三行应截断") }
            ]
        });
        match parse_translate_json(&val, Lang::Zh) {
            InlineTransState::Ready { translated, engine_name, phonetic, dict } => {
                assert_eq!(translated, "正确的");
                assert_eq!(engine_name, "Google 翻译");
                assert_eq!(phonetic.as_deref(), Some("/kəˈrekt/"));
                let d = dict.expect("merged dict");
                let lines: Vec<&str> = d.lines().collect();
                assert_eq!(lines.len(), 2);
                assert!(lines[0].ends_with('…'));
                assert_eq!(lines[0].chars().count(), 72);
                assert_eq!(lines[1], "v. 改正，纠正");
            }
            other => panic!("expected Ready, got {other:?}"),
        }
    }

    #[test]
    fn filters_urls_paths_colors_and_long_selections() {
        assert!(should_auto_inline_translate("hello world", "plain", true));
        assert!(!should_auto_inline_translate("hello world", "plain", false));
        assert!(!should_auto_inline_translate("https://example.com", "url", true));
        assert!(!should_auto_inline_translate("/tmp/foo.txt", "path", true));
        assert!(!should_auto_inline_translate("#3B82F6", "color", true));
        assert!(!should_auto_inline_translate(&"a".repeat(401), "plain", true));
    }
}
