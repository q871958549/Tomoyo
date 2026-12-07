//! Zero-I/O plugin search metadata collector & multi-file batch action matcher.

use crate::discovery::resolve_plugin_icon_path;
use crate::host::HostState;
use crate::runtime::RegisteredPlugin;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use tomoyo_core::{resolve_bundled_module_icon, IndexedText, PluginQuickSearchEntry, PluginSearchEntry};
use tomoyo_protocol::{ActionKind, ActionSpec, OpenWebViewRequest};

use crate::v3_support::resolve_plugin_webview_open;

fn resolve_quick_entry_action(
    p: &RegisteredPlugin,
    qe: &tomoyo_protocol::PluginQuickEntryDecl,
) -> Option<ActionKind> {
    if qe.open_ui {
        if let Some(open_ui) = resolve_plugin_webview_open(
            p,
            &OpenWebViewRequest {
                initial_query: qe.trigger_query.clone(),
                ..Default::default()
            },
        ) {
            return Some(open_ui);
        }
        if !qe.action_id.trim().is_empty() {
            return Some(ActionKind::PluginExecute {
                plugin_id: p.manifest.id.clone(),
                action_id: qe.action_id.clone(),
                payload: if qe.payload.is_null() { json!({}) } else { qe.payload.clone() },
            });
        }
    }
    if !qe.action_id.trim().is_empty() {
        return Some(ActionKind::PluginExecute {
            plugin_id: p.manifest.id.clone(),
            action_id: qe.action_id.clone(),
            payload: if qe.payload.is_null() { json!({}) } else { qe.payload.clone() },
        });
    }
    if !qe.trigger_query.trim().is_empty() {
        return Some(ActionKind::FillQuery {
            query: qe.trigger_query.clone(),
        });
    }
    None
}

pub(crate) fn collect_plugin_search_entries(st: &HostState) -> Vec<PluginSearchEntry> {
    let mut out: Vec<PluginSearchEntry> = st
        .plugins
        .values()
        .map(|p| {
            let enabled = !st.disabled_ids.contains(&p.manifest.id.to_ascii_lowercase());
            let ui_open_action = resolve_plugin_webview_open(p, &OpenWebViewRequest::default());
            let icon_path = resolve_plugin_icon_path(&p.manifest, &p.dir).or_else(|| {
                resolve_bundled_module_icon(&p.manifest.id).map(|ip| ip.to_string_lossy().into_owned())
            });
            let runtime_badge = match &p.manifest.runtime {
                tomoyo_protocol::RuntimeConfig::StdioJsonrpc { .. } => {
                    if ui_open_action.is_some() { "Hybrid" } else { "STDIO" }
                }
                tomoyo_protocol::RuntimeConfig::Wasm { .. } => "WASM",
                tomoyo_protocol::RuntimeConfig::Webview { .. } => "WebView",
            };
            let quick_entries = if enabled {
                p.manifest
                    .quick_entries
                    .iter()
                    .filter(|qe| !qe.id.trim().is_empty() && !qe.title.trim().is_empty())
                    .filter_map(|qe| {
                        let action = resolve_quick_entry_action(p, qe)?;
                        let badge = if qe.badge.trim().is_empty() {
                            runtime_badge.to_string()
                        } else {
                            qe.badge.trim().to_string()
                        };
                        let kw_joined = qe.keywords.join(" ");
                        Some(PluginQuickSearchEntry {
                            plugin_id: p.manifest.id.clone(),
                            plugin_name: p.manifest.name.clone(),
                            entry_id: qe.id.clone(),
                            title: qe.title.clone(),
                            subtitle: qe.subtitle.clone(),
                            badge,
                            keywords: qe.keywords.clone(),
                            icon_path: icon_path.clone(),
                            action,
                            title_idx: IndexedText::new(&qe.title),
                            kw_idx: IndexedText::new(&kw_joined),
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let name_idx = IndexedText::new(&p.manifest.name);
            let desc_idx = IndexedText::new(&p.manifest.description);
            let tags_idx = IndexedText::new(&p.manifest.tags.join(" "));
            PluginSearchEntry {
                id: p.manifest.id.clone(),
                name: p.manifest.name.clone(),
                description: p.manifest.description.clone(),
                runtime_badge: runtime_badge.into(),
                keywords: p.manifest.triggers.keywords.clone(),
                tags: p.manifest.tags.clone(),
                enabled,
                icon_path,
                ui_open_action,
                quick_entries,
                name_idx,
                desc_idx,
                tags_idx,
            }
        })
        .collect();
    out.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Collects multi-file batch actions declared via `[[file_actions]]` (`multi = true` / `min_files >= 2`).
pub(crate) fn collect_multi_file_actions_for(
    plugins: &HashMap<String, RegisteredPlugin>,
    disabled_ids: &HashSet<String>,
    paths: &[String],
) -> Vec<ActionSpec> {
    if paths.len() < 2 {
        return Vec::new();
    }
    let exts: Vec<String> = paths
        .iter()
        .map(|p| {
            Path::new(p)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase()
        })
        .collect();

    let mut sorted: Vec<&RegisteredPlugin> = plugins.values().collect();
    sorted.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    let mut out = Vec::new();
    for plug in sorted {
        if disabled_ids.contains(&plug.manifest.id.to_ascii_lowercase()) {
            continue;
        }
        for decl in &plug.manifest.file_actions {
            if !decl.is_multi_file() {
                continue;
            }
            if paths.len() < decl.min_files.max(2) {
                continue;
            }
            if decl.max_files.is_some_and(|m| paths.len() > m) {
                continue;
            }
            let all_match = exts.iter().all(|ext_lower| {
                decl.extensions.iter().any(|raw| {
                    let clean = raw.trim().trim_start_matches('.').to_ascii_lowercase();
                    clean == "*" || (!ext_lower.is_empty() && clean == *ext_lower)
                })
            });
            if !all_match {
                continue;
            }
            let kind = if !decl.query_template.trim().is_empty() {
                ActionKind::FillQuery {
                    query: decl.query_template.replace("{path}", &paths.join(" ")),
                }
            } else {
                ActionKind::PluginExecute {
                    plugin_id: plug.manifest.id.clone(),
                    action_id: decl.id.clone(),
                    payload: json!({
                        "paths": paths,
                        "extensions": exts,
                    }),
                }
            };
            out.push(ActionSpec {
                id: format!("plug:{}:{}", plug.manifest.id, decl.id),
                label: decl.label.clone(),
                shortcut: decl.shortcut.clone(),
                kind,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tomoyo_protocol::PluginManifest;

    #[test]
    fn collects_multi_file_actions_and_quick_entries() {
        let m = PluginManifest::from_toml_str(
            r#"
id = "dev.tomoyo.capture"
name = "Capture"
version = "3.2.0"
tags = ["拼图", "screenshot"]
[runtime]
kind = "stdio_jsonrpc"
command = "cap"
[[file_actions]]
id = "merge_vertical"
label = "竖向合并"
extensions = ["png", "jpg"]
min_files = 2
multi = true
[[quick_entries]]
id = "merge_cmd"
title = "合并图片 (拼图)"
keywords = ["merge", "pintu"]
action_id = "merge_recent_clipboard"
"#,
        )
        .unwrap();
        let mut plugins = HashMap::new();
        plugins.insert(
            m.id.clone(),
            RegisteredPlugin { manifest: m, dir: PathBuf::from("/tmp/cap"), live: None },
        );
        let disabled = HashSet::new();
        let paths = vec!["a.png".to_string(), "b.jpg".to_string()];
        let acts = collect_multi_file_actions_for(&plugins, &disabled, &paths);
        assert_eq!(acts.len(), 1);
        assert_eq!(acts[0].id, "plug:dev.tomoyo.capture:merge_vertical");
        assert!(collect_multi_file_actions_for(&plugins, &disabled, &["a.png".into()]).is_empty());
    }
}
