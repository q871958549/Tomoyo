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
    pub title_weight: u16,
    pub subtitle_weight: u16,
}

/// Built-in one-click typography presets surfaced in `:font` and Settings UI.
/// Uses strict CJK-capable screen families only (never thin DengXian, print KaiTi/FangSong, or Latin-only mono fallbacks).
pub const BUILTIN_FONT_PRESETS: &[FontPreset] = &[
    FontPreset {
        id: "native",
        name_zh: "系统原生",
        name_en: "Native OS",
        desc_zh: "跟随系统默认屏显 UI 字体（Windows 微软雅黑 UI）",
        desc_en: "Follow host OS UI font stack",
        family: "",
        legacy_family: "",
        title_weight: 500,
        subtitle_weight: 400,
    },
    FontPreset {
        id: "modern",
        name_zh: "极简现代",
        name_en: "Minimal Modern",
        desc_zh: "思源黑体 / 鸿蒙黑体 / MiSans · 全字重现代无衬线",
        desc_en: "Noto Sans SC / HarmonyOS Sans SC / MiSans · Full-weight modern sans",
        family: "HarmonyOS Sans SC, Noto Sans SC, Noto Sans CJK SC, Source Han Sans SC, MiSans, PingFang SC",
        legacy_family: "Geist, HarmonyOS Sans SC, Noto Sans SC, Noto Sans CJK SC, PingFang SC, 等线, DengXian",
        title_weight: 500,
        subtitle_weight: 400,
    },
    FontPreset {
        id: "tech",
        name_zh: "雅致正黑",
        name_en: "Clean Hei",
        desc_zh: "微软正黑 UI / MiSans / OPPO Sans · 饱满柔和屏显黑体",
        desc_en: "Microsoft JhengHei UI / MiSans / OPPO Sans · Balanced screen sans",
        family: "MiSans, OPPO Sans, Microsoft JhengHei UI, 微軟正黑體",
        legacy_family: "Plus Jakarta Sans, MiSans, 等线, DengXian, Microsoft JhengHei UI, Bahnschrift",
        title_weight: 600,
        subtitle_weight: 400,
    },
    FontPreset {
        id: "geek",
        name_zh: "极客等宽",
        name_en: "Crisp Geek",
        desc_zh: "更纱黑体 / Maple Mono / 霞鹜等宽 · 中英同重编程屏显",
        desc_en: "Sarasa / Maple Mono / LXGW WenKai Mono · CJK+Latin coding screen font",
        family: "Sarasa UI SC, Sarasa Gothic SC, Maple Mono NF CN, LXGW WenKai Mono Screen, Sarasa Term SC",
        legacy_family: "IBM Plex Sans, Sarasa UI SC, Maple Mono NF CN, Cascadia Code, Consolas",
        title_weight: 500,
        subtitle_weight: 400,
    },
    FontPreset {
        id: "wenkai",
        name_zh: "温润文楷",
        name_en: "Editorial Kai",
        desc_zh: "霞鹜文楷屏显版 · 温润阅读风（需安装，不降级至楷体）",
        desc_en: "LXGW WenKai Screen · Warm editorial screen kai (requires install)",
        family: "LXGW WenKai Screen, LXGW WenKai GB Screen, LXGW WenKai",
        legacy_family: "LXGW WenKai Screen, LXGW WenKai, 楷体, KaiTi, 仿宋, FangSong, Noto Serif CJK SC",
        title_weight: 500,
        subtitle_weight: 400,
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
    let has_cjk_tag = low
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|tok| matches!(tok, "sc" | "tc" | "cjk" | "gb"));
    has_cjk_tag
        || [
            "wenkai", "harmonyos", "sarasa", "misans", "oppo", "pingfang", "yahei", "jhenghei",
            "dengxian", "kaiti", "fangsong", "simhei", "simsun", "source han", "noto serif",
            "maple mono nf cn",
        ]
        .iter()
        .any(|kw| low.contains(kw))
}

/// Resolves the best single GDI face name from a comma-separated stack against OS-installed fonts.
///
/// Prefers the first installed CJK-capable candidate so Chinese text also changes cleanly rather
/// than silently falling back via Windows GDI Font Linking to `Microsoft YaHei UI`.
pub fn resolve_gdi_face_from_installed(family_stack: &str, installed: &[String]) -> Option<String> {
    let is_stack = family_stack.contains(',');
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
    let cjk = matched.iter().copied().find(|f| is_cjk_capable_face(f));
    if is_stack {
        cjk.map(str::to_string)
    } else {
        cjk.or_else(|| matched.first().copied()).map(str::to_string)
    }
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
        let migrated = BUILTIN_FONT_PRESETS.iter().find(|p| {
            !p.legacy_family.is_empty()
                && (cleaned.eq_ignore_ascii_case(p.legacy_family)
                    || matches!(
                        (p.id, cleaned.as_str()),
                        ("modern", "Geist, HarmonyOS Sans SC")
                            | ("geek", "IBM Plex Sans, Sarasa UI SC")
                            | ("geek", "Sarasa UI SC, Sarasa Gothic SC, Maple Mono NF CN, Sarasa Term SC")
                            | ("tech", "Plus Jakarta Sans, MiSans")
                            | ("wenkai", "LXGW WenKai Screen")
                    ))
        });
        if let Some(p) = migrated {
            t.font_family = p.family.to_string();
            t.title_weight = p.title_weight;
            t.subtitle_weight = p.subtitle_weight;
        } else {
            t.font_family = cleaned;
        }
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
            font_family: "  Inter, PingFang SC  ".into(),
            title_weight: 700,
            subtitle_weight: 300,
            title_size: 14,
        };
        sanitize_typography(&mut custom);
        assert_eq!(custom.font_family, "Inter, PingFang SC");
        assert_eq!(custom.subtitle_size_dip(), 11.0);
        assert_eq!(custom.row_height_dip(), 54);
        assert_eq!(
            format_css_font_stack(&custom.font_family, "sans-serif"),
            "\"Inter\", \"PingFang SC\", sans-serif"
        );
        assert_eq!(primary_gdi_face(&custom.font_family), "Inter");

        let mut legacy = TypographyConfig {
            font_family: "LXGW WenKai Screen, LXGW WenKai, 楷体, KaiTi, 仿宋, FangSong, Noto Serif CJK SC".into(),
            ..Default::default()
        };
        sanitize_typography(&mut legacy);
        assert_eq!(legacy.font_family, BUILTIN_FONT_PRESETS[4].family);

        let win_installed: Vec<String> = ["Microsoft YaHei UI", "Noto Sans SC", "Microsoft JhengHei UI", "Cascadia Code", "等线", "楷体"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[1].family, &win_installed).as_deref(), Some("Noto Sans SC"));
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[2].family, &win_installed).as_deref(), Some("Microsoft JhengHei UI"));
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[3].family, &win_installed), None);
        assert_eq!(resolve_gdi_face_from_installed(BUILTIN_FONT_PRESETS[4].family, &win_installed), None);
        assert_eq!(resolve_gdi_face_from_installed("Cascadia Code", &win_installed).as_deref(), Some("Cascadia Code"));
        assert_eq!(resolve_gdi_face_from_installed("Cascadia Code, Consolas", &win_installed), None);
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
