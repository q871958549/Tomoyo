//! Built-in on-demand STDIO MCP Tool Bridge provider (`mcp` prefix only, `0 ms` global overhead).

use std::sync::{Arc, RwLock};
use tomoyo_core::{
    load_cached_mcp_tools, load_enabled_mcp_servers_at, mcp_config_path, score_match, IndexedText,
    Lang, Provider, TomoyoConfig,
};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, QueryContext,
    ResultCategory, ResultItem,
};

pub struct McpProvider {
    config: Arc<RwLock<TomoyoConfig>>,
}

impl McpProvider {
    pub fn new(config: Arc<RwLock<TomoyoConfig>>) -> Self {
        Self { config }
    }

    fn lang(&self) -> Lang {
        self.config.read().map(|c| c.lang()).unwrap_or(Lang::Zh)
    }
}

fn split_tool_and_arg(args: &str) -> (&str, &str) {
    let t = args.trim();
    if let Some(idx) = t.find(char::is_whitespace) {
        (&t[..idx], t[idx..].trim())
    } else {
        (t, "")
    }
}

fn settings_item(provider_id: &str, lang: Lang, subtitle: String) -> ResultItem {
    ResultItem {
        id: "mcp:open_settings".into(),
        provider_id: provider_id.into(),
        title: lang.pick("打开 MCP 工具服务配置", "Open MCP Server Settings").into(),
        subtitle,
        category: ResultCategory::Plugin,
        score: 7_500,
        icon: IconSpec::Monogram("MCP".into()),
        badge: Some("SETUP".into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "open_mcp_cfg".into(),
            label: lang.pick("前往设置管理 mcp.toml", "Manage mcp.toml in Settings").into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::InternalCommand {
                command: InternalCommandKind::OpenSettingsRoute {
                    route: "flows:mcp".into(),
                },
            },
        }],
        preview: Some(PreviewSpec::Text {
            title: "MCP (Model Context Protocol)".into(),
            body: lang
                .pick(
                    "按需拉起 STDIO MCP 工具并自动回收进程，闲置占用 0 MB。\n在「设置 → 工作流 → MCP」增删服务。",
                    "Spawns STDIO MCP tools on demand and reaps immediately (0 MB idle).\nManage servers under Settings → Flows → MCP.",
                )
                .into(),
        }),
    }
}

impl Provider for McpProvider {
    fn id(&self) -> &'static str {
        "builtin.mcp"
    }

    fn name(&self) -> &'static str {
        "On-Demand MCP Tool Bridge"
    }

    fn prefixes(&self) -> &'static [&'static str] {
        &["mcp"]
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        // Strictly dedicated: never touch mcp.toml or spawn anything on normal global searches.
        if ctx.keyword.is_none() {
            return Vec::new();
        }
        let lang = self.lang();
        let servers = load_enabled_mcp_servers_at(&mcp_config_path());
        if servers.is_empty() {
            return vec![settings_item(
                self.id(),
                lang,
                lang.pick("尚未配置已启用的 MCP 服务（回车前往配置）", "No enabled MCP servers (Enter to configure)").into(),
            )];
        }
        let tools = load_cached_mcp_tools(true);
        if tools.is_empty() {
            return vec![settings_item(
                self.id(),
                lang,
                format!("{} {} {}", lang.pick("已配置", "Configured"), servers.len(), lang.pick("个服务（暂未发现可用工具）", "server(s) (no tools discovered yet)")),
            )];
        }

        let (head, arg_tail) = split_tool_and_arg(&ctx.args);
        let head_low = head.to_ascii_lowercase();
        let mut out = Vec::new();
        for t in tools {
            let full = format!("{}/{}", t.server, t.name);
            let full_low = full.to_ascii_lowercase();
            let score = if head.is_empty() {
                8_200
            } else if full_low == head_low || t.name.eq_ignore_ascii_case(head) {
                9_800
            } else if full_low.contains(&head_low) {
                8_900
            } else {
                let idx = IndexedText::new(&format!("{full} {}", t.description));
                let Some(s) = score_match(head, &idx) else { continue; };
                s + 1_200
            };

            let (run_spec, run_input) = if !arg_tail.is_empty() && arg_tail.trim_start().starts_with('{') {
                (format!("{full} {arg_tail}"), String::new())
            } else {
                (full.clone(), arg_tail.to_string())
            };
            let sub = if !arg_tail.is_empty() {
                format!("⚡ 参数「{}」· {}", arg_tail.chars().take(28).collect::<String>(), t.description)
            } else if t.description.is_empty() {
                format!("MCP · {}", t.server)
            } else {
                t.description.clone()
            };
            out.push(ResultItem {
                id: format!("mcp:{full}"),
                provider_id: self.id().into(),
                title: full.clone(),
                subtitle: sub,
                category: ResultCategory::Plugin,
                score,
                icon: IconSpec::Monogram("MCP".into()),
                badge: Some("MCP".into()),
                copy_text: Some(full.clone()),
                actions: vec![
                    ActionSpec {
                        id: "call_mcp".into(),
                        label: lang.pick("按需调用并复制结果", "Call Tool & Copy Result").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::InternalCommand {
                            command: InternalCommandKind::RunFlow {
                                flow_id: format!("__mcp__:{run_spec}"),
                                input: run_input,
                            },
                        },
                    },
                    ActionSpec {
                        id: "fill_mcp".into(),
                        label: lang.pick("继续输入参数", "Enter Tool Arguments").into(),
                        shortcut: Some("Ctrl+Enter".into()),
                        kind: ActionKind::FillQuery {
                            query: format!("mcp {full} "),
                        },
                    },
                    ActionSpec {
                        id: "open_mcp_cfg".into(),
                        label: lang.pick("管理 MCP 服务", "Manage MCP Servers").into(),
                        shortcut: None,
                        kind: ActionKind::InternalCommand {
                            command: InternalCommandKind::OpenSettingsRoute {
                                route: "flows:mcp".into(),
                            },
                        },
                    },
                ],
                preview: Some(PreviewSpec::Text {
                    title: format!("MCP · {full}"),
                    body: format!(
                        "{}\n\n{}: mcp {full} {{\"query\": \"...\"}}\n{}: {}",
                        t.description,
                        lang.pick("调用示例", "Usage"),
                        lang.pick("服务", "Server"),
                        t.server
                    ),
                }),
            });
        }
        out.sort_by_key(|a| std::cmp::Reverse(a.score));
        out.truncate(ctx.limit.min(20));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(keyword: Option<&str>, args: &str) -> QueryContext {
        QueryContext {
            raw: if let Some(k) = keyword { format!("{k} {args}") } else { args.into() },
            trimmed: args.trim().into(),
            keyword: keyword.map(String::from),
            args: args.into(),
            limit: 16,
            clipboard: None,
            generation: 0,
            attached: None,
            filter: Default::default(),
            plugin_settings: Default::default(),
            plugin_secrets: Default::default(),
        }
    }

    #[test]
    fn mcp_provider_stays_silent_globally_and_splits_args() {
        let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
        let prov = McpProvider::new(cfg);
        assert!(prov.query(&ctx(None, "kb_search")).is_empty());
        assert_eq!(split_tool_and_arg("fs/read {\"path\":\"a\"}"), ("fs/read", "{\"path\":\"a\"}"));
        assert_eq!(split_tool_and_arg("kb_search wayland"), ("kb_search", "wayland"));
        assert_eq!(split_tool_and_arg("list"), ("list", ""));
    }
}
