//! Pure-Rust SDF + ClearType GDI painter and hit-tester for the Quick Add/Edit Filter modal.

#[path = "filter_dialog_paint.rs"]
mod paint;

use crate::renderer::{resolve_face_and_weight, DibSurface, FontKey, FontPack, ThemePalette};
use tomoyo_core::{Lang, TypographyConfig};
use windows::Win32::Graphics::Gdi::HDC;

pub(super) const DLG_W_DIP: f32 = 432.0;
pub(super) const DLG_H_DIP: f32 = 424.0;
pub(super) const HEADER_H_DIP: f32 = 56.0;
pub(super) const FOOTER_Y_DIP: f32 = 370.0;

pub(super) const FIELD_RECTS: [(f32, f32, f32, f32); 3] = [
    (22.0, 90.0, 410.0, 124.0),
    (22.0, 152.0, 410.0, 186.0),
    (22.0, 246.0, 410.0, 280.0),
];
const PREVIEW_BOX: (f32, f32, f32, f32) = (22.0, 324.0, 410.0, 356.0);
const CLOSE_BTN: (f32, f32, f32, f32) = (384.0, 15.0, 410.0, 41.0);
const CANCEL_BTN: (f32, f32, f32, f32) = (228.0, 382.0, 300.0, 412.0);
const SAVE_BTN: (f32, f32, f32, f32) = (308.0, 382.0, 410.0, 412.0);

pub(super) const PRESETS: [(&str, &str, &str); 4] = [
    ("代码", "Code", "rs, ts, tsx, js, py, go, c, cpp, h, toml, json"),
    ("视频", "Video", "mp4, mkv, mov, avi, webm, flv"),
    ("音频", "Audio", "mp3, flac, wav, m4a, ogg, aac"),
    ("设计", "Design", "psd, fig, ai, sketch, xd, svg"),
];

pub(super) const COND_CHIPS: [(&str, &str, &str); 5] = [
    ("今日修改", "Today", "dm:today"),
    ("近7天", "7 Days", "dm:last7days"),
    ("大文件", ">50MB", "size:>50mb"),
    ("仅文件夹", "Folders", "folder:"),
    ("下载目录", "Downloads", "path:Downloads"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DlgHit {
    Close,
    Preset(usize),
    CondChip(usize),
    Cancel,
    Save,
}

fn preset_rect(idx: usize) -> (f32, f32, f32, f32) {
    let x0 = 80.0 + (idx as f32) * 56.0;
    (x0, 194.0, x0 + 50.0, 216.0)
}

fn cond_chip_rect(idx: usize) -> (f32, f32, f32, f32) {
    const WIDTHS: [f32; 5] = [72.0, 62.0, 68.0, 74.0, 76.0];
    let mut x0 = 22.0;
    for w in WIDTHS.iter().take(idx) {
        x0 += w + 9.0;
    }
    (x0, 288.0, x0 + WIDTHS[idx], 311.0)
}

fn contains(r: (f32, f32, f32, f32), x: f32, y: f32) -> bool {
    (r.0..=r.2).contains(&x) && (r.1..=r.3).contains(&y)
}

pub(super) fn hit_test_dlg(x_dip: f32, y_dip: f32) -> Option<DlgHit> {
    if contains(CLOSE_BTN, x_dip, y_dip) {
        return Some(DlgHit::Close);
    }
    if contains(CANCEL_BTN, x_dip, y_dip) {
        return Some(DlgHit::Cancel);
    }
    if contains(SAVE_BTN, x_dip, y_dip) {
        return Some(DlgHit::Save);
    }
    for i in 0..PRESETS.len() {
        if contains(preset_rect(i), x_dip, y_dip) {
            return Some(DlgHit::Preset(i));
        }
    }
    for i in 0..COND_CHIPS.len() {
        if contains(cond_chip_rect(i), x_dip, y_dip) {
            return Some(DlgHit::CondChip(i));
        }
    }
    None
}

pub(super) fn expr_has_token(expr: &str, token: &str) -> bool {
    expr.split_whitespace().any(|t| t.eq_ignore_ascii_case(token))
}

pub(super) fn toggle_expr_token(expr: &str, token: &str) -> String {
    let mut kept: Vec<&str> = expr.split_whitespace().collect();
    if let Some(pos) = kept.iter().position(|t| t.eq_ignore_ascii_case(token)) {
        kept.remove(pos);
    } else {
        kept.push(token);
    }
    kept.join(" ")
}

fn describe_expr_token(tok: &str, zh: bool) -> String {
    let low = tok.to_ascii_lowercase();
    match low.as_str() {
        "dm:today" => return if zh { "今日修改" } else { "Modified today" }.into(),
        "dm:yesterday" => return if zh { "昨日修改" } else { "Modified yesterday" }.into(),
        "dm:last7days" => return if zh { "近 7 天修改" } else { "Last 7 days" }.into(),
        "dm:thisweek" => return if zh { "本周修改" } else { "This week" }.into(),
        "dm:thismonth" => return if zh { "本月修改" } else { "This month" }.into(),
        "folder:" => return if zh { "仅文件夹" } else { "Folders only" }.into(),
        "path:downloads" => return if zh { "限定下载目录" } else { "In Downloads" }.into(),
        "path:desktop" => return if zh { "限定桌面" } else { "In Desktop" }.into(),
        "path:documents" => return if zh { "限定文档目录" } else { "In Documents" }.into(),
        _ => {}
    }
    if let Some(sz) = low.strip_prefix("size:") {
        return if zh { format!("体积 {sz}") } else { format!("Size {sz}") };
    }
    if let Some(ext) = low.strip_prefix("ext:") {
        return if zh { format!("扩展名 {ext}") } else { format!("Ext {ext}") };
    }
    tok.to_string()
}

pub(super) fn format_rule_preview(exts: &[String], expr: &str, lang: Lang) -> String {
    let zh = lang == Lang::Zh;
    let mut parts: Vec<String> = Vec::new();
    if !exts.is_empty() {
        let shown: Vec<&str> = exts.iter().take(4).map(|s| s.as_str()).collect();
        let mut s = shown.join(" / ");
        if exts.len() > 4 {
            s.push_str(if zh { " 等" } else { "…" });
        }
        parts.push(if zh { format!("扩展名 {s}") } else { format!("Ext {s}") });
    }
    for tok in expr.split_whitespace() {
        parts.push(describe_expr_token(tok, zh));
    }
    if parts.is_empty() {
        return if zh {
            "生效规则：填写扩展名或点选上方条件即可即时预览"
        } else {
            "Active rule: enter extensions or click chips above"
        }
        .into();
    }
    if zh {
        format!("生效规则：{}", parts.join(" · "))
    } else {
        format!("Active rule: {}", parts.join(" · "))
    }
}

pub(super) struct DlgRenderParams<'a> {
    pub pal: ThemePalette,
    pub lang: Lang,
    pub typo: &'a TypographyConfig,
    pub font_regular: &'static str,
    pub font_medium: &'static str,
    pub is_edit: bool,
    pub scale: f32,
    pub focused: Option<u8>,
    pub hovered: Option<DlgHit>,
    pub has_rule: bool,
    pub live_expr: &'a str,
    pub preview: &'a str,
    pub error: Option<&'a str>,
}

pub(super) struct DlgGfx {
    surface: Option<DibSurface>,
    fonts: Option<FontPack>,
}

impl DlgGfx {
    pub fn new() -> Self {
        Self { surface: None, fonts: None }
    }

    pub fn edit_font_face<'a>(
        &self,
        typo: &'a TypographyConfig,
        font_regular: &'a str,
        font_medium: &'a str,
    ) -> std::borrow::Cow<'a, str> {
        resolve_face_and_weight(&typo.font_family, 400, font_regular, font_medium).0
    }

    pub fn paint(&mut self, screen_dc: HDC, w: i32, h: i32, p: &DlgRenderParams<'_>) {
        if w <= 0 || h <= 0 {
            return;
        }
        let scale = p.scale.max(1.0);
        let want_key = FontKey::from_config(scale, p.typo);
        if self.fonts.as_ref().map(|f| &f.key) != Some(&want_key) {
            self.fonts = Some(FontPack::create(scale, p.font_regular, p.font_medium, p.typo));
        }
        if self.surface.as_ref().map(|s| (s.width, s.height)) != Some((w, h)) {
            self.surface = DibSurface::create(screen_dc, w, h);
        }
        let (Some(surf), Some(fonts)) = (self.surface.as_mut(), self.fonts.as_ref()) else {
            return;
        };
        paint::paint_dialog_surface(screen_dc, surf, fonts, w, h, p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_condition_tokens_cleanly() {
        assert_eq!(toggle_expr_token("", "dm:today"), "dm:today");
        assert_eq!(toggle_expr_token("dm:today", "size:>50mb"), "dm:today size:>50mb");
        assert_eq!(toggle_expr_token("dm:today size:>50mb", "DM:TODAY"), "size:>50mb");
        assert!(expr_has_token("size:>50mb dm:last7days", "dm:last7days"));
    }

    #[test]
    fn formats_human_readable_rule_preview() {
        let exts = vec!["rs".into(), "ts".into(), "py".into()];
        let zh = format_rule_preview(&exts, "dm:today size:>50mb", Lang::Zh);
        assert!(zh.contains("rs / ts / py") && zh.contains("今日修改") && zh.contains(">50mb"));
        let empty = format_rule_preview(&[], "", Lang::En);
        assert!(empty.contains("Active rule"));
    }
}
