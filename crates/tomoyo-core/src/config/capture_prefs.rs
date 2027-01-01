//! Lightweight capture-only runtime configuration loader & record-preference writer.
//! Keeps `tomoyo-capture` decoupled from full 26-section `TomoyoConfig` deserialization/sanitization.

use super::local_override::{local_override_path, LocalConfigOverride};
use super::{CaptureConfig, TomoyoConfig, PLUGIN_CAPTURE, PLUGIN_OCR};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Default, Deserialize)]
struct PartialTypography {
    #[serde(default)]
    font_family: String,
}

fn default_target_lang() -> String {
    "zh-CN".into()
}

#[derive(Deserialize)]
struct PartialTranslate {
    #[serde(default = "default_target_lang")]
    target_lang: String,
}

impl Default for PartialTranslate {
    fn default() -> Self {
        Self {
            target_lang: default_target_lang(),
        }
    }
}

#[derive(Deserialize)]
struct PartialCaptureDoc {
    #[serde(default = "super::default_theme")]
    theme: String,
    #[serde(default)]
    typography: PartialTypography,
    #[serde(default)]
    translate: PartialTranslate,
    #[serde(default)]
    capture: CaptureConfig,
    #[serde(default)]
    plugin_settings: BTreeMap<String, BTreeMap<String, serde_json::Value>>,
}

impl Default for PartialCaptureDoc {
    fn default() -> Self {
        Self {
            theme: super::default_theme(),
            typography: PartialTypography::default(),
            translate: PartialTranslate::default(),
            capture: CaptureConfig::default(),
            plugin_settings: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CaptureRuntimePrefs {
    pub theme: String,
    pub font_family: String,
    pub translate_target_lang: String,
    pub capture: CaptureConfig,
    pub ocr_settings: Option<BTreeMap<String, serde_json::Value>>,
}

impl CaptureRuntimePrefs {
    pub fn load() -> Self {
        let local = crate::configured_sync_dir()
            .is_some()
            .then(local_override_path);
        Self::load_from_paths(&TomoyoConfig::config_path(), local.as_deref())
    }

    pub fn load_from_paths(config_path: &Path, local_override: Option<&Path>) -> Self {
        let mut doc = std::fs::read_to_string(config_path)
            .ok()
            .and_then(|raw| toml::from_str::<PartialCaptureDoc>(&raw).ok())
            .unwrap_or_default();
        if let Some(lp) = local_override
            && let Ok(raw) = std::fs::read_to_string(lp)
            && let Ok(ov) = toml::from_str::<LocalConfigOverride>(&raw)
            && let Some(sd) = ov.capture_save_dir
        {
            doc.capture.save_dir = sd;
        }
        let theme = match doc.theme.trim() {
            "light" => "light".into(),
            "midnight" => "midnight".into(),
            _ => "dark".into(),
        };
        doc.capture.pin_opacity = doc.capture.pin_opacity.clamp(30, 100);
        if !matches!(doc.capture.record_format.as_str(), "mp4" | "gif") {
            doc.capture.record_format = "mp4".into();
        }
        if !matches!(doc.capture.record_fps, 15 | 24 | 30 | 60) {
            doc.capture.record_fps = 30;
        }
        if !matches!(doc.capture.record_audio.as_str(), "none" | "system" | "mic" | "both") {
            doc.capture.record_audio = "none".into();
        }
        doc.capture.tool_hotkeys.sanitize(&mut Vec::new());
        let capture = doc
            .capture
            .with_plugin_overrides(doc.plugin_settings.get(PLUGIN_CAPTURE));
        let ocr_settings = doc.plugin_settings.remove(PLUGIN_OCR);
        Self {
            theme,
            font_family: doc.typography.font_family,
            translate_target_lang: doc.translate.target_lang,
            capture,
            ocr_settings,
        }
    }

    pub fn save_record_prefs(
        record_format: &str,
        record_fps: u8,
        record_audio: &str,
        record_cursor: bool,
    ) -> std::io::Result<()> {
        Self::save_record_prefs_to_path(
            &TomoyoConfig::config_path(),
            record_format,
            record_fps,
            record_audio,
            record_cursor,
        )
    }

    pub fn save_record_prefs_to_path(
        path: &Path,
        record_format: &str,
        record_fps: u8,
        record_audio: &str,
        record_cursor: bool,
    ) -> std::io::Result<()> {
        let mut root = std::fs::read_to_string(path)
            .ok()
            .and_then(|raw| toml::from_str::<toml::Table>(&raw).ok())
            .unwrap_or_default();
        if !matches!(root.get("capture"), Some(toml::Value::Table(_))) {
            root.insert("capture".into(), toml::Value::Table(toml::Table::new()));
        }
        if let Some(toml::Value::Table(cap)) = root.get_mut("capture") {
            cap.insert("record_format".into(), toml::Value::String(record_format.into()));
            cap.insert("record_fps".into(), toml::Value::Integer(i64::from(record_fps)));
            cap.insert("record_audio".into(), toml::Value::String(record_audio.into()));
            cap.insert("record_cursor".into(), toml::Value::Boolean(record_cursor));
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(&root).unwrap_or_default();
        let header = "# Tomoyo Configuration (hot-reloaded via `:reload`)\n\
                      # Themes: \"dark\" | \"light\" | \"midnight\"\n\
                      # Hotkey examples: \"Alt+Space\", \"Ctrl+Space\", \"Ctrl+Shift+Space\"\n\n";
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, format!("{header}{body}"))?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_updates_capture_prefs_preserving_unrelated_sections() {
        let dir = std::env::temp_dir().join(format!("tomoyo_cap_prefs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.toml");
        let mut full = TomoyoConfig {
            theme: "midnight".into(),
            hotkey: "Ctrl+Space".into(),
            ..Default::default()
        };
        full.translate.target_lang = "en".into();
        full.save_to_path(&cfg_path).unwrap();

        CaptureRuntimePrefs::save_record_prefs_to_path(&cfg_path, "gif", 15, "mic", false).unwrap();
        let prefs = CaptureRuntimePrefs::load_from_paths(&cfg_path, None);
        assert_eq!(prefs.theme, "midnight");
        assert_eq!(prefs.translate_target_lang, "en");
        assert_eq!(prefs.capture.record_format, "gif");
        assert_eq!(prefs.capture.record_fps, 15);
        assert_eq!(prefs.capture.record_audio, "mic");
        assert!(!prefs.capture.record_cursor);

        let reloaded = TomoyoConfig::load_from_path(&cfg_path);
        assert_eq!(reloaded.hotkey, "Ctrl+Space");
        assert_eq!(reloaded.capture.record_format, "gif");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
