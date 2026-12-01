//! Per-tool screenshot overlay hotkeys and normalization rules.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CaptureToolHotkeys {
    #[serde(default = "hk_rect")]
    pub rect: String,
    #[serde(default = "hk_ellipse")]
    pub ellipse: String,
    #[serde(default = "hk_arrow")]
    pub arrow: String,
    #[serde(default = "hk_pen")]
    pub pen: String,
    #[serde(default = "hk_highlighter")]
    pub highlighter: String,
    #[serde(default = "hk_mosaic")]
    pub mosaic: String,
    #[serde(default = "hk_step")]
    pub step: String,
    #[serde(default = "hk_text")]
    pub text: String,
    #[serde(default = "hk_scroll")]
    pub scroll: String,
    #[serde(default = "hk_pin")]
    pub pin: String,
    #[serde(default = "hk_ocr")]
    pub ocr: String,
    #[serde(default = "hk_ocr_copy")]
    pub ocr_copy: String,
    #[serde(default = "hk_translate")]
    pub translate: String,
    #[serde(default = "hk_record")]
    pub record: String,
}

fn hk_rect() -> String { "R".into() }
fn hk_ellipse() -> String { "E".into() }
fn hk_arrow() -> String { "A".into() }
fn hk_pen() -> String { "B".into() }
fn hk_highlighter() -> String { "H".into() }
fn hk_mosaic() -> String { "M".into() }
fn hk_step() -> String { "N".into() }
fn hk_text() -> String { "X".into() }
fn hk_scroll() -> String { "L".into() }
fn hk_pin() -> String { "P".into() }
fn hk_ocr() -> String { "O".into() }
fn hk_ocr_copy() -> String { "Shift+C".into() }
fn hk_translate() -> String { "T".into() }
fn hk_record() -> String { "V".into() }

impl Default for CaptureToolHotkeys {
    fn default() -> Self {
        Self {
            rect: hk_rect(), ellipse: hk_ellipse(), arrow: hk_arrow(), pen: hk_pen(),
            highlighter: hk_highlighter(), mosaic: hk_mosaic(), step: hk_step(), text: hk_text(),
            scroll: hk_scroll(), pin: hk_pin(), ocr: hk_ocr(), ocr_copy: hk_ocr_copy(),
            translate: hk_translate(), record: hk_record(),
        }
    }
}

impl CaptureToolHotkeys {
    /// Normalizes an in-capture tool shortcut (`A`–`Z`/`0`–`9` or modifier combo), returning `None` if invalid.
    pub fn normalize_key(raw: &str) -> Option<String> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut key: Option<char> = None;
        for part in raw.trim().split('+') {
            let p = part.trim();
            if p.is_empty() {
                return None;
            }
            match p.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
                    if key.is_some() { return None; }
                    key = Some(s.as_bytes()[0].to_ascii_uppercase() as char);
                }
                _ => return None,
            }
        }
        let k = key?;
        let mut out = String::new();
        if ctrl { out.push_str("Ctrl+"); }
        if alt { out.push_str("Alt+"); }
        if shift { out.push_str("Shift+"); }
        out.push(k);
        Some(out)
    }

    pub fn matches_combo(binding: &str, vk: u8, ctrl: bool, alt: bool, shift: bool) -> bool {
        let Some(norm) = Self::normalize_key(binding) else { return false; };
        let need_ctrl = norm.contains("Ctrl+");
        let need_alt = norm.contains("Alt+");
        let need_shift = norm.contains("Shift+");
        let Some(key_b) = norm.as_bytes().last().copied() else { return false; };
        ctrl == need_ctrl && alt == need_alt && shift == need_shift && key_b.eq_ignore_ascii_case(&vk)
    }

    pub fn sanitize(&mut self, notes: &mut Vec<String>) {
        let defaults = Self::default();
        let mut used: HashSet<String> = HashSet::new();
        let fields: [(&mut String, &str, &str); 14] = [
            (&mut self.rect, &defaults.rect, "矩形"),
            (&mut self.ellipse, &defaults.ellipse, "椭圆"),
            (&mut self.arrow, &defaults.arrow, "箭头"),
            (&mut self.pen, &defaults.pen, "画笔"),
            (&mut self.highlighter, &defaults.highlighter, "荧光笔"),
            (&mut self.mosaic, &defaults.mosaic, "马赛克"),
            (&mut self.step, &defaults.step, "序号"),
            (&mut self.text, &defaults.text, "文字"),
            (&mut self.scroll, &defaults.scroll, "长截图"),
            (&mut self.pin, &defaults.pin, "贴图"),
            (&mut self.ocr, &defaults.ocr, "识字 OCR"),
            (&mut self.ocr_copy, &defaults.ocr_copy, "直接提取文字"),
            (&mut self.translate, &defaults.translate, "翻译"),
            (&mut self.record, &defaults.record, "录屏"),
        ];
        for (slot, def, label) in fields {
            if let Some(norm) = Self::normalize_key(slot) && used.insert(norm.clone()) {
                *slot = norm;
                continue;
            }
            let fb = def.to_string();
            if used.insert(fb.clone()) { *slot = fb; } else { slot.clear(); }
            notes.push(format!("截图工具「{label}」快捷键无效或重复，已恢复默认"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_combo_handles_single_and_modified_shortcuts() {
        assert!(CaptureToolHotkeys::matches_combo("O", b'O', false, false, false));
        assert!(!CaptureToolHotkeys::matches_combo("O", b'O', false, false, true));
        assert!(CaptureToolHotkeys::matches_combo("Shift+C", b'C', false, false, true));
        assert!(!CaptureToolHotkeys::matches_combo("Shift+C", b'C', false, false, false));
        assert!(!CaptureToolHotkeys::matches_combo("Shift+C", b'C', true, false, true));
        assert!(CaptureToolHotkeys::matches_combo("Ctrl+Shift+X", b'X', true, false, true));
    }

    #[test]
    fn sanitize_normalizes_and_deduplicates_tool_hotkeys() {
        let mut hk = CaptureToolHotkeys { ocr_copy: "shift+c".into(), ocr: "o".into(), ..Default::default() };
        let mut notes = Vec::new();
        hk.sanitize(&mut notes);
        assert_eq!(hk.ocr_copy, "Shift+C");
        assert_eq!(hk.ocr, "O");
        assert!(notes.is_empty());
    }
}
