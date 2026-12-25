//! Tomoyo Plugin Protocol v3: Hybrid WebView↔Backend RPC, declarative tray & file actions,
//! conditional settings, and direct WebView launch responses.
//!
//! 100% backward-compatible with v1/v2 manifests (`#[serde(default)]` everywhere).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Optional WebView frontend attached to a STDIO or WASM plugin (Hybrid Plugin Architecture).
/// Enables `window.tomoyo.callPlugin(method, params)` bidirectional RPC to the plugin's own backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginUiConfig {
    /// Relative HTML entrypoint inside the plugin directory (e.g. `"ui/index.html"`).
    pub entry: String,
    /// Whether to inject the `window.utools` compatibility shim into the WebView page.
    #[serde(default)]
    pub utools_compat: bool,
    /// Default WebView window width in logical pixels.
    #[serde(default = "default_ui_width")]
    pub width: u32,
    /// Default WebView window height in logical pixels.
    #[serde(default = "default_ui_height")]
    pub height: u32,
}

fn default_ui_width() -> u32 {
    820
}
fn default_ui_height() -> u32 {
    600
}

/// Declarative system-tray action exposed dynamically only while this plugin is installed & enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginTrayActionDecl {
    /// Stable action identifier unique within the plugin.
    pub id: String,
    /// Human-readable label shown in the OS system tray menu.
    pub label: String,
    /// Optional launcher query filled when clicked (e.g. `"md "`).
    #[serde(default)]
    pub trigger_query: String,
    /// Optional backend action ID executed via `tomoyo/execute` when `trigger_query` is empty.
    #[serde(default)]
    pub action_id: String,
    /// If true and the plugin declares `[ui]` or `runtime.kind = "webview"`, opens its WebView directly.
    #[serde(default)]
    pub open_ui: bool,
}

/// Declarative file-extension secondary action appended to matching file results (`Tab` menu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginFileActionDecl {
    /// Stable action identifier (also used as `action_id` for `PluginExecute` when `query_template` is empty).
    pub id: String,
    /// Action label displayed in the file result's `Tab` action menu.
    pub label: String,
    /// File extensions matched case-insensitively without leading dot (e.g. `["md", "markdown"]` or `["*"]`).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Optional keyboard shortcut hint displayed in the action menu.
    #[serde(default)]
    pub shortcut: Option<String>,
    /// Optional launcher query template supporting `{path}` placeholder; when empty, dispatches `PluginExecute`.
    #[serde(default)]
    pub query_template: String,
    /// Minimum attached/selected files required to expose this action (`1` by default; `>= 2` for multi-file batches).
    #[serde(default = "default_min_files")]
    pub min_files: usize,
    /// Optional maximum attached/selected files supported by this action.
    #[serde(default)]
    pub max_files: Option<usize>,
    /// Explicitly marks this action as a multi-file batch action (`payload.paths`).
    #[serde(default)]
    pub multi: bool,
}

fn default_min_files() -> usize {
    1
}

impl PluginFileActionDecl {
    /// Returns `true` when this action expects multiple selected or attached files (`payload.paths`).
    pub fn is_multi_file(&self) -> bool {
        self.multi || self.min_files >= 2
    }
}

/// Declarative quick sub-command indexed directly in Tomoyo's main search (zero idle RAM).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginQuickEntryDecl {
    /// Stable entry identifier unique within the plugin.
    pub id: String,
    /// Primary title indexed in main launcher search.
    pub title: String,
    /// Secondary subtitle line shown beneath `title`.
    #[serde(default)]
    pub subtitle: String,
    /// Extra trigger keywords matched against user input.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Optional short pill badge rendered on the result row.
    #[serde(default)]
    pub badge: String,
    /// Optional backend action ID invoked via `tomoyo/execute`.
    #[serde(default)]
    pub action_id: String,
    /// Arbitrary JSON payload forwarded to `tomoyo/execute`.
    #[serde(default)]
    pub payload: Value,
    /// Optional launcher query filled when selected.
    #[serde(default)]
    pub trigger_query: String,
    /// If `true`, opens the plugin's WebView / Hybrid UI directly on selection.
    #[serde(default)]
    pub open_ui: bool,
}

/// Declarative Super Panel text/selection action exposed when matching text is selected anywhere on screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginTextActionDecl {
    /// Stable action identifier (also used as `action_id` for `PluginExecute` when `query_template` is empty).
    pub id: String,
    /// Action label displayed inside Tomoyo's native Super Panel.
    pub label: String,
    /// Selection kinds matched case-insensitively (`"text"`, `"url"`, `"json"`, `"color"`, `"path"`, `"code"`, `"any"`).
    /// Empty defaults to `["any"]`.
    #[serde(default)]
    pub match_kinds: Vec<String>,
    /// Optional shortcut hint displayed alongside the action label.
    #[serde(default)]
    pub shortcut: Option<String>,
    /// Optional launcher query template supporting `{text}` placeholder; when empty, dispatches `PluginExecute`.
    #[serde(default)]
    pub query_template: String,
}

/// Conditional display rule for a `[[settings]]` field in Settings Center.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingVisibleIf {
    /// Key of another `[[settings]]` field in the same manifest.
    pub key: String,
    /// Expected JSON value that makes the dependent setting visible.
    pub equals: Value,
}

/// Request returned by a plugin's `ExecuteResponse` to directly open its own WebView / Hybrid UI
/// without forcing the launcher search box open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenWebViewRequest {
    /// Optional relative entry override; defaults to manifest `[ui].entry` or `runtime.entry`.
    #[serde(default)]
    pub entry: Option<String>,
    /// Optional window title override; defaults to manifest `name`.
    #[serde(default)]
    pub title: Option<String>,
    /// Initial query/context passed to `window.tomoyo.initialQuery` & `onEnter`.
    #[serde(default)]
    pub initial_query: String,
    /// Optional window width override in logical pixels.
    #[serde(default)]
    pub width: Option<u32>,
    /// Optional window height override in logical pixels.
    #[serde(default)]
    pub height: Option<u32>,
}

/// JSON-RPC `tomoyo/call` request params forwarded from a Hybrid plugin's WebView frontend
/// (`window.tomoyo.callPlugin(method, params)`) to its isolated STDIO/WASM backend.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginCallRequest {
    /// Backend RPC method name dispatched to the plugin.
    pub method: String,
    /// Arbitrary JSON parameters sent from the WebView frontend.
    #[serde(default)]
    pub params: Value,
    /// Merged plugin settings injected by `PluginHost`.
    #[serde(default)]
    pub plugin_settings: BTreeMap<String, Value>,
    /// Decrypted plugin secrets injected by `PluginHost` (OS Keychain / DPAPI).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_secrets: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use crate::{Permission, PluginManifest, SettingFieldKind};

    #[test]
    fn parses_protocol_v3_hybrid_ui_tray_file_actions_and_rich_settings() {
        let toml_src = r#"
id = "dev.tomoyo.hybrid-demo"
name = "Hybrid Translator"
version = "3.0.0"
permissions = ["network", "selection_read"]

[runtime]
kind = "stdio_jsonrpc"
command = "hybrid-demo"

[ui]
entry = "ui/index.html"
width = 780
height = 620

[triggers]
keywords = ["tr"]
file_extensions = ["md", "txt"]

[[hotkeys]]
id = "sel_tr"
label = "划词翻译"
default_hotkey = ""
capture_selection = true

[[tray_actions]]
id = "open_ui"
label = "打开翻译工作台..."
open_ui = true

[[file_actions]]
id = "open_md"
label = "使用 Hybrid 打开"
extensions = ["md", "markdown"]

[[file_actions]]
id = "merge_batch"
label = "批量处理图片"
extensions = ["png", "jpg"]
min_files = 2
max_files = 16
multi = true

[[quick_entries]]
id = "quick_tr_entry"
title = "划词对照翻译"
subtitle = "一键打开对照翻译面板"
keywords = ["fanyi", "fy"]
badge = "TR"
open_ui = true

[[text_actions]]
id = "quick_tr"
label = "多源对照翻译"
match_kinds = ["text", "any"]
query_template = "tr {text}"

[[settings]]
key = "api_key"
label = "API Key"
section = "凭据配置"
type = "secret"
placeholder = "sk-..."

[[settings]]
key = "save_dir"
label = "保存目录"
section = "存储路径"
type = "dir"
placeholder = "/tmp"

[[settings]]
key = "bin_path"
label = "自定义程序"
type = "file"
extensions = ["exe", "sh"]

[[settings]]
key = "quick_key"
label = "二级快捷键"
type = "hotkey"
presets = ["Alt+T", "Ctrl+Shift+T"]
visible_if = { key = "enable_extra", equals = true }
"#;
        let m = PluginManifest::from_toml_str(toml_src).unwrap();
        assert!(m.has_permission(Permission::SelectionRead));
        assert_eq!(m.ui.as_ref().unwrap().entry, "ui/index.html");
        assert!(m.hotkeys[0].capture_selection);
        assert_eq!(m.tray_actions.len(), 1);
        assert!(m.tray_actions[0].open_ui);
        assert_eq!(m.file_actions.len(), 2);
        assert_eq!(m.file_actions[0].extensions, vec!["md", "markdown"]);
        assert!(!m.file_actions[0].is_multi_file());
        assert!(m.file_actions[1].is_multi_file());
        assert_eq!(m.file_actions[1].min_files, 2);
        assert_eq!(m.file_actions[1].max_files, Some(16));
        assert_eq!(m.quick_entries.len(), 1);
        assert_eq!(m.quick_entries[0].id, "quick_tr_entry");
        assert!(m.quick_entries[0].open_ui);
        assert_eq!(m.text_actions.len(), 1);
        assert_eq!(m.text_actions[0].match_kinds, vec!["text", "any"]);
        assert_eq!(m.triggers.file_extensions, vec!["md", "txt"]);
        assert!(matches!(m.settings[0].kind, SettingFieldKind::Secret { .. }));
        assert_eq!(m.settings[0].section, "凭据配置");
        assert!(matches!(m.settings[1].kind, SettingFieldKind::Dir { .. }));
        assert!(matches!(m.settings[2].kind, SettingFieldKind::File { .. }));
        assert!(matches!(m.settings[3].kind, SettingFieldKind::Hotkey { .. }));
        assert_eq!(m.settings[3].visible_if.as_ref().unwrap().key, "enable_extra");
    }
}
