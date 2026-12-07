use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub shortcut: Option<String>,
    pub kind: ActionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionKind {
    LaunchPath {
        path: String,
        #[serde(default)]
        args: Option<String>,
        #[serde(default)]
        working_dir: Option<String>,
    },
    LaunchAsAdmin {
        path: String,
        #[serde(default)]
        args: Option<String>,
        #[serde(default)]
        working_dir: Option<String>,
    },
    RevealInExplorer {
        path: String,
    },
    OpenTerminalAt {
        dir: String,
    },
    OpenUrl {
        url: String,
    },
    CopyText {
        text: String,
        #[serde(default)]
        paste_immediately: bool,
    },
    CopyImage {
        path: String,
        #[serde(default)]
        paste_immediately: bool,
    },
    FocusWindow {
        hwnd: isize,
    },
    FillQuery {
        query: String,
    },
    SystemCommand {
        command: SystemCommandKind,
    },
    InternalCommand {
        command: InternalCommandKind,
    },
    PluginExecute {
        plugin_id: String,
        action_id: String,
        #[serde(default)]
        payload: Value,
    },
    /// Spawns the ephemeral `tomoyo-webview-host` executable on demand (0 idle RAM).
    OpenWebView {
        plugin_id: String,
        title: String,
        entry_path: String,
        #[serde(default)]
        utools_compat: bool,
        #[serde(default)]
        initial_query: String,
        #[serde(default = "default_wv_width")]
        width: u32,
        #[serde(default = "default_wv_height")]
        height: u32,
        #[serde(default = "default_wv_mem")]
        max_memory_mb: u32,
        #[serde(default)]
        icon_path: Option<String>,
        #[serde(default)]
        display_mode: Option<String>,
    },
}

fn default_wv_width() -> u32 {
    860
}
fn default_wv_height() -> u32 {
    600
}
fn default_wv_mem() -> u32 {
    256
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemCommandKind {
    LockWorkstation,
    Sleep,
    EmptyRecycleBin,
    OpenSettings,
    OpenTaskManager,
    OpenTerminal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InternalCommandKind {
    TriggerHibernateGc,
    ReloadAll,
    QuitApp,
    RefreshQuery,
    OpenConfigFile,
    OpenSettingsWindow,
    OpenSettingsRoute { route: String },
    ResetWindowGeometry,
    SetTheme { theme: String },
    SetLanguage { lang: String },
    SetFontFamily { family: String, label: String },
    CheckForUpdates,
    InstallUpdate,
    ClearAttachedContext,
    DismissOnboarding,
    CopyImageAsBase64 { path: String },
    KillProcess { pid: u32, name: String },
    ToggleAutostart,
    ToggleStartupItem {
        source: String,
        name: String,
        enable: bool,
    },
    TogglePreviewPane,
    ExtractZipHere { path: String },
    CopyFileContents { path: String },
    ComputeFileSha256 { path: String },
    RunFlow { flow_id: String, input: String },
}
