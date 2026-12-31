//! Closed-pin undo cache (LIFO, max 3 entries / 12 MiB, zero resident RAM).

#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use crate::export::{load_png_as_bgra, write_bgra_png_to};
use crate::pin_ocr_select::OcrWordBox;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_ENTRIES: usize = 3;
const MAX_TOTAL_BYTES: u64 = 12 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedOcrBox {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub text: String,
    pub line_idx: usize,
    pub char_xs: Vec<[f32; 2]>,
}

impl From<&OcrWordBox> for SavedOcrBox {
    fn from(b: &OcrWordBox) -> Self {
        Self {
            x0: b.x0, y0: b.y0, x1: b.x1, y1: b.y1,
            text: b.text.clone(), line_idx: b.line_idx, char_xs: b.char_xs.clone(),
        }
    }
}

impl From<SavedOcrBox> for OcrWordBox {
    fn from(b: SavedOcrBox) -> Self {
        Self {
            x0: b.x0, y0: b.y0, x1: b.x1, y1: b.y1,
            text: b.text, line_idx: b.line_idx, char_xs: b.char_xs,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosedPinMeta {
    pub width: u32,
    pub height: u32,
    pub win_x: i32,
    pub win_y: i32,
    pub win_w: i32,
    pub win_h: i32,
    pub scale: f32,
    pub view_x: f32,
    pub view_y: f32,
    pub opacity_pct: u8,
    pub topmost: bool,
    pub is_long_initial: bool,
    pub source_text: Option<String>,
    #[serde(default)]
    pub text_boxes: Vec<SavedOcrBox>,
    pub closed_at_ms: u64,
}

#[derive(Debug)]
pub struct RestoredPin {
    pub meta: ClosedPinMeta,
    pub bgra: Vec<u8>,
}

pub fn closed_pins_dir() -> PathBuf {
    tomoyo_core::data_dir().join("cache").join("closed_pins")
}

pub fn has_closed_pins() -> bool {
    let dir = closed_pins_dir();
    has_closed_pins_in(&dir)
}

fn has_closed_pins_in(dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
}

pub fn save_closed_pin(meta: &ClosedPinMeta, bgra: &[u8]) {
    let dir = closed_pins_dir();
    save_closed_pin_in(&dir, meta, bgra);
}

fn save_closed_pin_in(dir: &Path, meta: &ClosedPinMeta, bgra: &[u8]) {
    if meta.width == 0 || meta.height == 0 || bgra.len() < (meta.width as usize) * (meta.height as usize) * 4 {
        return;
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let stem = format!("{:016}_{}", meta.closed_at_ms, std::process::id());
    let png_path = dir.join(format!("{stem}.png"));
    let json_path = dir.join(format!("{stem}.json"));
    let tmp_path = dir.join(format!("{stem}.json.tmp"));

    let mut png_bytes = Vec::new();
    if write_bgra_png_to(&mut png_bytes, meta.width, meta.height, bgra, false, true).is_err() {
        return;
    }
    let Ok(json_bytes) = serde_json::to_vec(meta) else { return };
    if (png_bytes.len() + json_bytes.len()) as u64 > MAX_TOTAL_BYTES {
        return;
    }
    if std::fs::write(&png_path, &png_bytes).is_err() {
        return;
    }
    if std::fs::write(&tmp_path, &json_bytes).is_err() || std::fs::rename(&tmp_path, &json_path).is_err() {
        let _ = std::fs::remove_file(&tmp_path);
        let _ = std::fs::remove_file(&png_path);
        return;
    }
    prune_closed_pins(dir);
}

pub fn pop_last_closed_pin() -> Option<RestoredPin> {
    let dir = closed_pins_dir();
    pop_last_closed_pin_in(&dir)
}

fn list_sorted_json_entries(dir: &Path) -> Vec<(String, PathBuf, PathBuf, u64)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut items = Vec::new();
    for ent in rd.flatten() {
        let jp = ent.path();
        if jp.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Some(stem) = jp.file_stem().and_then(|s| s.to_str()).map(str::to_string) else {
            continue;
        };
        let pp = dir.join(format!("{stem}.png"));
        let jsz = std::fs::metadata(&jp).map(|m| m.len()).unwrap_or(0);
        let psz = std::fs::metadata(&pp).map(|m| m.len()).unwrap_or(0);
        items.push((stem, jp, pp, jsz + psz));
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items
}

fn prune_closed_pins(dir: &Path) {
    let items = list_sorted_json_entries(dir);
    let mut total_bytes = 0u64;
    for (idx, (_, jp, pp, sz)) in items.iter().enumerate() {
        if idx >= MAX_ENTRIES || total_bytes + sz > MAX_TOTAL_BYTES {
            let _ = std::fs::remove_file(jp);
            let _ = std::fs::remove_file(pp);
        } else {
            total_bytes += sz;
        }
    }
}

fn pop_last_closed_pin_in(dir: &Path) -> Option<RestoredPin> {
    for (_, jp, pp, _) in list_sorted_json_entries(dir) {
        let meta_res = std::fs::read(&jp).ok().and_then(|b| serde_json::from_slice::<ClosedPinMeta>(&b).ok());
        let img_res = load_png_as_bgra(&pp).ok();
        let _ = std::fs::remove_file(&jp);
        let _ = std::fs::remove_file(&pp);
        if let (Some(meta), Some((w, h, bgra))) = (meta_res, img_res)
            && w == meta.width && h == meta.height
        {
            return Some(RestoredPin { meta, bgra });
        }
    }
    None
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(any(windows, target_os = "linux"))]
pub fn spawn_reopen_last_pin() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("{e}"))?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--reopen-last-pin");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0100_0000 | 0x0000_0200);
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_prunes_and_pops_lifo_in_temp_dir() {
        let dir = std::env::temp_dir().join(format!("tomoyo_closed_pins_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bgra = vec![255u8; 4 * 4 * 4];
        for i in 1..=5u64 {
            let meta = ClosedPinMeta {
                width: 4, height: 4, win_x: 100, win_y: 200, win_w: 40, win_h: 40,
                scale: 1.0, view_x: 0.0, view_y: 0.0, opacity_pct: 90, topmost: true,
                is_long_initial: false, source_text: Some(format!("pin-{i}")),
                text_boxes: Vec::new(), closed_at_ms: i * 100,
            };
            save_closed_pin_in(&dir, &meta, &bgra);
        }
        assert!(has_closed_pins_in(&dir));
        assert_eq!(list_sorted_json_entries(&dir).len(), MAX_ENTRIES);
        assert_eq!(pop_last_closed_pin_in(&dir).unwrap().meta.source_text.as_deref(), Some("pin-5"));
        assert_eq!(pop_last_closed_pin_in(&dir).unwrap().meta.source_text.as_deref(), Some("pin-4"));
        assert_eq!(pop_last_closed_pin_in(&dir).unwrap().meta.source_text.as_deref(), Some("pin-3"));
        assert!(pop_last_closed_pin_in(&dir).is_none());
        assert!(!has_closed_pins_in(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
