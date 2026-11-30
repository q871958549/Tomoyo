//! Typography & result-row density settings for native Win32/Cairo search rendering.

use serde::{Deserialize, Serialize};

fn default_title_weight() -> u16 {
    500
}
fn default_subtitle_weight() -> u16 {
    400
}
fn default_title_size() -> u8 {
    16
}
pub(crate) fn default_filter_layout() -> String {
    "wrap".into()
}

/// Configurable typography tokens for search results and input box.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TypographyConfig {
    /// Custom font family name (`""` = native OS UI stack, e.g. `sans-serif` on Linux or `Microsoft YaHei UI` on Windows).
    #[serde(default)]
    pub font_family: String,
    /// Search result title weight: `300` (Light), `400` (Regular), `500` (Medium), `600` (SemiBold), `700` (Bold).
    #[serde(default = "default_title_weight")]
    pub title_weight: u16,
    /// Search result subtitle/metadata weight: `300` (Light), `400` (Regular), `500` (Medium), `600` (SemiBold).
    #[serde(default = "default_subtitle_weight")]
    pub subtitle_weight: u16,
    /// Result title size in DIPs (`14..=18`, default `16`). Subtitle scales proportionally (`-3 DIP`).
    #[serde(default = "default_title_size")]
    pub title_size: u8,
}

impl Default for TypographyConfig {
    fn default() -> Self {
        Self {
            font_family: String::new(),
            title_weight: default_title_weight(),
            subtitle_weight: default_subtitle_weight(),
            title_size: default_title_size(),
        }
    }
}

impl TypographyConfig {
    /// Effective subtitle size in DIPs maintaining crisp hierarchy against `title_size`.
    pub fn subtitle_size_dip(&self) -> f32 {
        (self.title_size.clamp(14, 18) as f32 - 3.0).clamp(11.0, 15.0)
    }

    /// Adaptive search result row height in DIPs so larger title sizes breathe comfortably.
    pub fn row_height_dip(&self) -> i32 {
        match self.title_size.clamp(14, 18) {
            17 | 18 => 58,
            _ => 54,
        }
    }
}

/// Curated cross-platform font preset pairing Latin, CJK, and crisp screen metrics.
#[derive(Debug, Clone, Copy)]
pub struct FontPreset {
    pub id: &'static str,
    pub name_zh: &'static str,
    pub name_en: &'static str,
    pub desc_zh: &'static str,
    pub desc_en: &'static str,
    pub family: &'static str,
    pub legacy_family: &'static str,
}

/// Built-in one-click typography presets surfaced in `:font` and Settings UI.
pub const BUILTIN_FONT_PRESETS: &[FontPreset] = &[
    FontPreset {
        id: "native",
        name_zh: "系统原生",
        name_en: "Native OS",
        desc_zh: "跟随系统桌面默认字体栈 (Inter + 思源黑体 / 微软雅黑)",
        desc_en: "Follow host OS UI font stack",
        family: "",
        legacy_family: "",
    },
    FontPreset {
        id: "modern",
        name_zh: "极简现代",
        name_en: "Minimal Modern",
        desc_zh: "Geist / 鸿蒙黑体 / 思源黑体 SC · 通透现代黑体栈（未装三方字体时自动落到思源黑体/等线）",
        desc_en: "Geist / HarmonyOS / Noto Sans SC · Clean modern sans stack",
        family: "Geist, HarmonyOS Sans SC, Noto Sans SC, Noto Sans CJK SC, PingFang SC, 等线, DengXian",
        legacy_family: "Geist, HarmonyOS Sans SC",
    },
    FontPreset {
        id: "geek",
        name_zh: "极客清晰",
        name_en: "Crisp Geek",
        desc_zh: "IBM Plex / 更纱黑体 / Cascadia Code · 屏幕锐利编程风",
        desc_en: "IBM Plex / Sarasa / Cascadia Code · Crisp coding aesthetic",
        family: "IBM Plex Sans, Sarasa UI SC, Maple Mono NF CN, Cascadia Code, Consolas",
        legacy_family: "IBM Plex Sans, Sarasa UI SC",
    },
    FontPreset {
        id: "tech",
        name_zh: "干练轻盈",
        name_en: "Clean Sans",
        desc_zh: "Plus Jakarta / MiSans / 等线 / 正黑 · 几何利落轻盈排版",
        desc_en: "Plus Jakarta / MiSans / DengXian / Bahnschrift · Light geometric sans",
        family: "Plus Jakarta Sans, MiSans, 等线, DengXian, Microsoft JhengHei UI, Bahnschrift",
        legacy_family: "Plus Jakarta Sans, MiSans",
    },
    FontPreset {
        id: "wenkai",
        name_zh: "温润书卷",
        name_en: "Editorial Kai",
        desc_zh: "霞鹜文楷 / 楷体 / 仿宋 · 温润书卷阅读感",
        desc_en: "LXGW WenKai / KaiTi / FangSong · Warm editorial serif-kai",
        family: "LXGW WenKai Screen, LXGW WenKai, 楷体, KaiTi, 仿宋, FangSong, Noto Serif CJK SC",
        legacy_family: "LXGW WenKai Screen",
    },
];

/// Formats a comma-separated font stack into a safe CSS `font-family` list with `fallback`.
pub fn format_css_font_stack(family: &str, fallback: &str) -> String {
    let parts: Vec<String> = family
        .split(',')
        .filter_map(|seg| {
            let clean: String = seg
                .trim()
                .chars()
                .filter(|&c| !c.is_control() && !matches!(c, '"' | '\'' | '\\' | ';' | '{' | '}'))
                .collect();
            (!clean.is_empty()).then(|| format!("\"{clean}\""))
        })
        .collect();
    if parts.is_empty() {
        fallback.to_string()
    } else {
        format!("{}, {fallback}", parts.join(", "))
    }
}

fn is_cjk_capable_face(name: &str) -> bool {
    if !name.is_ascii() {
        return true;
    }
    let low = name.to_ascii_lowercase();
    [
        "sc", "tc", "cjk", "wenkai", "harmonyos", "sarasa", "misans", "oppo", "pingfang",
        "yahei", "jhenghei", "dengxian", "kaiti", "fangsong", "simhei", "simsun", "source han",
        "noto serif", "maple mono nf cn",
    ]
    .iter()
    .any(|kw| low.contains(kw))
}

/// Resolves the best single GDI face name from a comma-separated stack against OS-installed fonts.
///
/// Prefers the first installed CJK-capable candidate so Chinese text also changes cleanly rather
/// than silently falling back via Windows GDI Font Linking to `Microsoft YaHei UI`.
pub fn resolve_gdi_face_from_installed(family_stack: &str, installed: &[String]) -> Option<String> {
    let mut matched: Vec<&str> = Vec::new();
    for raw in family_stack.split(',') {
        let cand = raw.trim();
        if cand.is_empty() {
            continue;
        }
        if let Some(exact) = installed.iter().find(|f| f.trim().eq_ignore_ascii_case(cand)) {
            matched.push(exact.as_str());
        }
    }
    matched
        .iter()
        .copied()
        .find(|f| is_cjk_capable_face(f))
        .or_else(|| matched.first().copied())
        .map(str::to_string)
}

/// Resolves a Windows GDI named sub-weight face (e.g. `Noto Sans SC Medium` or `等线 Light`)
/// paired with `FW_NORMAL (400)` so GDI uses native strokes instead of collapsing `500 -> 400`
/// or faux-bolding sub-weight faces.
pub fn resolve_gdi_subweight_face(
    base_face: &str,
    requested_weight: u16,
    installed: &[String],
) -> (String, i32) {
    let base = base_face.trim();
    let suffixes: &[&str] = match requested_weight {
        0..=349 => &["Light", "SemiLight", "DemiLight"],
        450..=549 => &["Medium"],
        550..=649 => &["SemiBold", "Semibold"],
        _ => &[],
    };
    for suffix in suffixes {
        let candidate = format!("{base} {suffix}");
        if let Some(exact) = installed.iter().find(|f| f.trim().eq_ignore_ascii_case(&candidate)) {
            return (exact.trim().to_string(), 400);
        }
    }
    (base.to_string(), requested_weight as i32)
}

/// Extracts the primary single face name for Win32 `CreateFontW` when a stack string is configured.
pub fn primary_gdi_face(family: &str) -> &str {
    family
        .split(',')
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("")
}

/// Snaps a numeric CSS/GDI weight to `[300, 400, 500, 600, 700]` within `[min_w, max_w]`.
pub fn quantize_font_weight(w: u16, min_w: u16, max_w: u16) -> u16 {
    let clamped = w.clamp(min_w, max_w);
    match clamped {
        0..=349 => 300,
        350..=449 => 400,
        450..=549 => 500,
        550..=649 => 600,
        _ => 700,
    }
    .clamp(min_w, max_w)
}

/// Normalizes user-supplied typography fields and rejects control characters or vertical `@` faces.
pub fn sanitize_typography(t: &mut TypographyConfig) {
    let cleaned: String = t
        .font_family
        .trim()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '"' | '\'' | ';' | '{' | '}' | '\\'))
        .take(160)
        .collect();
    if cleaned.is_empty()
        || cleaned.starts_with('@')
        || cleaned.eq_ignore_ascii_case("auto")
        || cleaned.eq_ignore_ascii_case("default")
    {
        t.font_family.clear();
    } else {
        t.font_family = cleaned;
    }

    t.title_weight = quantize_font_weight(if t.title_weight == 0 { 500 } else { t.title_weight }, 300, 700);
    t.subtitle_weight =
        quantize_font_weight(if t.subtitle_weight == 0 { 400 } else { t.subtitle_weight }, 300, 600);
    t.title_size = if t.title_size == 0 {
        16
    } else {
        t.title_size.clamp(14, 18)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_typography_weights_and_bounds() {
        let mut t = TypographyConfig {
            font_family: "@MS Gothic".into(),
            title_weight: 640,
            subtitle_weight: 999,
            title_size: 42,
        };
        sanitize_typography(&mut t);
        assert!(t.font_family.is_empty());
        assert_eq!(t.title_weight, 600);
        assert_eq!(t.subtitle_weight, 600);
        assert_eq!(t.title_size, 18);
        assert_eq!(t.row_height_dip(), 58);

        let mut custom = TypographyConfig {
            font_family: "  Plus Jakarta Sans, MiSans  ".into(),
            title_weight: 700,
            subtitle_weight: 300,
            title_size: 14,
        };
        sanitize_typography(&mut custom);
        assert_eq!(custom.font_family, "Plus Jakarta Sans, MiSans");
        assert_eq!(custom.subtitle_size_dip(), 11.0);
        assert_eq!(custom.row_height_dip(), 54);
        assert_eq!(
            format_css_font_stack(&custom.font_family, "sans-serif"),
            "\"Plus Jakarta Sans\", \"MiSans\", sans-serif"
        );
        assert_eq!(primary_gdi_face(&custom.font_family), "Plus Jakarta Sans");

        let win_installed: Vec<String> = ["Microsoft YaHei UI", "Noto Sans SC", "等线", "楷体", "Cascadia Code", "Bahnschrift"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[1].family, &win_installed).as_deref(), Some("Noto Sans SC"));
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[2].family, &win_installed).as_deref(), Some("Cascadia Code"));
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[3].family, &win_installed).as_deref(), Some("等线"));
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[4].family, &win_installed).as_deref(), Some("楷体"));
        let latin_and_cjk: Vec<String> = ["Geist", "HarmonyOS Sans SC"].into_iter().map(String::from).collect();
        assert_eq!(resolve_gdi_face_from_installed("Geist, HarmonyOS Sans SC", &latin_and_cjk).as_deref(), Some("HarmonyOS Sans SC"));
        assert_eq!(resolve_gdi_face_from_installed("MissingFontA, MissingFontB", &win_installed), None);

        let subweight_installed: Vec<String> = [
            "Microsoft YaHei UI", "Noto Sans SC", "Noto Sans SC Light", "Noto Sans SC Medium",
            "等线", "等线 Light", "Segoe UI", "Segoe UI Semibold",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert_eq!(resolve_gdi_subweight_face("Noto Sans SC", 500, &subweight_installed), ("Noto Sans SC Medium".into(), 400));
        assert_eq!(resolve_gdi_subweight_face("Noto Sans SC", 300, &subweight_installed), ("Noto Sans SC Light".into(), 400));
        assert_eq!(resolve_gdi_subweight_face("Noto Sans SC", 600, &subweight_installed), ("Noto Sans SC".into(), 600));
        assert_eq!(resolve_gdi_subweight_face("等线", 300, &subweight_installed), ("等线 Light".into(), 400));
        assert_eq!(resolve_gdi_subweight_face("Segoe UI", 600, &subweight_installed), ("Segoe UI Semibold".into(), 400));
        assert_eq!(resolve_gdi_subweight_face("Microsoft YaHei UI", 500, &subweight_installed), ("Microsoft YaHei UI".into(), 500));
    }
}
