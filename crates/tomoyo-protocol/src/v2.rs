//! Tomoyo Plugin Protocol v2: declarative global hotkeys, event subscriptions & typed settings schema.
//!
//! 100% backward-compatible with v1 manifests (`#[serde(default)]` everywhere).

use crate::v3::SettingVisibleIf;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Declarative global hotkey registered & governed centrally by Tomoyo's microkernel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginHotkeyDecl {
    /// Stable slot ID unique within the plugin (e.g. `"quick_note"`).
    pub id: String,
    /// Human-readable label shown in Settings Center & Hotkey Doctor.
    pub label: String,
    /// Optional factory default shortcut (keep `""` for opt-in unbound).
    #[serde(default)]
    pub default_hotkey: String,
    /// Optional launcher query filled when pressed (e.g. `"note "`).
    /// When empty, dispatches `tomoyo/event` (`hotkey_triggered`) directly to the plugin.
    #[serde(default)]
    pub trigger_query: String,
    /// Protocol v3: if true (and `selection_read` permission is granted), captures the current
    /// foreground selection losslessly into `event.data.selected_text` before dispatching.
    #[serde(default)]
    pub capture_selection: bool,
}

/// Event kinds a plugin may subscribe to via `events = [...]` in `tomoyo-plugin.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginEventKind {
    /// Newly copied plain-text clipboard content.
    ClipboardText,
    /// Newly copied image clipboard content.
    ClipboardImage,
    /// One of the plugin's declared global hotkeys was triggered.
    HotkeyTriggered,
}

/// Payload delivered over JSON-RPC `tomoyo/event` to subscribed plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginEventPayload {
    /// Event kind being delivered.
    pub event: PluginEventKind,
    /// Event-specific JSON payload (e.g. `selected_text` for selection hotkeys).
    #[serde(default)]
    pub data: Value,
    /// Protocol v3: merged plugin settings injected by `PluginHost`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_settings: BTreeMap<String, Value>,
}

impl PluginEventPayload {
    /// Constructs a [`PluginEventPayload`] with an empty settings map.
    pub fn new(event: PluginEventKind, data: Value) -> Self {
        Self {
            event,
            data,
            plugin_settings: BTreeMap::new(),
        }
    }
}

/// Select dropdown option inside a declarative `PluginSettingField`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingOption {
    /// Value persisted into `config.toml` and passed in `plugin_settings`.
    pub value: String,
    /// Human-readable option label shown in Settings Center.
    pub label: String,
}

/// Controlled UI widget type for declarative plugin settings (rendered automatically by Settings Center).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SettingFieldKind {
    /// Single-line text input widget.
    Text {
        /// Optional placeholder hint shown when empty.
        #[serde(default)]
        placeholder: String,
    },
    /// Boolean toggle switch widget.
    Bool,
    /// Bounded integer numeric input/stepper widget.
    Number {
        /// Minimum allowed value.
        #[serde(default)]
        min: i64,
        /// Maximum allowed value.
        #[serde(default = "default_num_max")]
        max: i64,
        /// Step increment used by UI controls.
        #[serde(default = "default_num_step")]
        step: i64,
    },
    /// Single-choice dropdown select widget.
    Select {
        /// Available dropdown options.
        #[serde(default)]
        options: Vec<SettingOption>,
    },
    /// Protocol v3: encrypted OS credential store (Win32 DPAPI / Linux Secret Service; never plaintext).
    Secret {
        /// Optional placeholder hint shown when unset.
        #[serde(default)]
        placeholder: String,
    },
    /// Protocol v3: interactive hotkey recorder widget stored in plugin settings.
    Hotkey {
        /// Optional quick-pick hotkey presets.
        #[serde(default)]
        presets: Vec<String>,
    },
    /// Protocol v3: directory path input with native OS folder picker.
    Dir {
        /// Optional placeholder path hint.
        #[serde(default)]
        placeholder: String,
    },
    /// Protocol v3: file path input with native OS file picker.
    File {
        /// Optional placeholder path hint.
        #[serde(default)]
        placeholder: String,
        /// Allowed file extensions without leading dots (empty accepts any file).
        #[serde(default)]
        extensions: Vec<String>,
    },
}

fn default_num_max() -> i64 {
    100
}
fn default_num_step() -> i64 {
    1
}

/// Single declarative setting entry defined via `[[settings]]` in `tomoyo-plugin.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginSettingField {
    /// Setting key stored in `config.toml` and injected via `plugin_settings`.
    pub key: String,
    /// Human-readable label shown in Settings Center.
    pub label: String,
    /// Optional helper description rendered beneath the control.
    #[serde(default)]
    pub description: String,
    /// Optional grouping header rendered inside Settings Center's plugin drawer.
    #[serde(default)]
    pub section: String,
    /// Optional conditional visibility predicate referencing another field's value.
    #[serde(default)]
    pub visible_if: Option<SettingVisibleIf>,
    /// Widget kind and widget-specific constraints.
    #[serde(flatten)]
    pub kind: SettingFieldKind,
    /// Default value used before the user overrides this setting.
    #[serde(default)]
    pub default: Value,
}

#[cfg(test)]
mod tests {
    use crate::PluginManifest;

    #[test]
    fn parses_protocol_v2_hotkeys_events_and_settings_schema() {
        let toml_src = r#"
id = "dev.tomoyo.notes"
name = "Local Notes"
version = "2.0.0"
events = ["hotkey_triggered"]

[runtime]
kind = "stdio_jsonrpc"
command = "tomoyo-plugin-notes"

[triggers]
keywords = ["note"]

[[hotkeys]]
id = "quick_note"
label = "快速记笔记"
default_hotkey = ""
trigger_query = "note "

[[settings]]
key = "max_results"
label = "最多显示条数"
description = "单次检索上限"
type = "number"
min = 5
max = 30
step = 5
default = 15

[[settings]]
key = "mode"
label = "排序方式"
type = "select"
default = "recent"
options = [
  { value = "recent", label = "最近修改" },
  { value = "title", label = "标题排序" }
]
"#;
        let m = PluginManifest::from_toml_str(toml_src).unwrap();
        assert_eq!(m.hotkeys.len(), 1);
        assert_eq!(m.hotkeys[0].id, "quick_note");
        assert_eq!(m.events.len(), 1);
        assert_eq!(m.settings.len(), 2);
        assert_eq!(m.settings[0].key, "max_results");
        assert_eq!(m.settings[1].key, "mode");
    }
}
