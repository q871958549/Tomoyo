//! Protocol v3 `tomoyo/call` RPC backend & quick-preset builders for `dev.tomoyo.ai`.

use crate::client::{invoke_llm, AiConfig};
use crate::history::{history_path, load_history_from, push_history_to};
use crate::mcp_client::{
    call_server_tool, load_mcp_servers, load_or_refresh_cached_tools, mcp_toml_path, sync_root_dir,
};
use crate::mcp_semantic::parse_semantic_dirs;
use crate::prompts::{clean_ocr_diagnostic_input, looks_like_error_trace, AiMode};
use crate::semantic::search_local_knowledge;
use serde_json::{json, Value};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tomoyo_sdk::{
    ActionKind, ActionSpec, ExecuteResponse, IconSpec, OpenWebViewRequest, PluginCallRequest,
    PreviewSpec, ResultCategory, ResultItem,
};

const PID: &str = "dev.tomoyo.ai";

pub fn clip_preview(s: &str, max_chars: usize) -> String {
    let clean = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out: String = clean.chars().take(max_chars).collect();
    if clean.chars().count() > max_chars {
        out.push('…');
    }
    out
}

pub fn open_workbench_response(initial_query: String) -> ExecuteResponse {
    ExecuteResponse {
        hide_window: true,
        open_webview: Some(OpenWebViewRequest {
            entry: None,
            title: Some("Tomoyo AI & MCP 工作台".into()),
            initial_query,
            width: Some(900),
            height: Some(640),
        }),
        ..Default::default()
    }
}

pub fn workbench_entry_item(initial_query: &str, title: &str, subtitle: &str, score: i64) -> ResultItem {
    ResultItem {
        id: format!("ai:ui:{initial_query}"),
        provider_id: PID.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        category: ResultCategory::Plugin,
        score,
        icon: IconSpec::Monogram("UI".into()),
        badge: Some("WORKBENCH".into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "open_workbench".into(),
            label: "打开 AI & MCP 工作台".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::PluginExecute {
                plugin_id: PID.into(),
                action_id: "open_workbench".into(),
                payload: json!({ "initial_query": initial_query }),
            },
        }],
        preview: None,
    }
}

pub fn clipboard_diag_item(clip: Option<&str>, backend: &str) -> Option<ResultItem> {
    let raw = clip.map(str::trim).filter(|s| !s.is_empty())?;
    if !looks_like_error_trace(raw) {
        return None;
    }
    let cleaned = clean_ocr_diagnostic_input(raw);
    let snip = clip_preview(&cleaned, 44);
    Some(ResultItem {
        id: "ai:clip:diag".into(),
        provider_id: PID.into(),
        title: format!("一键诊断剪贴板/OCR 报错：「{snip}」"),
        subtitle: format!("检测到报错堆栈 · {backend} · Enter 诊断并复制 · Alt+Enter 工作台审校"),
        category: ResultCategory::Plugin,
        score: 9_650,
        icon: IconSpec::Monogram("DIAG".into()),
        badge: Some("DIAG".into()),
        copy_text: Some(cleaned.clone()),
        actions: vec![
            ActionSpec {
                id: "diagnose_clipboard".into(),
                label: "诊断报错并复制修复步骤".into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: PID.into(),
                    action_id: "diagnose_clipboard".into(),
                    payload: json!({ "mode": "fix", "text": cleaned, "paste": false }),
                },
            },
            ActionSpec {
                id: "open_workbench".into(),
                label: "在 AI 工作台审校诊断".into(),
                shortcut: Some("Alt+Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: PID.into(),
                    action_id: "open_workbench".into(),
                    payload: json!({ "initial_query": format!("fix:\n{cleaned}") }),
                },
            },
        ],
        preview: Some(PreviewSpec::Text {
            title: format!("剪贴板报错诊断 ({backend})"),
            body: cleaned,
        }),
    })
}

pub fn quick_mode_items(backend: &str) -> Vec<ResultItem> {
    let presets = [
        ("ai:m:diag", "DIAG", "ai diag ", "AI 报错与截图堆栈诊断 (`ai diag <报错>` 或省略直接诊断剪贴板)", 9_405),
        ("ai:m:sum", "SUM", "ai sum ", "AI 提炼要点 (`ai sum <文本>` 或省略直接读剪贴板)", 9_400),
        ("ai:m:fix", "FIX", "ai fix ", "AI 代码排错 (`ai fix <堆栈>` 或省略直接诊断剪贴板)", 9_390),
        ("ai:m:polish", "EDIT", "ai polish ", "AI 润色改写 (`ai polish <文本>`)", 9_380),
        ("ai:m:regex", "REGEX", "ai regex ", "自然语言生成正则 (`ai regex 匹配邮箱` → 可联动 `re`)", 9_370),
        ("ai:m:cmd", "CMD", "ai cmd ", "自然语言生成终端命令 (`ai cmd 查找并清理 7 天前日志`)", 9_360),
        ("ai:m:filter", "FILTER", "ai filter ", "自然语言生成文件筛选 (`ai filter 本周超过 10MB 的 PDF`)", 9_350),
        ("ai:m:find", "KB", "kb ", "本地统一知识检索 (`kb <关键词>` / `ai find <问题>`，联合备忘录/短语/剪贴板/项目)", 9_340),
        ("ai:m:mcp", "MCP", "mcp ", "按需调用外部 STDIO MCP Server 工具 (`mcp :config` / `mcp :refresh`)", 9_330),
    ];
    presets
        .into_iter()
        .map(|(id, badge, fill, title, score)| ResultItem {
            id: id.into(),
            provider_id: PID.into(),
            title: title.into(),
            subtitle: format!("当前后端：{backend} · Enter 填入前缀后输入需求"),
            category: ResultCategory::Plugin,
            score,
            icon: IconSpec::Monogram(badge.into()),
            badge: Some(badge.into()),
            copy_text: None,
            actions: vec![ActionSpec {
                id: "fill".into(),
                label: "填入指令前缀".into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::FillQuery { query: fill.into() },
            }],
            preview: None,
        })
        .collect()
}

fn json_err(msg: impl Into<String>) -> String {
    msg.into()
}

pub fn handle_rpc(req: &PluginCallRequest) -> Result<Value, String> {
    let cfg = AiConfig::from_maps(&req.plugin_settings, &req.plugin_secrets);
    let sem_dirs = parse_semantic_dirs(&req.plugin_settings);

    match req.method.as_str() {
        "get_init" => {
            let history = load_history_from(&history_path());
            let servers = load_mcp_servers();
            Ok(json!({
                "backend": cfg.backend_hint(),
                "history": history,
                "servers": servers,
                "semantic_dirs": sem_dirs,
                "mcp_path": mcp_toml_path().to_string_lossy(),
            }))
        }
        "ask" | "diag" | "diagnose" => {
            let raw_text = req
                .params
                .get("text")
                .or_else(|| req.params.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            if raw_text.is_empty() {
                return Err(json_err("请输入提问或待诊断的报错堆栈内容"));
            }
            let mode = if matches!(req.method.as_str(), "diag" | "diagnose") {
                AiMode::Diagnose
            } else {
                AiMode::from_action_or_str(req.params.get("mode").and_then(Value::as_str).unwrap_or("ask"))
            };
            let cleaned = if mode == AiMode::Diagnose {
                clean_ocr_diagnostic_input(raw_text)
            } else {
                raw_text.to_string()
            };
            let reply = invoke_llm(&cfg, mode, &cleaned)?;
            let hp = history_path();
            push_history_to(&hp, mode.as_str(), &cleaned, &reply.text, &reply.model);
            let history = load_history_from(&hp);
            Ok(json!({
                "text": reply.text,
                "mode": mode.as_str(),
                "model": reply.model,
                "elapsed_ms": reply.elapsed_ms,
                "history": history,
            }))
        }
        "semantic_search" => {
            let query = req.params.get("query").and_then(Value::as_str).unwrap_or("").trim();
            let limit = req.params.get("limit").and_then(Value::as_u64).unwrap_or(10).clamp(1, 24) as usize;
            let hits: Vec<Value> = if query.is_empty() {
                Vec::new()
            } else {
                search_local_knowledge(query, &sem_dirs, limit)
                    .into_iter()
                    .map(|h| json!({ "path": h.path, "title": h.title, "preview": h.preview, "score": h.score }))
                    .collect()
            };
            Ok(json!({ "hits": hits }))
        }
        "mcp_list" => {
            let force_refresh = req.params.get("force_refresh").and_then(Value::as_bool).unwrap_or(false);
            let servers = load_mcp_servers();
            let (tools, errors) = load_or_refresh_cached_tools(&servers, force_refresh);
            Ok(json!({ "servers": servers, "tools": tools, "errors": errors }))
        }
        "mcp_call" => {
            let server_name = req.params.get("server").and_then(Value::as_str).unwrap_or("").trim();
            let tool_name = req.params.get("tool").and_then(Value::as_str).unwrap_or("").trim();
            if server_name.is_empty() || tool_name.is_empty() {
                return Err(json_err("请先指定 MCP 服务与工具名"));
            }
            let servers = load_mcp_servers();
            let srv = servers
                .iter()
                .find(|s| s.enabled && s.name.eq_ignore_ascii_case(server_name))
                .ok_or_else(|| json_err(format!("未找到已启用的 MCP 服务 `{server_name}`")))?;
            let args = req.params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let started = Instant::now();
            let output = call_server_tool(srv, tool_name, args)?;
            Ok(json!({ "output": output, "elapsed_ms": started.elapsed().as_millis() as u64 }))
        }
        "save_note" => {
            let body = req.params.get("body").and_then(Value::as_str).unwrap_or("").trim();
            if body.is_empty() {
                return Err(json_err("空内容无法保存为备忘"));
            }
            let raw_title = req.params.get("title").and_then(Value::as_str).unwrap_or("").trim();
            let title = if raw_title.is_empty() {
                body.lines().find(|l| !l.trim().is_empty()).unwrap_or("AI 工作台摘录").trim().chars().take(40).collect()
            } else {
                raw_title.chars().take(64).collect::<String>()
            };
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let file_name = format!("ai_{secs}.md");
            let notes_dir = sync_root_dir().join("notes");
            std::fs::create_dir_all(&notes_dir).map_err(|e| json_err(format!("创建 notes 目录失败: {e}")))?;
            let path = notes_dir.join(&file_name);
            let esc = title.replace('"', "\\\"");
            let md = format!("---\ntitle: \"{esc}\"\ntags:\n  - \"#ai\"\nsource: \"ai_workbench\"\n---\n\n{body}\n");
            std::fs::write(&path, md).map_err(|e| json_err(format!("写入备忘失败: {e}")))?;
            Ok(json!({ "file_name": file_name, "path": path.to_string_lossy() }))
        }
        other => Err(json_err(format!("未知 AI 工作台方法：{other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn rpc_get_init_diag_validation_and_clipboard_diag_item_work() {
        let req = PluginCallRequest {
            method: "get_init".into(),
            params: json!({}),
            plugin_settings: BTreeMap::new(),
            plugin_secrets: BTreeMap::new(),
        };
        let init = handle_rpc(&req).unwrap();
        assert!(init["backend"].is_string() && init["servers"].is_array() && init["history"].is_array());

        let empty_diag = PluginCallRequest {
            method: "diag".into(),
            params: json!({ "text": "   " }),
            plugin_settings: BTreeMap::new(),
            plugin_secrets: BTreeMap::new(),
        };
        assert!(handle_rpc(&empty_diag).is_err());

        assert!(quick_mode_items("Ollama").iter().any(|r| r.id == "ai:m:diag"));
        let diag_item = clipboard_diag_item(Some("error[E0308]: mismatched types"), "Ollama");
        assert!(diag_item.is_some());
        assert_eq!(diag_item.unwrap().id, "ai:clip:diag");
        assert!(clipboard_diag_item(Some("普通剪贴板句子"), "Ollama").is_none());
    }

    #[test]
    fn rpc_rejects_unknown_method() {
        let req = PluginCallRequest {
            method: "nope".into(),
            params: json!({}),
            plugin_settings: BTreeMap::new(),
            plugin_secrets: BTreeMap::new(),
        };
        assert!(handle_rpc(&req).is_err());
    }
}
