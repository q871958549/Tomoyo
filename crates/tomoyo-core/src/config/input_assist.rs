//! Opt-in input enhancement settings (zero hooks/RAM when disabled by default).

use serde::{Deserialize, Serialize};

fn default_trigger_prefix() -> String {
    ";".into()
}

pub fn sanitize_trigger_prefix(raw: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| c.is_ascii_graphic() && !c.is_ascii_alphanumeric())
        .take(2)
        .collect();
    if clean.is_empty() {
        default_trigger_prefix()
    } else {
        clean
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputAssistConfig {
    /// Opt-in global snippet auto-expansion (default `false` -> zero keyboard hooks).
    #[serde(default)]
    pub snippet_auto_expand: bool,
    /// Trigger prefix for global snippet expansion (1-2 ASCII punctuation chars, default `";"`).
    #[serde(default = "default_trigger_prefix")]
    pub trigger_prefix: String,
    /// Opt-in Linux X11/XWayland mouse button-hold Super Panel trigger (default `false`).
    #[serde(default)]
    pub linux_mouse_super_panel: bool,
}

impl Default for InputAssistConfig {
    fn default() -> Self {
        Self {
            snippet_auto_expand: false,
            trigger_prefix: default_trigger_prefix(),
            linux_mouse_super_panel: false,
        }
    }
}

impl InputAssistConfig {
    pub fn sanitize(&mut self) {
        self.trigger_prefix = sanitize_trigger_prefix(&self.trigger_prefix);
    }

    pub fn is_active(&self, is_linux: bool, super_panel_enabled: bool) -> bool {
        self.snippet_auto_expand || (is_linux && self.linux_mouse_super_panel && super_panel_enabled)
    }
}
