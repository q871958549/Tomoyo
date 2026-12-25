use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Single executable action bound to a result row (`actions[0]` runs on Enter; others via Tab menu).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionSpec {
    /// Stable action identifier unique within the result item.
    pub id: String,
    /// Human-readable label shown in the action menu.
    pub label: String,
    /// Optional shortcut hint displayed alongside the label (e.g. `"Enter"` or `"Shift+Enter"`).
    #[serde(default)]
    pub shortcut: Option<String>,
    /// Concrete host operation performed when this action is invoked.
    pub kind: ActionKind,
}

/// Discriminated union of actions executed by the Tomoyo Launcher host.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionKind {
    /// Open or launch a local file, folder, or executable path.
    LaunchPath {
        /// Target file, folder, or executable path.
        path: String,
        /// Optional command-line arguments.
        #[serde(default)]
        args: Option<String>,
        /// Optional working directory for the spawned process.
        #[serde(default)]
        working_dir: Option<String>,
    },
    /// Launch an executable with elevated administrator privileges.
    LaunchAsAdmin {
        /// Target executable path.
        path: String,
        /// Optional command-line arguments.
        #[serde(default)]
        args: Option<String>,
        /// Optional working directory for the spawned process.
        #[serde(default)]
        working_dir: Option<String>,
    },
    /// Reveal and select `path` in the OS file manager.
    RevealInExplorer {
        /// Path to reveal in the file manager.
        path: String,
    },
    /// Open a terminal emulator rooted at `dir`.
    OpenTerminalAt {
        /// Directory path where the terminal should start.
        dir: String,
    },
    /// Open a URL with the OS default browser or protocol handler.
    OpenUrl {
        /// URL to open.
        url: String,
    },
    /// Copy UTF-8 text to the system clipboard and optionally paste it into the active window.
    CopyText {
        /// Text content to place on the clipboard.
        text: String,
        /// Whether to synthesize a paste action immediately after copying.
        #[serde(default)]
        paste_immediately: bool,
    },
    /// Copy an image file to the system clipboard and optionally paste it into the active window.
    CopyImage {
        /// Local image file path.
        path: String,
        /// Whether to synthesize a paste action immediately after copying.
        #[serde(default)]
        paste_immediately: bool,
    },
    /// Bring an existing native window handle to the foreground.
    FocusWindow {
        /// Platform window handle (Win32 `HWND` cast to `isize`).
        hwnd: isize,
    },
    /// Replace the launcher search input with `query` without closing the launcher.
    FillQuery {
        /// Replacement query string.
        query: String,
    },
    /// Execute a built-in OS power or utility command.
    SystemCommand {
        /// OS command variant to execute.
        command: SystemCommandKind,
    },
    /// Execute an internal Tomoyo Launcher host command.
    InternalCommand {
        /// Internal command variant to execute.
        command: InternalCommandKind,
    },
    /// Forward execution to a plugin's `tomoyo/execute` RPC handler.
    PluginExecute {
        /// Target plugin ID from `tomoyo-plugin.toml`.
        plugin_id: String,
        /// Action identifier dispatched to the plugin.
        action_id: String,
        /// Arbitrary JSON payload passed to `ExecuteRequest::payload`.
        #[serde(default)]
        payload: Value,
    },
    /// Spawns the ephemeral `tomoyo-webview-host` executable on demand (0 idle RAM).
    OpenWebView {
        /// Owning plugin ID for data storage and Hybrid RPC scoping.
        plugin_id: String,
        /// Window title displayed by the WebView host.
        title: String,
        /// Relative or absolute path to the HTML entrypoint.
        entry_path: String,
        /// Whether to inject the `window.utools` compatibility shim.
        #[serde(default)]
        utools_compat: bool,
        /// Initial query string exposed via `window.tomoyo.initialQuery` and `onEnter`.
        #[serde(default)]
        initial_query: String,
        /// Initial window width in logical pixels.
        #[serde(default = "default_wv_width")]
        width: u32,
        /// Initial window height in logical pixels.
        #[serde(default = "default_wv_height")]
        height: u32,
        /// Soft/hard memory ceiling (MB) enforced on the ephemeral WebView process.
        #[serde(default = "default_wv_mem")]
        max_memory_mb: u32,
        /// Optional window icon path.
        #[serde(default)]
        icon_path: Option<String>,
        /// Optional host display mode hint (`"auto"`, `"inline"`, or `"window"`).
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

/// Built-in operating system power and utility commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemCommandKind {
    /// Lock the active desktop session.
    LockWorkstation,
    /// Put the machine to sleep / suspend.
    Sleep,
    /// Empty the system recycle bin or trash.
    EmptyRecycleBin,
    /// Open OS system settings.
    OpenSettings,
    /// Open the OS task/process manager.
    OpenTaskManager,
    /// Launch the default terminal emulator.
    OpenTerminal,
}

/// Internal commands handled directly by the Tomoyo Launcher host shell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InternalCommandKind {
    /// Run immediate hibernation cleanup and memory trimming.
    TriggerHibernateGc,
    /// Reload configuration, providers, and plugin manifests.
    ReloadAll,
    /// Terminate the launcher process cleanly.
    QuitApp,
    /// Re-run the active search query immediately.
    RefreshQuery,
    /// Open `config.toml` in the default editor.
    OpenConfigFile,
    /// Open the Settings Center window on its default route.
    OpenSettingsWindow,
    /// Open the Settings Center window navigated to a specific route.
    OpenSettingsRoute {
        /// Target route slug inside Settings Center.
        route: String,
    },
    /// Reset launcher window size and position to defaults.
    ResetWindowGeometry,
    /// Switch the active UI theme (`"dark"`, `"light"`, or `"system"`).
    SetTheme {
        /// Theme identifier.
        theme: String,
    },
    /// Switch the active UI language code (e.g. `"en"` or `"zh"`).
    SetLanguage {
        /// Language code.
        lang: String,
    },
    /// Set the launcher UI font family.
    SetFontFamily {
        /// System font family name.
        family: String,
        /// Human-readable font label shown in confirmations.
        label: String,
    },
    /// Check remote releases for a newer Tomoyo Launcher version.
    CheckForUpdates,
    /// Download and install an available Tomoyo Launcher update.
    InstallUpdate,
    /// Clear any pasted image/file context capsule from the search bar.
    ClearAttachedContext,
    /// Mark the first-run onboarding prompt as dismissed.
    DismissOnboarding,
    /// Read a local image file and copy it as a base64 data URI.
    CopyImageAsBase64 {
        /// Local image file path.
        path: String,
    },
    /// Terminate a running OS process by PID.
    KillProcess {
        /// Target process identifier.
        pid: u32,
        /// Process name shown in confirmation/toast messages.
        name: String,
    },
    /// Toggle launching Tomoyo automatically at login.
    ToggleAutostart,
    /// Enable or disable an OS startup entry.
    ToggleStartupItem {
        /// Startup source registry/directory identifier.
        source: String,
        /// Startup entry name.
        name: String,
        /// `true` to enable the entry, `false` to disable it.
        enable: bool,
    },
    /// Show or hide the right-hand declarative preview pane.
    TogglePreviewPane,
    /// Extract a `.zip` archive into its containing directory.
    ExtractZipHere {
        /// Path to the `.zip` archive.
        path: String,
    },
    /// Copy the UTF-8 contents of a file to the clipboard.
    CopyFileContents {
        /// Path to the text file.
        path: String,
    },
    /// Compute the SHA-256 hex digest of a file and copy or display it.
    ComputeFileSha256 {
        /// Path to the file to hash.
        path: String,
    },
    /// Execute a saved automation flow by ID.
    RunFlow {
        /// Automation flow identifier.
        flow_id: String,
        /// Input argument passed to the flow.
        input: String,
    },
}
