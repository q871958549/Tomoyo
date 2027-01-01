//! Official Tomoyo STDIO Plugin: Local-First AI Assistant (`dev.tomoyo.ai`).
//!
//! Runs strictly on-demand via JSON-RPC (`0 MB` idle footprint), connecting to local Ollama
//! or any user-configured OpenAI-compatible endpoint via OS-encrypted `[[settings]]` secrets.

mod ai_rpc;
mod client;
mod history;
mod http_curl;
mod mcp_client;
mod mcp_semantic;
mod prompts;
mod semantic;

use ai_rpc::{
    clip_preview, clipboard_diag_item, open_workbench_response, quick_mode_items,
    workbench_entry_item,
};
use client::{invoke_llm, AiConfig};
use history::{history_path, load_history_from, push_history_to, AiHistoryEntry};
use mcp_semantic::{build_semantic_items, execute_mcp_action, parse_semantic_dirs, query_mcp};
use prompts::{clean_ocr_diagnostic_input, extract_first_code_or_line, parse_ai_input, AiMode};
use serde_json::{json, Value};
use tomoyo_sdk::{
    ActionKind, ActionSpec, ExecuteRequest, ExecuteResponse, IconSpec, PluginCallRequest,
    PluginMeta, PreviewSpec, QueryContext, ResultCategory, ResultItem, TomoyoPlugin,
};

const PID: &str = "dev.tomoyo.ai";

struct AiPlugin;

fn history_item(entry: &AiHistoryEntry, score: i64, idx: usize) -> ResultItem {
    let mode = AiMode::from_action_or_str(&entry.mode);
    let first_line = extract_first_code_or_line(&entry.reply);
    let mut actions = vec![
        ActionSpec {
            id: "copy".into(),
            label: "复制 AI 回复".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::CopyText { text: entry.reply.clone(), paste_immediately: false },
        },
        ActionSpec {
            id: "paste".into(),
            label: "直接贴回回复".into(),
            shortcut: Some("Shift+Enter".into()),
            kind: ActionKind::CopyText { text: entry.reply.clone(), paste_immediately: true },
        },
    ];
    if mode == AiMode::Regex && !first_line.is_empty() {
        actions.push(ActionSpec {
            id: "test_regex".into(),
            label: "填入 `re` 正则实验室测试".into(),
            shortcut: Some("Alt+Enter".into()),
            kind: ActionKind::FillQuery { query: format!("re {first_line}") },
        });
    } else if mode == AiMode::Filter && !first_line.is_empty() {
        actions.push(ActionSpec {
            id: "run_filter".into(),
            label: "填入 `f` 文件检索".into(),
            shortcut: Some("Alt+Enter".into()),
            kind: ActionKind::FillQuery { query: format!("f {first_line}") },
        });
    }

    ResultItem {
        id: format!("ai:hist:{idx}:{}", entry.id),
        provider_id: PID.into(),
        title: format!("[{}] {}", mode.badge(), clip_preview(&entry.query, 44)),
        subtitle: format!(
            "{} · {} (Enter 复制 · Shift+Enter 直贴)",
            entry.model,
            clip_preview(&entry.reply, 64)
        ),
        category: ResultCategory::Plugin,
        score,
        icon: IconSpec::Monogram(mode.badge().into()),
        badge: Some(entry.model.clone()),
        copy_text: Some(entry.reply.clone()),
        actions,
        preview: Some(PreviewSpec::RichCard {
            title: format!("{} · {}", mode.title_zh(), entry.model),
            subtitle: clip_preview(&entry.query, 72),
            badges: vec![mode.badge().into(), entry.model.clone()],
            rows: vec![],
            body: entry.reply.clone(),
        }),
    }
}

impl TomoyoPlugin for AiPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("本地 AI 助手 (dev.tomoyo.ai)", env!("CARGO_PKG_VERSION"))
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let trimmed = ctx.args.trim();
        let is_mcp = ctx.keyword.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("mcp"));
        if trimmed.eq_ignore_ascii_case(":ui") || trimmed.eq_ignore_ascii_case("ui") {
            return vec![workbench_entry_item(
                if is_mcp { "mcp" } else { "" },
                "打开 Tomoyo AI & MCP 交互工作台",
                "对话审校、分段复制代码、MCP 参数表单调用与本地知识库检索（Esc 关闭 0 内存残留）",
                10_700,
            )];
        }
        if is_mcp {
            let mut mcp_items = query_mcp(trimmed);
            if trimmed.is_empty() {
                mcp_items.insert(0, workbench_entry_item("mcp", "打开 MCP 工具交互表单工作台 (`mcp :ui`)", "可视化浏览 tools/list、自动生成 JSON 参数模板并执行 tools/call", 10_650));
            }
            return mcp_items;
        }
        let is_kb = ctx.keyword.as_deref().is_some_and(|k| k.eq_ignore_ascii_case("kb"));
        let semantic_dirs = parse_semantic_dirs(&ctx.plugin_settings);
        let clip_text = ctx.clipboard.as_ref().map(|c| c.text.as_str());
        let (head, tail) = trimmed.split_once(char::is_whitespace).unwrap_or((trimmed, ""));
        if is_kb || matches!(head.to_ascii_lowercase().as_str(), "find" | "mem" | "kb" | "搜笔记") {
            let q = if is_kb { trimmed } else if tail.trim().is_empty() { clip_text.unwrap_or("") } else { tail.trim() };
            let hits = build_semantic_items(q, &semantic_dirs, 10_500, 10);
            if !hits.is_empty() || !q.trim().is_empty() || is_kb {
                return if hits.is_empty() {
                    let actions = if q.trim().is_empty() { workbench_entry_item("", "", "", 0).actions } else { vec![] };
                    vec![ResultItem {
                        id: "ai:sem:none".into(), provider_id: PID.into(),
                        title: if q.trim().is_empty() { "本地个人知识统一检索 (`kb <关键词>` · Enter 打开工作台)".into() } else { format!("本地知识库暂无匹配「{q}」的记录") },
                        subtitle: "联合检索 notes/ · snippets.toml · 收藏剪贴板 · 项目 README/docs".into(),
                        category: ResultCategory::Plugin, score: 9_800,
                        icon: IconSpec::Monogram("KB".into()), badge: Some("LOCAL KB".into()),
                        copy_text: None, actions, preview: None,
                    }]
                } else { hits };
            }
        }

        let cfg = AiConfig::from_maps(&ctx.plugin_settings, &ctx.plugin_secrets);
        let backend = cfg.backend_hint();
        let parsed = parse_ai_input(&ctx.args, clip_text);
        let history = load_history_from(&history_path());
        let mut out = Vec::new();

        if !parsed.text.is_empty() {
            let src_tag = if parsed.from_clipboard { " · 来自剪贴板" } else { "" };
            let snip = clip_preview(&parsed.text, 48);
            let wb_query = format!("{}:\n{}", parsed.mode.as_str(), parsed.text);
            out.push(ResultItem {
                id: "ai:exec".into(),
                provider_id: PID.into(),
                title: format!("{}：「{snip}」", parsed.mode.title_zh()),
                subtitle: format!("使用 {backend}{src_tag} · Enter 执行并复制结果 · Ctrl+Enter 直贴结果"),
                category: ResultCategory::Plugin,
                score: 10_600,
                icon: IconSpec::Monogram(parsed.mode.badge().into()),
                badge: Some(parsed.mode.badge().into()),
                copy_text: Some(parsed.text.clone()),
                actions: vec![
                    ActionSpec {
                        id: "run_ai".into(),
                        label: "调用 AI 生成并复制结果".into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::PluginExecute {
                            plugin_id: PID.into(),
                            action_id: "run_ai".into(),
                            payload: json!({ "mode": parsed.mode.as_str(), "text": parsed.text, "paste": false }),
                        },
                    },
                    ActionSpec {
                        id: "run_ai_paste".into(),
                        label: "调用 AI 并直接贴回结果".into(),
                        shortcut: Some("Ctrl+Enter".into()),
                        kind: ActionKind::PluginExecute {
                            plugin_id: PID.into(),
                            action_id: "run_ai_paste".into(),
                            payload: json!({ "mode": parsed.mode.as_str(), "text": parsed.text, "paste": true }),
                        },
                    },
                    ActionSpec {
                        id: "open_workbench".into(),
                        label: "在 AI 工作台审校并编辑".into(),
                        shortcut: Some("Alt+Enter".into()),
                        kind: ActionKind::PluginExecute {
                            plugin_id: PID.into(),
                            action_id: "open_workbench".into(),
                            payload: json!({ "initial_query": wb_query }),
                        },
                    },
                ],
                preview: Some(PreviewSpec::Text {
                    title: format!("{} ({backend})", parsed.mode.title_zh()),
                    body: parsed.text.clone(),
                }),
            });

            let low = parsed.text.to_lowercase();
            for (i, h) in history
                .iter()
                .filter(|h| h.query.to_lowercase().contains(&low) || h.reply.to_lowercase().contains(&low))
                .take(4)
                .enumerate()
            {
                out.push(history_item(h, 9_500 - i as i64, i));
            }
            out.extend(build_semantic_items(&parsed.text, &semantic_dirs, 9_100, 3));
            return out;
        }

        if let Some(diag_item) = clipboard_diag_item(clip_text, &backend) {
            out.push(diag_item);
        }
        out.push(workbench_entry_item("", "打开 AI & MCP 交互工作台 (`ai :ui`)", "多轮审校、代码提取复制、MCP 表单执行与 BM25 知识检索", 9_420));
        out.extend(quick_mode_items(&backend));
        for (i, h) in history.iter().take(6).enumerate() {
            out.push(history_item(h, 9_200 - i as i64, i));
        }
        out
    }

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
        if req.action_id == "open_workbench" {
            let iq = req.payload.get("initial_query").and_then(Value::as_str).unwrap_or("").to_string();
            return open_workbench_response(iq);
        }
        if let Some(mcp_resp) = execute_mcp_action(req) {
            return mcp_resp;
        }
        let mode = match req.action_id.as_str() {
            "ai_summarize" => AiMode::Summarize,
            "ai_diagnose" | "diag" | "diagnose_clipboard" => AiMode::Diagnose,
            "ai_polish" => AiMode::Polish,
            _ => AiMode::from_action_or_str(req.payload.get("mode").and_then(Value::as_str).unwrap_or("ask")),
        };
        let raw_text = req.payload.get("text").and_then(Value::as_str).unwrap_or("");
        let cleaned = if mode == AiMode::Diagnose {
            clean_ocr_diagnostic_input(raw_text)
        } else {
            raw_text.to_string()
        };
        if cleaned.trim().is_empty() {
            return ExecuteResponse {
                hide_window: false,
                refresh_query: false,
                toast: Some("待处理内容为空，请先复制报错或输入内容".into()),
                ..Default::default()
            };
        }
        let from_super_panel = req.payload.get("source").and_then(Value::as_str).is_some_and(|s| s == "super_panel");
        let cfg = AiConfig::from_maps(&req.plugin_settings, &req.plugin_secrets);

        match invoke_llm(&cfg, mode, &cleaned) {
            Ok(reply) => {
                push_history_to(&history_path(), mode.as_str(), &cleaned, &reply.text, &reply.model);
                let toast_snip = clip_preview(&reply.text, 56);
                let toast = Some(format!("[{} · {}ms] {toast_snip} (已复制)", reply.model, reply.elapsed_ms));
                ExecuteResponse {
                    hide_window: from_super_panel || req.action_id == "run_ai_paste",
                    refresh_query: !(from_super_panel || req.action_id == "run_ai_paste"),
                    toast,
                    copy_text: Some(reply.text),
                    ..Default::default()
                }
            }
            Err(err) => ExecuteResponse {
                hide_window: false,
                refresh_query: false,
                toast: Some(format!("AI 调用失败：{err}")),
                ..Default::default()
            },
        }
    }

    fn call(&self, req: &PluginCallRequest) -> Result<Value, String> {
        ai_rpc::handle_rpc(req)
    }
}

fn main() {
    if std::env::args().any(|a| a == "--mock-mcp-server") {
        mcp_client::run_mock_mcp_server();
        return;
    }
    if std::env::args().any(|a| a == "--self-test") {
        let hits = AiPlugin.query(&QueryContext::new("ai sum hello world", 1, 10).with_keyword("ai", "sum hello world"));
        assert!(hits.iter().any(|r| r.id == "ai:exec"));
        let diag_hits = AiPlugin.query(&QueryContext::new("ai diag error[E0308]: bad type", 2, 10).with_keyword("ai", "diag error[E0308]: bad type"));
        assert!(diag_hits.iter().any(|r| r.id == "ai:exec" && r.badge.as_deref() == Some("FIX")));
        let ui_hits = AiPlugin.query(&QueryContext::new("ai :ui", 3, 10).with_keyword("ai", ":ui"));
        assert!(ui_hits.iter().any(|r| r.id.starts_with("ai:ui:")));
        let empty = AiPlugin.query(&QueryContext::new("ai", 4, 10).with_keyword("ai", ""));
        assert!(empty.len() >= 10 && empty.iter().any(|r| r.id == "ai:m:diag"));
        let init = AiPlugin.call(&PluginCallRequest {
            method: "get_init".into(), params: json!({}),
            plugin_settings: Default::default(), plugin_secrets: Default::default(),
        }).unwrap();
        assert!(init["backend"].is_string() && init["servers"].is_array());
        let kb_hits = AiPlugin.query(&QueryContext::new("kb ", 5, 10).with_keyword("kb", ""));
        assert!(!kb_hits.is_empty());
        assert!(!semantic::tokenize("Wayland 窗口").is_empty());
        let exe = std::env::current_exe().unwrap();
        let srv = mcp_client::McpServerConfig {
            name: "self".into(), command: exe.to_string_lossy().into_owned(),
            args: vec!["--mock-mcp-server".into()], env: std::collections::BTreeMap::new(), enabled: true,
        };
        assert_eq!(mcp_client::call_server_tool(&srv, "echo_upper", json!({ "text": "ok" })).unwrap(), "OK");
        println!("[OK] tomoyo-plugin-ai v{} self-test passed (LLM + Diag + Hybrid RPC/UI + BM25/CJK Semantic + STDIO MCP)", env!("CARGO_PKG_VERSION"));
        return;
    }
    tomoyo_sdk::run(AiPlugin);
}
