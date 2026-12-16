//! Protocol v3 declarative action & secret helpers: system-tray entries, file-extension
//! actions, declared secret filtering, and WebView launch resolution.

use crate::discovery::resolve_plugin_icon_path;
use crate::runtime::RegisteredPlugin;
use std::collections::{BTreeMap, HashMap, HashSet};
use tomoyo_core::load_plugin_secrets;
use tomoyo_protocol::{
    ActionKind, ActionSpec, OpenWebViewRequest, PluginManifest, RuntimeConfig, SettingFieldKind,
};

/// Active system-tray entry contributed by an enabled Protocol v3 plugin.
#[derive(Debug, Clone)]
pub struct ActivePluginTrayAction {
    pub plugin_id: String,
    pub plugin_name: String,
    pub id: String,
    pub label: String,
    pub trigger_query: String,
    pub action_id: String,
    pub open_ui: bool,
    pub ui_action: Option<ActionKind>,
}

/// Loads decrypted secrets ONLY for `type = "secret"` fields declared in `manifest.settings`.
pub(crate) fn load_declared_plugin_secrets(manifest: &PluginManifest) -> BTreeMap<String, String> {
    let keys: Vec<String> = manifest
        .settings
        .iter()
        .filter(|f| matches!(f.kind, SettingFieldKind::Secret { .. }))
        .map(|f| f.key.clone())
        .collect();
    if keys.is_empty() {
        return BTreeMap::new();
    }
    load_plugin_secrets(&manifest.id, &keys)
}

/// Resolves an `OpenWebViewRequest` (or plugin's `[ui]` / `RuntimeConfig::Webview`) into an `ActionKind::OpenWebView`.
pub(crate) fn resolve_plugin_webview_open(
    plug: &RegisteredPlugin,
    req: &OpenWebViewRequest,
) -> Option<ActionKind> {
    let (def_entry, def_utools, def_w, def_h) = if let Some(ui) = &plug.manifest.ui {
        (ui.entry.as_str(), ui.utools_compat, ui.width, ui.height)
    } else if let RuntimeConfig::Webview {
        entry,
        utools_compat,
        width,
        height,
    } = &plug.manifest.runtime
    {
        (entry.as_str(), *utools_compat, *width, *height)
    } else {
        ("", false, 820, 600)
    };

    let raw_entry = req
        .entry
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(def_entry)
        .trim();
    if raw_entry.is_empty() || raw_entry.contains("..") {
        return None;
    }
    let entry_path = if raw_entry.starts_with("http://") || raw_entry.starts_with("https://") {
        raw_entry.to_string()
    } else {
        plug.dir.join(raw_entry).to_string_lossy().into_owned()
    };
    let icon_path = resolve_plugin_icon_path(&plug.manifest, &plug.dir);
    let mode = plug.manifest.display_mode.as_str();
    Some(ActionKind::OpenWebView {
        plugin_id: plug.manifest.id.clone(),
        title: req
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&plug.manifest.name)
            .to_string(),
        entry_path,
        utools_compat: def_utools,
        initial_query: req.initial_query.clone(),
        width: req.width.unwrap_or(def_w).clamp(320, 1920),
        height: req.height.unwrap_or(def_h).clamp(240, 1440),
        max_memory_mb: plug.manifest.resources.max_memory_mb.max(256),
        icon_path,
        display_mode: (mode != "auto").then(|| mode.to_string()),
    })
}

/// Collects up to 16 active system-tray actions declared by enabled Protocol v3 plugins.
pub(crate) fn collect_active_tray_actions(
    plugins: &HashMap<String, RegisteredPlugin>,
    disabled_ids: &HashSet<String>,
) -> Vec<ActivePluginTrayAction> {
    let mut sorted: Vec<&RegisteredPlugin> = plugins.values().collect();
    sorted.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    let mut out = Vec::new();
    for plug in sorted {
        if disabled_ids.contains(&plug.manifest.id.to_ascii_lowercase()) {
            continue;
        }
        for decl in &plug.manifest.tray_actions {
            if decl.id.trim().is_empty() || decl.label.trim().is_empty() {
                continue;
            }
            let ui_action = decl
                .open_ui
                .then(|| resolve_plugin_webview_open(plug, &OpenWebViewRequest::default()))
                .flatten();
            out.push(ActivePluginTrayAction {
                plugin_id: plug.manifest.id.clone(),
                plugin_name: plug.manifest.name.clone(),
                id: decl.id.clone(),
                label: decl.label.clone(),
                trigger_query: decl.trigger_query.clone(),
                action_id: if decl.action_id.trim().is_empty() {
                    decl.id.clone()
                } else {
                    decl.action_id.clone()
                },
                open_ui: decl.open_ui,
                ui_action,
            });
            if out.len() >= 16 {
                return out;
            }
        }
    }
    out
}

/// Collects zero-I/O extension-aware file actions declared via `[[file_actions]]` by enabled plugins.
pub(crate) fn collect_file_actions_for(
    plugins: &HashMap<String, RegisteredPlugin>,
    disabled_ids: &HashSet<String>,
    full_path: &str,
    ext_lower: &str,
) -> Vec<ActionSpec> {
    let mut sorted: Vec<&RegisteredPlugin> = plugins.values().collect();
    sorted.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    let mut out = Vec::new();
    for plug in sorted {
        if disabled_ids.contains(&plug.manifest.id.to_ascii_lowercase()) {
            continue;
        }
        for decl in &plug.manifest.file_actions {
            if decl.is_multi_file() {
                continue;
            }
            let matched = decl.extensions.iter().any(|raw| {
                let clean = raw.trim().trim_start_matches('.').to_ascii_lowercase();
                clean == "*" || clean == ext_lower
            });
            if !matched {
                continue;
            }
            let kind = if !decl.query_template.trim().is_empty() {
                ActionKind::FillQuery {
                    query: decl.query_template.replace("{path}", full_path),
                }
            } else {
                ActionKind::PluginExecute {
                    plugin_id: plug.manifest.id.clone(),
                    action_id: decl.id.clone(),
                    payload: serde_json::json!({
                        "path": full_path,
                        "extension": ext_lower,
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

    #[test]
    fn collects_matching_file_actions_and_tray_actions_from_enabled_plugins_only() {
        let m_on = PluginManifest::from_toml_str(
            r#"
id = "dev.tomoyo.md"
name = "MD"
version = "3.0.0"
[runtime]
kind = "stdio_jsonrpc"
command = "md-bin"
[ui]
entry = "ui/index.html"
[[tray_actions]]
id = "open"
label = "Open MD"
open_ui = true
[[file_actions]]
id = "edit_md"
label = "Edit in MD"
extensions = [".md", "markdown"]
"#,
        )
        .unwrap();
        let m_off = PluginManifest::from_toml_str(
            r#"
id = "dev.tomoyo.disabled"
name = "Off"
version = "1.0.0"
[runtime]
kind = "stdio_jsonrpc"
command = "off-bin"
[[file_actions]]
id = "noop"
label = "Disabled Action"
extensions = ["*"]
"#,
        )
        .unwrap();

        let mut plugins = HashMap::new();
        plugins.insert(
            m_on.id.clone(),
            RegisteredPlugin { manifest: m_on, dir: PathBuf::from("/tmp/md"), live: None },
        );
        plugins.insert(
            m_off.id.clone(),
            RegisteredPlugin { manifest: m_off, dir: PathBuf::from("/tmp/off"), live: None },
        );
        let disabled: HashSet<String> = ["dev.tomoyo.disabled".into()].into_iter().collect();

        let tray = collect_active_tray_actions(&plugins, &disabled);
        assert_eq!(tray.len(), 1);
        assert!(matches!(tray[0].ui_action, Some(ActionKind::OpenWebView { .. })));

        let md_acts = collect_file_actions_for(&plugins, &disabled, "/docs/readme.md", "md");
        assert_eq!(md_acts.len(), 1);
        assert_eq!(md_acts[0].label, "Edit in MD");
        assert!(collect_file_actions_for(&plugins, &disabled, "/docs/pic.png", "png").is_empty());
    }
}
