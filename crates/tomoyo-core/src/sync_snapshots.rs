//! Bounded 5-snapshot local config rollback (`<data_dir>/backups/config-<unix_ms>.toml`)
//! and 7-section human-readable diff preview against a shared sync folder (`sync_dir/config.toml`).

use crate::{migrate_legacy_plugin_config, Lang, TomoyoConfig};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_CONFIG_SNAPSHOTS: usize = 5;
static LAST_SNAPSHOT_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigSnapshotInfo {
    pub id: String,
    pub created_at_unix: u64,
    pub created_at_ms: u64,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSectionDiff {
    pub id: String,
    pub title: String,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDiffPreview {
    pub sync_dir: String,
    pub remote_exists: bool,
    pub remote_modified_unix: Option<u64>,
    pub in_sync: bool,
    pub changed_sections: Vec<SyncSectionDiff>,
    pub snapshots: Vec<ConfigSnapshotInfo>,
}

pub fn snapshots_dir() -> PathBuf { crate::data_dir().join("backups") }

/// Strictly validates `snapshot_id` as basename `config-<digits>.toml` (blocks `..`, `/`, `\`, `:`).
pub fn validate_snapshot_id(snapshot_id: &str) -> Result<&str, String> {
    let s = snapshot_id.trim();
    if s.contains('/') || s.contains('\\') || s.contains("..") || s.contains(':') || s.contains('\0') {
        return Err("非法快照标识：禁止路径穿越字符".into());
    }
    let Some(digits) = s.strip_prefix("config-").and_then(|r| r.strip_suffix(".toml")) else {
        return Err("非法快照标识：必须为 config-<timestamp>.toml".into());
    };
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("非法快照标识：时间戳格式无效".into());
    }
    Ok(s)
}

fn parse_snapshot_ms(name: &str) -> Option<u64> {
    validate_snapshot_id(name).ok().and_then(|s| s[7..s.len() - 5].parse::<u64>().ok())
}

pub fn list_config_snapshots() -> Vec<ConfigSnapshotInfo> { list_config_snapshots_in(&snapshots_dir()) }

pub fn list_config_snapshots_in(dir: &Path) -> Vec<ConfigSnapshotInfo> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut items: Vec<ConfigSnapshotInfo> = rd.flatten().filter_map(|ent| {
        let id = ent.file_name().to_string_lossy().into_owned();
        let ms = parse_snapshot_ms(&id)?;
        let meta = ent.metadata().ok()?;
        meta.is_file().then_some(ConfigSnapshotInfo { id, created_at_unix: ms / 1000, created_at_ms: ms, size_bytes: meta.len() })
    }).collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
    items
}

pub fn create_config_snapshot(cfg: &TomoyoConfig) -> Result<ConfigSnapshotInfo, String> {
    create_config_snapshot_in(&snapshots_dir(), cfg)
}

pub fn create_config_snapshot_in(dir: &Path, cfg: &TomoyoConfig) -> Result<ConfigSnapshotInfo, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("无法创建快照备份目录：{e}"))?;
    let existing_max = list_config_snapshots_in(dir).first().map_or(0, |s| s.created_at_ms);
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
    let prev = LAST_SNAPSHOT_MS.load(Ordering::Relaxed);
    let ts_ms = now_ms.max(prev.saturating_add(1)).max(existing_max.saturating_add(1));
    LAST_SNAPSHOT_MS.store(ts_ms, Ordering::Relaxed);

    let id = format!("config-{ts_ms}.toml");
    let dst = dir.join(&id);
    cfg.save_to_path(&dst).map_err(|e| format!("写入本地配置快照失败：{e}"))?;
    let size_bytes = std::fs::metadata(&dst).map_or(0, |m| m.len());
    for stale in list_config_snapshots_in(dir).into_iter().skip(MAX_CONFIG_SNAPSHOTS) {
        let _ = std::fs::remove_file(dir.join(&stale.id));
    }
    Ok(ConfigSnapshotInfo { id, created_at_unix: ts_ms / 1000, created_at_ms: ts_ms, size_bytes })
}

pub fn backup_current_config_snapshot() -> Option<ConfigSnapshotInfo> {
    create_config_snapshot(&TomoyoConfig::load_or_create()).ok()
}

pub fn restore_config_snapshot(snapshot_id: &str) -> Result<TomoyoConfig, String> {
    let cfg = load_config_snapshot_in(&snapshots_dir(), snapshot_id)?;
    cfg.save().map_err(|e| format!("保存回退配置失败：{e}"))?;
    Ok(cfg)
}

pub fn load_config_snapshot_in(dir: &Path, snapshot_id: &str) -> Result<TomoyoConfig, String> {
    let clean_id = validate_snapshot_id(snapshot_id)?;
    let path = dir.join(clean_id);
    let meta = std::fs::metadata(&path).map_err(|_| format!("未找到配置快照：{clean_id}"))?;
    if !meta.is_file() || meta.len() > 512 * 1024 {
        return Err(format!("配置快照无效或超出大小限制：{clean_id}"));
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| format!("读取快照失败：{e}"))?;
    let mut cfg: TomoyoConfig = toml::from_str(&raw).map_err(|e| format!("解析快照 TOML 失败：{e}"))?;
    let _ = cfg.sanitize();
    let _ = migrate_legacy_plugin_config(&mut cfg);
    Ok(cfg)
}

pub fn preview_sync_diff(sync_dir: &Path, current: &TomoyoConfig, lang: Lang) -> Result<SyncDiffPreview, String> {
    preview_sync_diff_with_dir(sync_dir, current, lang, &snapshots_dir())
}

pub fn preview_sync_diff_with_dir(sync_dir: &Path, current: &TomoyoConfig, lang: Lang, backups_dir: &Path) -> Result<SyncDiffPreview, String> {
    let snapshots = list_config_snapshots_in(backups_dir);
    let sync_str = sync_dir.to_string_lossy().into_owned();
    let remote_path = sync_dir.join("config.toml");
    if sync_dir.as_os_str().is_empty() || !remote_path.is_file() {
        return Ok(SyncDiffPreview { sync_dir: sync_str, remote_exists: false, remote_modified_unix: None, in_sync: true, changed_sections: Vec::new(), snapshots });
    }
    let meta = std::fs::metadata(&remote_path).map_err(|e| format!("读取同步配置属性失败：{e}"))?;
    let remote_modified_unix = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs());
    let raw = std::fs::read_to_string(&remote_path).map_err(|e| format!("读取同步目录 config.toml 失败：{e}"))?;
    let mut rem: TomoyoConfig = toml::from_str(&raw).map_err(|e| format!("同步目录 config.toml 格式无效：{e}"))?;
    let _ = rem.sanitize();
    let _ = migrate_legacy_plugin_config(&mut rem);
    let mut cur = current.clone();
    let _ = cur.sanitize();

    let mut diffs = Vec::new();
    let mut add = |diff: bool, id: &str, zh: &str, en: &str, sz: String, se: String| {
        if diff { diffs.push(SyncSectionDiff { id: id.into(), title: lang.pick(zh, en).into(), summary: if lang == Lang::En { se } else { sz } }); }
    };
    add(json!((&cur.language, &cur.hotkey, cur.override_conflict_hotkeys, cur.suspend_hotkeys_in_fullscreen, &cur.hotkey_local_toggle, cur.hotkey_yield_taskbar_restore))
        != json!((&rem.language, &rem.hotkey, rem.override_conflict_hotkeys, rem.suspend_hotkeys_in_fullscreen, &rem.hotkey_local_toggle, rem.hotkey_yield_taskbar_restore)),
        "hotkeys", "主热键与远控避让", "Main Hotkey & Remote Avoidance",
        format!("本机 {} ({}) ↔ 同步目录 {} ({})", cur.hotkey, cur.language, rem.hotkey, rem.language),
        format!("Local {} ({}) ↔ Synced {} ({})", cur.hotkey, cur.language, rem.hotkey, rem.language));
    add(json!((&cur.theme, cur.hibernate_delay_secs, &cur.typography, cur.window.width_dip, cur.window.max_visible_rows, cur.window.preview_width_dip))
        != json!((&rem.theme, rem.hibernate_delay_secs, &rem.typography, rem.window.width_dip, rem.window.max_visible_rows, rem.window.preview_width_dip)),
        "appearance", "外观与字体", "Appearance & Typography",
        format!("主题 {} ↔ {} · 宽度 {}px ↔ {}px", cur.theme, rem.theme, cur.window.width_dip, rem.window.width_dip),
        format!("Theme {} ↔ {} · Width {}px ↔ {}px", cur.theme, rem.theme, cur.window.width_dip, rem.window.width_dip));
    add(json!((cur.auto_preview, cur.show_filter_bar, &cur.filter_bar_layout, &cur.hidden_builtin_filters, &cur.custom_filters, &cur.filter_tab_order, cur.apps.auto_detect_desktop_organizers, cur.apps.extra_scan_depth, &cur.everything))
        != json!((rem.auto_preview, rem.show_filter_bar, &rem.filter_bar_layout, &rem.hidden_builtin_filters, &rem.custom_filters, &rem.filter_tab_order, rem.apps.auto_detect_desktop_organizers, rem.apps.extra_scan_depth, &rem.everything)),
        "search", "搜索与筛选栏", "Search & Filter Bar",
        format!("自定义标签 {} ↔ {} 项 · 布局 {} ↔ {}", cur.custom_filters.len(), rem.custom_filters.len(), cur.filter_bar_layout, rem.filter_bar_layout),
        format!("Custom tabs {} ↔ {} · Layout {} ↔ {}", cur.custom_filters.len(), rem.custom_filters.len(), cur.filter_bar_layout, rem.filter_bar_layout));
    add(json!((&cur.disabled_plugins, &cur.plugin_hotkeys, &cur.plugin_settings, &cur.plugin_display_modes, &cur.plugin_registries))
        != json!((&rem.disabled_plugins, &rem.plugin_hotkeys, &rem.plugin_settings, &rem.plugin_display_modes, &rem.plugin_registries)),
        "plugins", "插件开关与热键", "Plugins & Shortcuts",
        format!("停用插件 {} ↔ {} 项 · 热键覆盖 {} ↔ {} 项", cur.disabled_plugins.len(), rem.disabled_plugins.len(), cur.plugin_hotkeys.len(), rem.plugin_hotkeys.len()),
        format!("Disabled {} ↔ {} · Overrides {} ↔ {}", cur.disabled_plugins.len(), rem.disabled_plugins.len(), cur.plugin_hotkeys.len(), rem.plugin_hotkeys.len()));
    add(json!((&cur.clipboard, &cur.translate)) != json!((&rem.clipboard, &rem.translate)),
        "clip_translate", "剪贴板与翻译", "Clipboard & Translation",
        format!("保留上限 {} ↔ {} · 翻译源 {} ↔ {} 项", cur.clipboard.max_persisted_items, rem.clipboard.max_persisted_items, cur.translate.engines.len(), rem.translate.engines.len()),
        format!("History cap {} ↔ {} · Engines {} ↔ {}", cur.clipboard.max_persisted_items, rem.clipboard.max_persisted_items, cur.translate.engines.len(), rem.translate.engines.len()));
    add(json!((&cur.capture.hotkey, &cur.capture.pin_hotkey, &cur.capture.ocr_hotkey, &cur.capture.record_hotkey, cur.capture.pin_opacity, cur.capture.copy_hex_lowercase, &cur.capture.tool_hotkeys, &cur.super_panel))
        != json!((&rem.capture.hotkey, &rem.capture.pin_hotkey, &rem.capture.ocr_hotkey, &rem.capture.record_hotkey, rem.capture.pin_opacity, rem.capture.copy_hex_lowercase, &rem.capture.tool_hotkeys, &rem.super_panel)),
        "capture_sp", "截图与超级面板", "Capture & Super Panel",
        format!("超级面板 {} ↔ {} · 截图键 {} ↔ {}", cur.super_panel.enabled, rem.super_panel.enabled, cur.capture.hotkey, rem.capture.hotkey),
        format!("Super Panel {} ↔ {} · Capture {} ↔ {}", cur.super_panel.enabled, rem.super_panel.enabled, cur.capture.hotkey, rem.capture.hotkey));
    add(json!(&cur.web_searches) != json!(&rem.web_searches),
        "web_searches", "网页搜索引擎", "Web Search Engines",
        format!("本机 {} 项 ↔ 同步目录 {} 项", cur.web_searches.len(), rem.web_searches.len()),
        format!("Local {} engine(s) ↔ Synced {}", cur.web_searches.len(), rem.web_searches.len()));

    Ok(SyncDiffPreview { sync_dir: sync_str, remote_exists: true, remote_modified_unix, in_sync: diffs.is_empty(), changed_sections: diffs, snapshots })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_ring_prunes_to_five_blocks_traversal_and_diffs_sections() {
        let root = std::env::temp_dir().join(format!("tomoyo_snap_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (bak, sync) = (root.join("backups"), root.join("sync"));
        std::fs::create_dir_all(&sync).unwrap();

        for bad in ["../config-1.toml", "sub/config-1.toml", r"a\config-1.toml", "config-abc.toml", "other.toml", "config-.toml"] {
            assert!(validate_snapshot_id(bad).is_err() && load_config_snapshot_in(&bak, bad).is_err());
        }
        let mut ids = Vec::new();
        for i in 0..7u32 {
            let cfg = TomoyoConfig { hibernate_delay_secs: 10 + i * 5, theme: if i == 2 { "midnight".into() } else { "dark".into() }, ..Default::default() };
            ids.push(create_config_snapshot_in(&bak, &cfg).unwrap().id);
        }
        let kept = list_config_snapshots_in(&bak);
        assert_eq!(kept.len(), 5);
        assert_eq!((&kept[0].id, &kept[4].id), (&ids[6], &ids[2]));
        assert!(!bak.join(&ids[0]).exists() && !bak.join(&ids[1]).exists());

        let restored = load_config_snapshot_in(&bak, &ids[2]).unwrap();
        assert_eq!((restored.theme.as_str(), restored.hibernate_delay_secs), ("midnight", 20));

        let mut remote = restored.clone();
        remote.hotkey = "Ctrl+Space".into();
        remote.theme = "light".into();
        remote.web_searches.truncate(1);
        remote.save_to_path(&sync.join("config.toml")).unwrap();

        let diff = preview_sync_diff_with_dir(&sync, &restored, Lang::Zh, &bak).unwrap();
        assert!(diff.remote_exists && !diff.in_sync && diff.remote_modified_unix.is_some() && diff.snapshots.len() == 5);
        let titles: Vec<&str> = diff.changed_sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, vec!["主热键与远控避让", "外观与字体", "网页搜索引擎"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
