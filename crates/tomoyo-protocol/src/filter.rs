use serde::{Deserialize, Serialize};

/// Active result-type filter chip selected in the launcher bar or via `@tag` syntax.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchFilter {
    /// Show all matching results across apps, plugins, and files.
    #[default]
    All,
    /// Show installed applications only.
    App,
    /// Show plugin results and quick entries only.
    Plugin,
    /// Show directory entries only.
    Folder,
    /// Show PDF documents (`.pdf`).
    Pdf,
    /// Show spreadsheet documents (`.xls`, `.xlsx`, `.xlsm`, `.xlsb`, `.csv`).
    Excel,
    /// Show word-processing documents (`.doc`, `.docx`, `.rtf`, `.wps`).
    Word,
    /// Show presentation decks (`.ppt`, `.pptx`, `.ppsx`, `.dps`).
    Ppt,
    /// Show image files.
    Image,
    /// Show compressed archive files.
    Archive,
    /// User-defined extensible filter tab (index into `TomoyoConfig::custom_filters`).
    Custom(u8),
}

fn default_tab_enabled() -> bool {
    true
}

/// User-extensible search filter tab shown in the launcher filter bar & invocable via `@tag`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomFilterTab {
    /// Stable unique tab identifier (used in ordering keys as `custom:<id>`).
    pub id: String,
    /// Display label rendered on the filter chip.
    pub label: String,
    /// Optional inline `@tag` alias that activates this filter inside queries.
    #[serde(default)]
    pub tag: String,
    /// File extensions matched without leading dots (e.g. `["rs", "ts"]`).
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Optional raw Everything search expression overriding `extensions`.
    #[serde(default)]
    pub everything_expr: String,
    /// Whether this custom tab is active and shown in the filter bar.
    #[serde(default = "default_tab_enabled")]
    pub enabled: bool,
}

impl CustomFilterTab {
    /// Builds the Everything search expression for this tab (`everything_expr` or `ext:a;b;c`).
    pub fn effective_everything_expr(&self) -> Option<String> {
        let custom = self.everything_expr.trim();
        if !custom.is_empty() {
            return Some(custom.to_string());
        }
        if !self.extensions.is_empty() {
            return Some(format!("ext:{}", self.extensions.join(";")));
        }
        None
    }

    /// Returns `true` if `ext_lower` matches one of this tab's configured extensions.
    pub fn matches_extension(&self, ext_lower: &str) -> bool {
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(ext_lower))
    }

    /// Returns `true` if `token_lower` (e.g. `"@code"`) activates this custom tab.
    pub fn matches_inline_tag(&self, token_lower: &str) -> bool {
        let Some(bare) = token_lower.strip_prefix('@') else { return false; };
        let t = self.tag.trim().trim_start_matches('@');
        (!t.is_empty() && t.eq_ignore_ascii_case(bare))
            || self.id.eq_ignore_ascii_case(bare)
            || self.label.eq_ignore_ascii_case(bare)
    }
}

/// Resolved visible tab entry rendered in the launcher filter bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleFilterTab {
    /// Backing filter variant selected when clicking this tab.
    pub filter: SearchFilter,
    /// Localized display label rendered on the chip.
    pub label: String,
    /// File extensions associated with this tab (empty for non-extension filters).
    pub extensions: Vec<String>,
}

/// Builds the ordered list of visible filter chips (built-ins minus hidden + enabled custom tabs).
pub fn build_visible_filter_tabs(
    zh: bool,
    hidden_builtins: &[String],
    custom_tabs: &[CustomFilterTab],
) -> Vec<VisibleFilterTab> {
    build_visible_filter_tabs_ordered(zh, hidden_builtins, custom_tabs, &[])
}

/// Builds visible filter tabs honoring `order` (keyed by `SearchFilter::order_key`), keeping `All` pinned first.
pub fn build_visible_filter_tabs_ordered(
    zh: bool,
    hidden_builtins: &[String],
    custom_tabs: &[CustomFilterTab],
    order: &[String],
) -> Vec<VisibleFilterTab> {
    let mut out = Vec::with_capacity(SearchFilter::ALL.len() + custom_tabs.len());
    for &f in &SearchFilter::ALL {
        if f != SearchFilter::All
            && hidden_builtins.iter().any(|h| h.eq_ignore_ascii_case(f.id_key()))
        {
            continue;
        }
        out.push(VisibleFilterTab {
            filter: f,
            label: f.label(zh).to_string(),
            extensions: f.builtin_extensions().iter().map(|s| (*s).to_string()).collect(),
        });
    }
    for (idx, tab) in custom_tabs.iter().enumerate().take(32) {
        if tab.enabled && !tab.label.trim().is_empty() && tab.effective_everything_expr().is_some() {
            out.push(VisibleFilterTab {
                filter: SearchFilter::Custom(idx as u8),
                label: tab.label.trim().to_string(),
                extensions: tab.extensions.clone(),
            });
        }
    }
    if !order.is_empty() && out.len() > 2 {
        let find_pos = |key: &str| order.iter().position(|k| k.eq_ignore_ascii_case(key));
        let rank_of = |f: SearchFilter| -> (usize, usize) {
            let key = f.order_key(custom_tabs);
            if let Some(pos) = find_pos(&key) {
                return (pos, 0);
            }
            if let Some(ai) = SearchFilter::ALL.iter().position(|&b| b == f) {
                for aj in (1..ai).rev() {
                    if let Some(pos) = find_pos(SearchFilter::ALL[aj].id_key()) {
                        return (pos, ai);
                    }
                }
                return (usize::MAX, ai);
            }
            (usize::MAX, 0)
        };
        out[1..].sort_by_key(|t| rank_of(t.filter));
    }
    out
}

impl SearchFilter {
    /// Ordered list of all built-in filter tabs.
    pub const ALL: [SearchFilter; 10] = [
        Self::All,
        Self::App,
        Self::Plugin,
        Self::Folder,
        Self::Pdf,
        Self::Excel,
        Self::Word,
        Self::Ppt,
        Self::Image,
        Self::Archive,
    ];

    /// Stable lowercase configuration key for this filter variant.
    pub fn id_key(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::App => "app",
            Self::Plugin => "plugin",
            Self::Folder => "folder",
            Self::Pdf => "pdf",
            Self::Excel => "excel",
            Self::Word => "word",
            Self::Ppt => "ppt",
            Self::Image => "image",
            Self::Archive => "archive",
            Self::Custom(_) => "custom",
        }
    }

    /// Key used when persisting custom tab order (returns `custom:<id>` for custom tabs).
    pub fn order_key(self, custom_tabs: &[CustomFilterTab]) -> String {
        match self {
            Self::Custom(idx) => custom_tabs
                .get(idx as usize)
                .map(|t| format!("custom:{}", t.id.trim().to_ascii_lowercase()))
                .unwrap_or_else(|| format!("custom:{idx}")),
            _ => self.id_key().to_string(),
        }
    }

    /// Localized display label (`zh = true` for Chinese, `false` for English).
    pub fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::All, true) => "全部",
            (Self::All, false) => "All",
            (Self::App, true) => "应用",
            (Self::App, false) => "Apps",
            (Self::Plugin, true) => "插件",
            (Self::Plugin, false) => "Plugins",
            (Self::Folder, true) => "文件夹",
            (Self::Folder, false) => "Folders",
            (Self::Pdf, _) => "PDF",
            (Self::Excel, _) => "Excel",
            (Self::Word, _) => "Word",
            (Self::Ppt, _) => "PPT",
            (Self::Image, true) => "图片",
            (Self::Image, false) => "Images",
            (Self::Archive, true) => "压缩",
            (Self::Archive, false) => "Zip",
            (Self::Custom(_), true) => "自定义",
            (Self::Custom(_), false) => "Custom",
        }
    }

    /// Default lowercase file extensions matched by this built-in filter.
    pub fn builtin_extensions(self) -> &'static [&'static str] {
        match self {
            Self::Pdf => &["pdf"],
            Self::Excel => &["xls", "xlsx", "xlsm", "xlsb", "csv"],
            Self::Word => &["doc", "docx", "rtf", "wps"],
            Self::Ppt => &["ppt", "pptx", "ppsx", "dps"],
            Self::Image => &["png", "jpg", "jpeg", "webp", "bmp", "gif", "svg", "ico"],
            Self::Archive => &["zip", "7z", "rar", "tar", "gz", "xz"],
            _ => &[],
        }
    }

    /// Returns `true` when this filter restricts results to filesystem files or folders.
    pub fn is_file_only(self) -> bool {
        matches!(
            self,
            Self::Folder
                | Self::Pdf
                | Self::Excel
                | Self::Word
                | Self::Ppt
                | Self::Image
                | Self::Archive
                | Self::Custom(_)
        )
    }

    /// Everything search expression appended automatically when this built-in filter is active.
    pub fn everything_expr(self) -> Option<&'static str> {
        match self {
            Self::Folder => Some("folder:"),
            Self::Pdf => Some("ext:pdf"),
            Self::Excel => Some("ext:xlsx;xls;xlsm;xlsb;csv"),
            Self::Word => Some("ext:docx;doc;rtf;wps"),
            Self::Ppt => Some("ext:pptx;ppt;ppsx;dps"),
            Self::Image => Some("ext:png;jpg;jpeg;webp;gif;bmp;svg;ico"),
            Self::Archive => Some("ext:zip;7z;rar;tar;gz"),
            Self::All | Self::App | Self::Plugin | Self::Custom(_) => None,
        }
    }

    /// Steps forward or backward within the provided `visible` filter tab list.
    pub fn cycle_visible(self, visible: &[VisibleFilterTab], forward: bool) -> Self {
        if visible.is_empty() {
            return Self::All;
        }
        let idx = visible.iter().position(|t| t.filter == self).unwrap_or(0);
        let len = visible.len();
        let next = if forward { (idx + 1) % len } else { (idx + len - 1) % len };
        visible[next].filter
    }

    /// Steps forward or backward across [`SearchFilter::ALL`].
    pub fn cycle(self, forward: bool) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        let len = Self::ALL.len();
        let next = if forward { (idx + 1) % len } else { (idx + len - 1) % len };
        Self::ALL[next]
    }

    /// Returns the built-in filter at `idx` in [`SearchFilter::ALL`], if in bounds.
    pub fn from_index(idx: usize) -> Option<Self> {
        Self::ALL.get(idx).copied()
    }

    /// Parses a built-in inline `@tag` token (English or Chinese alias).
    pub fn parse_inline_tag(token: &str) -> Option<Self> {
        let t = token.trim().to_ascii_lowercase();
        let tag = t.strip_prefix('@')?;
        match tag {
            "all" | "全部" => Some(Self::All),
            "app" | "apps" | "应用" => Some(Self::App),
            "plugin" | "plugins" | "plug" | "插件" => Some(Self::Plugin),
            "dir" | "folder" | "folders" | "文件夹" => Some(Self::Folder),
            "pdf" => Some(Self::Pdf),
            "xls" | "xlsx" | "excel" | "表格" => Some(Self::Excel),
            "doc" | "docx" | "word" | "文档" => Some(Self::Word),
            "ppt" | "pptx" | "演示" => Some(Self::Ppt),
            "img" | "image" | "images" | "pic" | "图片" => Some(Self::Image),
            "zip" | "rar" | "7z" | "archive" | "压缩" => Some(Self::Archive),
            _ => None,
        }
    }

    /// Parses an inline `@tag` token against built-in aliases first, then enabled `custom` tabs.
    pub fn parse_inline_tag_with_custom(token: &str, custom: &[CustomFilterTab]) -> Option<Self> {
        if let Some(b) = Self::parse_inline_tag(token) {
            return Some(b);
        }
        let low = token.trim().to_ascii_lowercase();
        custom
            .iter()
            .enumerate()
            .take(16)
            .find(|(_, tab)| tab.enabled && tab.matches_inline_tag(&low))
            .map(|(i, _)| Self::Custom(i as u8))
    }
}

/// Maps a lowercase file extension to a compact 3-letter badge for icons/placeholders.
pub fn extension_short_tag(ext_lower: &str) -> &'static str {
    match ext_lower {
        "pdf" => "PDF",
        "xlsx" | "xls" | "xlsm" | "xlsb" | "csv" => "XLS",
        "docx" | "doc" | "rtf" | "wps" => "DOC",
        "pptx" | "ppt" | "ppsx" | "dps" => "PPT",
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" | "ico" => "IMG",
        "zip" | "7z" | "rar" | "tar" | "gz" => "ZIP",
        "exe" | "lnk" | "msi" | "bat" | "cmd" => "APP",
        _ => "FILE",
    }
}

#[cfg(test)]
#[path = "filter_tests.rs"]
mod tests;
