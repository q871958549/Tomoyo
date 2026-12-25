use crate::v2::{PluginEventKind, PluginHotkeyDecl, PluginSettingField};
use crate::v3::{
    PluginFileActionDecl, PluginQuickEntryDecl, PluginTextActionDecl, PluginTrayActionDecl,
    PluginUiConfig,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

/// Errors returned when parsing or validating a `tomoyo-plugin.toml` manifest.
#[derive(Debug, Error)]
pub enum ManifestError {
    /// Failed to deserialize TOML syntax into [`PluginManifest`].
    #[error("failed to parse plugin manifest TOML: {0}")]
    Toml(#[from] toml::de::Error),
    /// Manifest parsed syntactically but violated a semantic invariant.
    #[error("invalid plugin manifest: {0}")]
    Invalid(String),
}

/// Preferred UI presentation mode declared by a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginDisplayMode {
    /// Let the host decide between inline results and an ephemeral window.
    #[default]
    Auto,
    /// Prefer rendering results inline inside the launcher list/preview pane.
    Inline,
    /// Prefer opening a dedicated ephemeral WebView window.
    Window,
}

impl PluginDisplayMode {
    /// Returns the canonical lowercase wire string (`"auto"`, `"inline"`, or `"window"`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Inline => "inline",
            Self::Window => "window",
        }
    }

    /// Parses an optional display mode string, defaulting unknown values to [`Self::Auto`].
    pub fn from_opt_str(raw: Option<&str>) -> Self {
        match raw.map(str::trim).unwrap_or("").to_ascii_lowercase().as_str() {
            "inline" => Self::Inline,
            "window" => Self::Window,
            _ => Self::Auto,
        }
    }
}

/// Plugin manifest stored as `tomoyo-plugin.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginManifest {
    /// Reverse-DNS unique plugin identifier (e.g. `"dev.example.my-plugin"`).
    pub id: String,
    /// Human-readable plugin display name.
    pub name: String,
    /// Semantic version string (e.g. `"1.0.0"`).
    pub version: String,
    /// Short summary shown in Plugin Center and search results.
    #[serde(default)]
    pub description: String,
    /// Plugin author or organization name.
    #[serde(default)]
    pub author: String,
    /// SPDX license identifier (e.g. `"MIT"`).
    #[serde(default)]
    pub license: String,
    /// Optional project homepage or repository URL.
    #[serde(default)]
    pub homepage: Option<String>,
    /// Relative asset path (e.g. `"icon.png"`) inside the plugin directory for dedicated logo rendering.
    #[serde(default)]
    pub icon: Option<String>,
    /// Catalog category (`"productivity"`, `"docs"`, `"dev"`, `"ai"`, `"media"`, `"system"`).
    #[serde(default)]
    pub category: Option<String>,
    /// Preferred host display mode (`"auto"`, `"inline"`, or `"window"`).
    #[serde(default)]
    pub display_mode: PluginDisplayMode,
    /// Searchable tags in the scalable Plugin Center.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Execution runtime configuration (`stdio_jsonrpc`, `wasm`, or `webview`).
    pub runtime: RuntimeConfig,
    /// Query, regex, clipboard, and file-extension trigger rules.
    #[serde(default)]
    pub triggers: TriggerConfig,
    /// Capability permissions requested by the plugin.
    #[serde(default)]
    pub permissions: Vec<Permission>,
    /// Memory and timeout ceilings enforced by the host.
    #[serde(default)]
    pub resources: ResourceLimits,
    /// Protocol v2: declarative global hotkeys managed by Tomoyo's microkernel.
    #[serde(default)]
    pub hotkeys: Vec<PluginHotkeyDecl>,
    /// Protocol v2: opt-in host events delivered via `tomoyo/event` JSON-RPC.
    #[serde(default)]
    pub events: Vec<PluginEventKind>,
    /// Protocol v2: declarative settings schema auto-rendered in Settings Center.
    #[serde(default)]
    pub settings: Vec<PluginSettingField>,
    /// Protocol v3: optional WebView frontend attached to a STDIO/WASM backend (Hybrid plugin).
    #[serde(default)]
    pub ui: Option<PluginUiConfig>,
    /// Protocol v3: declarative system-tray actions exposed dynamically while enabled.
    #[serde(default)]
    pub tray_actions: Vec<PluginTrayActionDecl>,
    /// Protocol v3: declarative file-extension actions appended to matching file results (`Tab` menu).
    #[serde(default)]
    pub file_actions: Vec<PluginFileActionDecl>,
    /// Protocol v3: declarative text/selection actions exposed in Tomoyo's native Super Panel.
    #[serde(default)]
    pub text_actions: Vec<PluginTextActionDecl>,
    /// Protocol v3.1: declarative quick sub-commands indexed in main launcher search.
    #[serde(default)]
    pub quick_entries: Vec<PluginQuickEntryDecl>,
}

/// Execution backend configuration for a plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RuntimeConfig {
    /// Out-of-process isolated child speaking newline-delimited JSON-RPC 2.0 on stdio.
    StdioJsonrpc {
        /// Executable name or path relative to the plugin directory.
        command: String,
        /// Command-line arguments passed when launching the child process.
        #[serde(default)]
        args: Vec<String>,
        /// Extra environment variables injected into the child process.
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    /// Capability-sandboxed, fuel-metered WebAssembly plugin (`.wasm` or `.wat`).
    Wasm {
        /// Relative path to the compiled `.wasm` or `.wat` module.
        module: String,
        /// Per-invocation instruction fuel ceiling (prevents infinite loops).
        #[serde(default = "default_wasm_fuel")]
        max_fuel: u64,
    },
    /// On-demand ephemeral WebView host (spawned on open, terminated on close — 0 idle RAM!).
    Webview {
        /// Relative path to the HTML entrypoint inside the plugin directory.
        entry: String,
        /// Whether to inject the `window.utools` compatibility shim.
        #[serde(default = "default_true")]
        utools_compat: bool,
        /// Default window width in logical pixels.
        #[serde(default = "default_webview_width")]
        width: u32,
        /// Default window height in logical pixels.
        #[serde(default = "default_webview_height")]
        height: u32,
    },
}

fn default_wasm_fuel() -> u64 {
    5_000_000
}
fn default_true() -> bool {
    true
}
fn default_webview_width() -> u32 {
    860
}
fn default_webview_height() -> u32 {
    600
}

impl RuntimeConfig {
    /// Returns a compact uppercase runtime badge (`"STDIO"`, `"WASM"`, or `"WEBVIEW"`).
    pub fn kind_badge(&self) -> &'static str {
        match self {
            Self::StdioJsonrpc { .. } => "STDIO",
            Self::Wasm { .. } => "WASM",
            Self::Webview { .. } => "WEBVIEW",
        }
    }
}

/// Rules determining when the launcher routes queries or context to a plugin.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TriggerConfig {
    /// Keyword triggers, e.g. `["hi", "hello"]` matched on `hi <args>` or exact `hi`.
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Optional regex pattern tested against the raw query.
    #[serde(default)]
    pub regex: Option<String>,
    /// Optional clipboard content kinds that activate this plugin.
    #[serde(default)]
    pub clipboard_types: Vec<ClipboardKind>,
    /// Protocol v3: file extensions this plugin handles (indexed alongside `[[file_actions]]`).
    #[serde(default)]
    pub file_extensions: Vec<String>,
    /// If true, receives global fallback queries (opt-in; keep false for zero idle cost).
    #[serde(default)]
    pub match_all: bool,
}

/// Clipboard payload classes that may trigger a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClipboardKind {
    /// Plain text content.
    Text,
    /// HTTP(S) or protocol URL.
    Url,
    /// Local filesystem path.
    Path,
    /// Valid JSON document or fragment.
    Json,
    /// Color literal (hex, RGB, or HSL).
    Color,
    /// Raster image payload.
    Image,
}

/// Explicit host capabilities declared by a plugin and governed in Settings Center.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Read files from the local filesystem.
    FilesystemRead,
    /// Create, modify, or delete files on the local filesystem.
    FilesystemWrite,
    /// Perform outbound network requests.
    Network,
    /// Read or write the system clipboard.
    Clipboard,
    /// Spawn external shell commands or subprocesses.
    ShellExec,
    /// Query host operating system metadata and runtime diagnostics.
    SystemInfo,
    /// Protocol v3: lossless selection text capture from the active foreground app.
    SelectionRead,
}

/// Per-plugin memory and execution timeout budgets enforced by the host.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResourceLimits {
    /// Hard memory limit per plugin (MB). Enforced via Windows Job Object or WASM StoreLimits.
    #[serde(default = "default_max_memory_mb")]
    pub max_memory_mb: u32,
    /// Seconds of inactivity before the host automatically reaps/unloads the plugin.
    #[serde(default = "default_idle_timeout_secs")]
    pub idle_timeout_secs: u64,
    /// Per-query RPC timeout in milliseconds.
    #[serde(default = "default_query_timeout_ms")]
    pub query_timeout_ms: u64,
}

fn default_max_memory_mb() -> u32 {
    128
}
fn default_idle_timeout_secs() -> u64 {
    60
}
fn default_query_timeout_ms() -> u64 {
    1500
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_memory_mb: default_max_memory_mb(),
            idle_timeout_secs: default_idle_timeout_secs(),
            query_timeout_ms: default_query_timeout_ms(),
        }
    }
}

impl PluginManifest {
    /// Parses a TOML manifest string and validates all semantic constraints.
    pub fn from_toml_str(input: &str) -> Result<Self, ManifestError> {
        let manifest: Self = toml::from_str(input)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validates required fields and numeric resource bounds.
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.id.trim().is_empty() {
            return Err(ManifestError::Invalid("`id` must not be empty".into()));
        }
        if self.name.trim().is_empty() {
            return Err(ManifestError::Invalid("`name` must not be empty".into()));
        }
        if self.resources.max_memory_mb == 0 || self.resources.max_memory_mb > 4096 {
            return Err(ManifestError::Invalid(
                "`resources.max_memory_mb` must be between 1 and 4096".into(),
            ));
        }
        if self.resources.query_timeout_ms == 0 {
            return Err(ManifestError::Invalid(
                "`resources.query_timeout_ms` must be > 0".into(),
            ));
        }
        Ok(())
    }

    /// Returns `true` if the manifest declares `perm` in [`Self::permissions`].
    pub fn has_permission(&self, perm: Permission) -> bool {
        self.permissions.contains(&perm)
    }

    /// Returns `true` if the plugin provides a WebView entrypoint (standalone or Hybrid `[ui]`).
    pub fn has_ui(&self) -> bool {
        self.ui.is_some() || matches!(self.runtime, RuntimeConfig::Webview { .. })
    }
}

#[cfg(test)]
#[path = "manifest_tests.rs"]
mod tests;
