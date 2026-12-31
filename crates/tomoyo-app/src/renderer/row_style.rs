//! Four-class visual grammar (Market / Plugin / Folder / File) and micro-section slot layout
//! shared symmetrically between Windows SDF+GDI and Linux Cairo+Pango renderers.

use super::canvas::Canvas;
use super::theme::{category_rgb, Rgb, ThemePalette};
use tomoyo_protocol::{extension_short_tag, IconSpec, ResultCategory, ResultItem};

pub const SECTION_HDR_H: f32 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SectionGroup {
    App,
    Plugin,
    Market,
    Folder,
    File,
    System,
    Other,
}

impl SectionGroup {
    pub fn index(self) -> usize {
        match self {
            Self::App => 0,
            Self::Plugin => 1,
            Self::Market => 2,
            Self::Folder => 3,
            Self::File => 4,
            Self::System => 5,
            Self::Other => 6,
        }
    }

    pub fn label(self, zh: bool) -> &'static str {
        match (self, zh) {
            (Self::App, true) => "应用",
            (Self::App, false) => "Apps",
            (Self::Plugin, true) => "插件",
            (Self::Plugin, false) => "Plugins",
            (Self::Market, true) => "插件市场",
            (Self::Market, false) => "Plugin Store",
            (Self::Folder, true) => "文件夹",
            (Self::Folder, false) => "Folders",
            (Self::File, true) => "文件",
            (Self::File, false) => "Files",
            (Self::System, true) => "系统与命令",
            (Self::System, false) => "System",
            (Self::Other, true) => "其他",
            (Self::Other, false) => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VisualKind {
    Market,
    Plugin { official: bool, disabled: bool },
    Folder,
    File,
    Other,
}

#[derive(Debug, Clone, Copy)]
pub enum IconTextMode {
    None,
    CenterFull(Rgb),
    FileBand(Rgb),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlotGeom {
    pub idx: usize,
    pub y0: f32,
    pub header: Option<(SectionGroup, usize, f32)>,
}

pub fn is_market_item(item: &ResultItem) -> bool {
    item.id == "plugin-entry:store" || item.id.starts_with("plugin-store:")
}

pub fn classify_item(item: &ResultItem) -> VisualKind {
    if is_market_item(item) {
        return VisualKind::Market;
    }
    match item.category {
        ResultCategory::Plugin => {
            let official = item.id.contains(":official-")
                || item.id.contains(":builtin-")
                || matches!(item.badge.as_deref(), Some("官方插件" | "OFFICIAL"));
            let disabled = matches!(item.badge.as_deref(), Some("已禁用" | "OFF"));
            VisualKind::Plugin { official, disabled }
        }
        ResultCategory::Folder => VisualKind::Folder,
        ResultCategory::File => VisualKind::File,
        _ => VisualKind::Other,
    }
}

pub fn section_group(item: &ResultItem) -> SectionGroup {
    if is_market_item(item) {
        return SectionGroup::Market;
    }
    match item.category {
        ResultCategory::App => SectionGroup::App,
        ResultCategory::Plugin => SectionGroup::Plugin,
        ResultCategory::Folder => SectionGroup::Folder,
        ResultCategory::File => SectionGroup::File,
        ResultCategory::System
        | ResultCategory::Calc
        | ResultCategory::Clipboard
        | ResultCategory::Window => SectionGroup::System,
        ResultCategory::Web => SectionGroup::Other,
    }
}

/// Returns semantic `(bg, border, text)` colors for the right-side kind pill.
pub fn badge_pill_colors(kind: VisualKind, pal: &ThemePalette) -> (Rgb, Rgb, Rgb) {
    match kind {
        VisualKind::Market => {
            if pal.is_dark {
                (Rgb(0x1E, 0x24, 0x44), Rgb(0x37, 0x30, 0xA3), Rgb(0xA5, 0xB4, 0xFC))
            } else {
                (Rgb(0xEE, 0xF2, 0xFF), Rgb(0xC7, 0xD2, 0xFE), Rgb(0x43, 0x38, 0xCA))
            }
        }
        VisualKind::Plugin { disabled: true, .. } => (pal.pill_bg, pal.divider, pal.text_muted),
        VisualKind::Plugin { official, disabled: false } => {
            if pal.is_dark {
                let bd = if official { Rgb(0x5B, 0x21, 0xB6) } else { Rgb(0x43, 0x38, 0x7A) };
                (Rgb(0x27, 0x1C, 0x3C), bd, Rgb(0xDD, 0xD6, 0xFE))
            } else {
                let bd = if official { Rgb(0xDD, 0xD6, 0xFE) } else { Rgb(0xE2, 0xDC, 0xF5) };
                (Rgb(0xF3, 0xE8, 0xFF), bd, Rgb(0x6D, 0x28, 0xD9))
            }
        }
        VisualKind::Folder => {
            if pal.is_dark {
                (Rgb(0x2D, 0x21, 0x12), Rgb(0x78, 0x35, 0x0F), Rgb(0xFC, 0xD3, 0x4D))
            } else {
                (Rgb(0xFE, 0xF3, 0xC7), Rgb(0xFD, 0xE6, 0x8A), Rgb(0xB4, 0x53, 0x09))
            }
        }
        VisualKind::File => {
            if pal.is_dark {
                (Rgb(0x1B, 0x1F, 0x2E), Rgb(0x28, 0x2E, 0x42), Rgb(0x94, 0xA3, 0xB8))
            } else {
                (Rgb(0xF1, 0xF5, 0xF9), Rgb(0xE2, 0xE8, 0xF0), Rgb(0x64, 0x74, 0x8B))
            }
        }
        VisualKind::Other => (pal.chip_bg, pal.chip_border, pal.text_secondary),
    }
}

pub fn icon_text_mode(kind: VisualKind) -> IconTextMode {
    match kind {
        VisualKind::Market | VisualKind::Folder => IconTextMode::None,
        VisualKind::File => IconTextMode::FileBand(Rgb(0xFF, 0xFF, 0xFF)),
        VisualKind::Plugin { .. } | VisualKind::Other => IconTextMode::CenterFull(Rgb(0xFF, 0xFF, 0xFF)),
    }
}

fn file_band_rgb(item: &ResultItem) -> Rgb {
    let ext = match &item.icon {
        IconSpec::ShellPath(p) => std::path::Path::new(p)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase(),
        _ => String::new(),
    };
    if matches!(ext.as_str(), "md" | "markdown") {
        return Rgb(0x63, 0x66, 0xF1);
    }
    match extension_short_tag(&ext) {
        "PDF" => Rgb(0xEF, 0x44, 0x44),
        "XLS" => Rgb(0x10, 0xB9, 0x81),
        "DOC" => Rgb(0x25, 0x63, 0xEB),
        "PPT" => Rgb(0xF9, 0x73, 0x16),
        "IMG" => Rgb(0x06, 0xB6, 0xD4),
        "ZIP" => Rgb(0xD9, 0x77, 0x06),
        _ => Rgb(0x64, 0x74, 0x8B),
    }
}

pub fn draw_semantic_icon_tile(
    canvas: &mut Canvas<'_>,
    x: f32,
    y: f32,
    sz: f32,
    item: &ResultItem,
    kind: VisualKind,
    pal: &ThemePalette,
) -> IconTextMode {
    match kind {
        VisualKind::Market => {
            let (bg, border, accent) = if pal.is_dark {
                (Rgb(0x1E, 0x24, 0x44), Rgb(0x63, 0x66, 0xF1), Rgb(0x81, 0x8C, 0xF8))
            } else {
                (Rgb(0xEE, 0xF2, 0xFF), Rgb(0x81, 0x8C, 0xF8), Rgb(0x4F, 0x46, 0xE5))
            };
            canvas.fill_rounded_rect(x, y, x + sz, y + sz, 7.5, bg);
            canvas.stroke_rounded_rect(x, y, x + sz, y + sz, 7.5, border);
            canvas.stroke_rounded_rect(x + sz * 0.34, y + sz * 0.17, x + sz * 0.66, y + sz * 0.42, 3.0, accent);
            canvas.fill_rounded_rect(x + sz * 0.20, y + sz * 0.33, x + sz * 0.80, y + sz * 0.80, 3.5, accent);
            let fg = Rgb(0xFF, 0xFF, 0xFF);
            canvas.fill_rect_dip(x + sz * 0.47, y + sz * 0.45, x + sz * 0.53, y + sz * 0.69, fg);
            canvas.fill_rect_dip(x + sz * 0.38, y + sz * 0.54, x + sz * 0.62, y + sz * 0.60, fg);
            IconTextMode::None
        }
        VisualKind::Folder => {
            canvas.fill_rounded_rect(x + sz * 0.07, y + sz * 0.16, x + sz * 0.46, y + sz * 0.42, 2.5, Rgb(0xD9, 0x77, 0x06));
            canvas.fill_rounded_rect(x + sz * 0.07, y + sz * 0.25, x + sz * 0.93, y + sz * 0.84, 3.8, Rgb(0xF5, 0x9E, 0x0B));
            canvas.fill_rect_dip(x + sz * 0.16, y + sz * 0.31, x + sz * 0.84, y + sz * 0.41, Rgb(0xFF, 0xFB, 0xEB));
            canvas.fill_rounded_rect(x + sz * 0.06, y + sz * 0.38, x + sz * 0.94, y + sz * 0.86, 3.8, Rgb(0xFB, 0xBF, 0x24));
            canvas.stroke_rounded_rect(x + sz * 0.06, y + sz * 0.38, x + sz * 0.94, y + sz * 0.86, 3.8, Rgb(0xD9, 0x77, 0x06));
            IconTextMode::None
        }
        VisualKind::File => {
            let (sheet_bg, sheet_bd, rule_col) = if pal.is_dark {
                (Rgb(0x26, 0x2B, 0x3D), Rgb(0x3F, 0x47, 0x62), Rgb(0x52, 0x5C, 0x7A))
            } else {
                (Rgb(0xFF, 0xFF, 0xFF), Rgb(0xCB, 0xD5, 0xE1), Rgb(0x94, 0xA3, 0xB8))
            };
            canvas.fill_rounded_rect(x + sz * 0.16, y + sz * 0.06, x + sz * 0.84, y + sz * 0.94, 3.5, sheet_bg);
            canvas.stroke_rounded_rect(x + sz * 0.16, y + sz * 0.06, x + sz * 0.84, y + sz * 0.94, 3.5, sheet_bd);
            canvas.fill_rect_dip(x + sz * 0.27, y + sz * 0.22, x + sz * 0.64, y + sz * 0.27, rule_col);
            canvas.fill_rect_dip(x + sz * 0.27, y + sz * 0.33, x + sz * 0.73, y + sz * 0.38, rule_col);
            canvas.fill_rounded_rect(x + sz * 0.10, y + sz * 0.50, x + sz * 0.90, y + sz * 0.85, 3.0, file_band_rgb(item));
            IconTextMode::FileBand(Rgb(0xFF, 0xFF, 0xFF))
        }
        VisualKind::Plugin { disabled: true, .. } => {
            canvas.fill_rounded_rect(x, y, x + sz, y + sz, 7.0, Rgb(0x64, 0x74, 0x8B));
            IconTextMode::CenterFull(Rgb(0xFF, 0xFF, 0xFF))
        }
        VisualKind::Plugin { .. } | VisualKind::Other => {
            canvas.fill_rounded_rect(x, y, x + sz, y + sz, 7.0, category_rgb(item.category));
            IconTextMode::CenterFull(Rgb(0xFF, 0xFF, 0xFF))
        }
    }
}

pub fn has_multiple_sections(items: &[ResultItem]) -> bool {
    let Some(first) = items.first().map(section_group) else { return false };
    items.iter().skip(1).any(|it| section_group(it) != first)
}

pub fn compute_visible_slots(
    items: &[ResultItem],
    scroll_offset: usize,
    list_top: f32,
    avail_h: f32,
    row_h: f32,
    max_rows: usize,
) -> Vec<SlotGeom> {
    if items.is_empty() || scroll_offset >= items.len() || avail_h < row_h * 0.5 || max_rows == 0 {
        return Vec::new();
    }
    let multi = has_multiple_sections(items);
    let mut counts = [0usize; 7];
    for it in items {
        counts[section_group(it).index()] += 1;
    }
    let mut slots = Vec::with_capacity(max_rows.min(items.len() - scroll_offset));
    let mut cur_y = list_top;
    for idx in scroll_offset..items.len() {
        if slots.len() >= max_rows {
            break;
        }
        let grp = section_group(&items[idx]);
        let need_hdr = multi && (idx == scroll_offset || grp != section_group(&items[idx - 1]));
        let extra = if need_hdr { SECTION_HDR_H } else { 0.0 };
        if !slots.is_empty() && (cur_y - list_top) + extra + row_h > avail_h + 0.5 {
            break;
        }
        let header = need_hdr.then_some((grp, counts[grp.index()], cur_y));
        cur_y += extra;
        slots.push(SlotGeom { idx, y0: cur_y, header });
        cur_y += row_h;
    }
    slots
}

pub fn compact_content_height_dip(
    items: &[ResultItem],
    row_h: i32,
    max_rows: usize,
    min_preview_rows: i32,
) -> i32 {
    let n = items.len().min(max_rows);
    let eff_rows = (n as i32).max(min_preview_rows);
    let mut h = eff_rows * row_h;
    if has_multiple_sections(items) && n > 0 {
        let mut hdrs = 1i32;
        for i in 1..n {
            if section_group(&items[i]) != section_group(&items[i - 1]) {
                hdrs += 1;
            }
        }
        h += hdrs * SECTION_HDR_H as i32;
    }
    h
}

pub fn hit_test_slot(slots: &[SlotGeom], row_h: f32, y_dip: f32) -> Option<usize> {
    slots.iter().find(|s| (s.y0..s.y0 + row_h).contains(&y_dip)).map(|s| s.idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, cat: ResultCategory) -> ResultItem {
        ResultItem {
            id: id.into(), provider_id: "t".into(), title: id.into(), subtitle: String::new(),
            category: cat, score: 100, icon: IconSpec::Monogram("T".into()),
            badge: None, copy_text: None, actions: Vec::new(), preview: None,
        }
    }

    #[test]
    fn single_and_multi_section_slots_and_hit_test() {
        let single = vec![mk("plugin-entry:a", ResultCategory::Plugin), mk("plugin-entry:b", ResultCategory::Plugin)];
        let ss = compute_visible_slots(&single, 0, 66.0, 300.0, 54.0, 8);
        assert_eq!(ss.len(), 2);
        assert!(ss.iter().all(|s| s.header.is_none()));

        let mixed = vec![
            mk("plugin-entry:a", ResultCategory::Plugin),
            mk("plugin-entry:b", ResultCategory::Plugin),
            mk("plugin-entry:store", ResultCategory::Plugin),
            mk("ev:C:\\Docs", ResultCategory::Folder),
        ];
        let ms = compute_visible_slots(&mixed, 0, 66.0, 400.0, 54.0, 8);
        assert_eq!(ms.len(), 4);
        assert_eq!(ms[0].header.map(|h| (h.0, h.1)), Some((SectionGroup::Plugin, 2)));
        assert_eq!(ms[1].header, None);
        assert_eq!(ms[2].header.map(|h| (h.0, h.1)), Some((SectionGroup::Market, 1)));
        assert_eq!(ms[3].header.map(|h| (h.0, h.1)), Some((SectionGroup::Folder, 1)));
        // Header strip returns None; item strip returns exact index
        assert_eq!(hit_test_slot(&ms, 54.0, 70.0), None);
        assert_eq!(hit_test_slot(&ms, 54.0, 90.0), Some(0));
        assert_eq!(hit_test_slot(&ms, 54.0, ms[2].y0 - 5.0), None);
        assert_eq!(hit_test_slot(&ms, 54.0, ms[2].y0 + 10.0), Some(2));
        // Compact height includes 3 headers
        assert_eq!(compact_content_height_dip(&mixed, 54, 8, 0), 4 * 54 + 60);
    }
}
