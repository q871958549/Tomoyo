use crate::{OpenWebViewRequest, SearchFilter};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub use crate::actions::{ActionKind, ActionSpec, InternalCommandKind, SystemCommandKind};

/// Category tag displayed as a compact pill badge on each result row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultCategory {
    /// Installed desktop application.
    App,
    /// Local filesystem file.
    File,
    /// Local filesystem directory.
    Folder,
    /// Built-in calculator or conversion result.
    Calc,
    /// Clipboard history entry.
    Clipboard,
    /// Open native window switcher entry.
    Window,
    /// System command or launcher internal action.
    System,
    /// Third-party or official plugin result.
    Plugin,
    /// Web search or URL entry.
    Web,
}

impl ResultCategory {
    /// Returns the compact uppercase pill badge text for this category.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::App => "APP",
            Self::File => "FILE",
            Self::Folder => "DIR",
            Self::Calc => "CALC",
            Self::Clipboard => "CLIP",
            Self::Window => "WIN",
            Self::System => "SYS",
            Self::Plugin => "EXT",
            Self::Web => "WEB",
        }
    }
}

/// Icon descriptor resolved natively by the UI shell.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum IconSpec {
    /// Extract native shell icon for a file, folder, or `.lnk` path.
    ShellPath(String),
    /// Render a local PNG/ICO/WebP/JPG plugin or item logo image (`<= 256x256`).
    ImageFile(String),
    /// Use a built-in lightweight vector glyph or Unicode symbol.
    Symbol(String),
    /// Short monochrome monogram (1-2 chars) rendered inside a rounded pill.
    Monogram(String),
}

impl Default for IconSpec {
    fn default() -> Self {
        Self::Monogram("T".to_string())
    }
}

/// Snapshot of the latest clipboard item passed as optional search context.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipboardSnapshot {
    /// Captured plain-text clipboard snippet.
    pub text: String,
    /// Unix timestamp (seconds) when the clipboard entry was captured.
    pub captured_at_unix: i64,
}

/// Rich pasted attachment ("Super Match" capsule) pinned into the search bar via Ctrl+V.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AttachedContext {
    /// An image pasted or captured into the search bar.
    Image {
        /// Temporary or source image path on disk.
        path: String,
        /// Image width in pixels.
        width: u32,
        /// Image height in pixels.
        height: u32,
    },
    /// One or more files pasted or dragged into the search bar.
    Files {
        /// Absolute local file or folder paths.
        paths: Vec<String>,
    },
}

/// Query passed to both built-in providers and external plugins.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryContext {
    /// Exact raw user input string.
    pub raw: String,
    /// Trimmed user input string.
    pub trimmed: String,
    /// Matched trigger keyword (if invoked via keyword routing).
    #[serde(default)]
    pub keyword: Option<String>,
    /// Remaining argument text after the trigger keyword.
    #[serde(default)]
    pub args: String,
    /// Monotonic query generation for cooperative cancellation.
    #[serde(default)]
    pub generation: u64,
    /// Maximum number of items expected from this provider.
    #[serde(default = "default_limit")]
    pub limit: usize,
    /// Optional latest clipboard snippet for context-aware matching.
    #[serde(default)]
    pub clipboard: Option<ClipboardSnapshot>,
    /// Optional pasted image or file capsule attached directly into the search bar.
    #[serde(default)]
    pub attached: Option<AttachedContext>,
    /// Active group filter chip (`All`, `App`, `Folder`, `Pdf`, `Excel`, `Word`, `Ppt`, ...).
    #[serde(default)]
    pub filter: SearchFilter,
    /// Protocol v2: user-configured setting values for the target plugin (populated by `PluginHost`).
    #[serde(default)]
    pub plugin_settings: BTreeMap<String, Value>,
    /// Protocol v3: decrypted secrets declared by this plugin (OS Keychain / DPAPI).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_secrets: BTreeMap<String, String>,
}

fn default_limit() -> usize {
    20
}

impl QueryContext {
    /// Creates a new [`QueryContext`] with trimmed input and default empty metadata.
    pub fn new(raw: impl Into<String>, generation: u64, limit: usize) -> Self {
        let raw = raw.into();
        let trimmed = raw.trim().to_string();
        Self {
            raw,
            trimmed: trimmed.clone(),
            keyword: None,
            args: trimmed,
            generation,
            limit,
            clipboard: None,
            attached: None,
            filter: SearchFilter::All,
            plugin_settings: BTreeMap::new(),
            plugin_secrets: BTreeMap::new(),
        }
    }

    /// Reads a decrypted Protocol v3 secret injected for the given setting `key`.
    pub fn secret(&self, key: &str) -> Option<&str> {
        self.plugin_secrets.get(key).map(String::as_str)
    }

    /// Sets the matched trigger `keyword` and remaining `args` text.
    pub fn with_keyword(mut self, keyword: impl Into<String>, args: impl Into<String>) -> Self {
        self.keyword = Some(keyword.into());
        self.args = args.into();
        self
    }

    /// Sets the active [`SearchFilter`] chip for this query.
    pub fn with_filter(mut self, filter: SearchFilter) -> Self {
        self.filter = filter;
        self
    }
}

/// A single item displayed in Tomoyo's result list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResultItem {
    /// Stable identifier used for Frecency ranking and plugin execution routing.
    pub id: String,
    /// Provider or plugin ID that produced this item.
    pub provider_id: String,
    /// Primary title line.
    pub title: String,
    /// Secondary subtitle line (path, explanation, preview snippet).
    #[serde(default)]
    pub subtitle: String,
    /// Logical category pill.
    pub category: ResultCategory,
    /// Relevance score (higher ranks first; typical range 0..=10000).
    #[serde(default)]
    pub score: i64,
    /// Icon specification.
    #[serde(default)]
    pub icon: IconSpec,
    /// Optional right-side metadata pill (e.g., file size "2.4 MB" or "HEX").
    #[serde(default)]
    pub badge: Option<String>,
    /// Text copied when user hits Ctrl+C on this result.
    #[serde(default)]
    pub copy_text: Option<String>,
    /// Ordered list of actions; `actions[0]` is executed on Enter, rest via Tab action menu.
    #[serde(default)]
    pub actions: Vec<ActionSpec>,
    /// Optional declarative preview card (SDUI foundation).
    #[serde(default)]
    pub preview: Option<PreviewSpec>,
}

/// Declarative Server-Driven UI (SDUI) preview card rendered natively without WebView.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PreviewSpec {
    /// Simple titled plain-text preview panel.
    Text {
        /// Card header title.
        title: String,
        /// Body text displayed below the header.
        body: String,
    },
    /// Structured two-column key/value preview table.
    KeyValue {
        /// Card header title.
        title: String,
        /// Ordered `(label, value)` pairs.
        entries: Vec<(String, String)>,
    },
    /// Declarative native Rich Card (title + subtitle + pill badges + key/value rows + body).
    RichCard {
        /// Primary card heading.
        title: String,
        /// Secondary heading beneath `title`.
        #[serde(default)]
        subtitle: String,
        /// Short pill badges displayed beside or below the header.
        #[serde(default)]
        badges: Vec<String>,
        /// Ordered `(label, value)` metadata rows.
        #[serde(default)]
        rows: Vec<(String, String)>,
        /// Optional free-form body paragraph.
        #[serde(default)]
        body: String,
    },
    /// Lazy bounded disk preview (max 8 KB text or binary metadata summary).
    FilePreview {
        /// Local file path to inspect lazily.
        path: String,
    },
    /// Lazy bounded scaled thumbnail decoded on demand and dropped on hibernate.
    ImagePreview {
        /// Local image file path.
        path: String,
        /// Source image width in pixels.
        width: u32,
        /// Source image height in pixels.
        height: u32,
    },
}

/// Declarative plugin execution response.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExecuteResponse {
    /// Whether Tomoyo should hide after executing this action (defaults to true).
    #[serde(default = "default_true")]
    pub hide_window: bool,
    /// Protocol v3: if true (with `hide_window: false`), re-runs the current launcher query immediately.
    #[serde(default)]
    pub refresh_query: bool,
    /// Optional status/toast message displayed in the footer.
    #[serde(default)]
    pub toast: Option<String>,
    /// Optional text to write to the system clipboard.
    #[serde(default)]
    pub copy_text: Option<String>,
    /// Optional URL to open via the OS default browser.
    #[serde(default)]
    pub open_url: Option<String>,
    /// Optional replacement query to fill into the search bar (keeps launcher open).
    #[serde(default)]
    pub fill_query: Option<String>,
    /// Protocol v3: directly open this plugin's WebView / Hybrid UI without opening the search box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_webview: Option<OpenWebViewRequest>,
    /// Optional replacement declarative view (SDUI v1).
    #[serde(default)]
    pub view: Option<ViewModel>,
}

fn default_true() -> bool {
    true
}

/// Minimal Server-Driven UI view model for plugins that return rich detail or list transitions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ViewModel {
    /// Replace the launcher list with a new set of [`ResultItem`] rows.
    List {
        /// Items to render in the replacement list view.
        items: Vec<ResultItem>,
    },
    /// Display a simple titled text detail view inside the launcher.
    Detail {
        /// Detail view heading.
        title: String,
        /// Detail view text body.
        body: String,
    },
}
