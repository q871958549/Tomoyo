//! Built-in `:` diagnostics & administration commands (`:stats`, `:plugins`, `:theme`, `:lang`, `:settings`, `:gc`, `:reload`, `:update`, `:quit`).

use super::diag_commands::{
    append_plugins_items, append_stats_item, append_theme_items, diag_action,
};
use super::updates::{build_logs_item, build_update_item};
use std::sync::{Arc, RwLock};
use tomoyo_core::{is_autostart_enabled, ExternalPluginBridge, Lang, TomoyoConfig, UpdateManager};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, ResultCategory, ResultItem,
};

pub(super) fn ev_status_label() -> &'static str {
    if cfg!(target_os = "linux") {
        #[cfg(target_os = "linux")]
        let avail = crate::everything_linux::is_linux_file_search_available();
        #[cfg(not(target_os = "linux"))]
        let avail = false;
        if avail { "fd / plocate LIVE" } else { "fd / plocate Offline" }
    } else {
        match tomoyo_everything::detect_running() {
            Some(tomoyo_everything::EverythingVersion::V15Alpha) => "Everything 1.5a LIVE",
            Some(tomoyo_everything::EverythingVersion::V14) => "Everything 1.4 LIVE",
            None => "Everything Offline",
        }
    }
}

pub fn build_diagnostics_items(
    provider_id: &str,
    cmd: &str,
    plugin_bridge: Option<&Arc<dyn ExternalPluginBridge>>,
    config: &Arc<RwLock<TomoyoConfig>>,
    updater: &UpdateManager,
) -> Vec<ResultItem> {
    let plugins = plugin_bridge.map(|b| b.summary_lines()).unwrap_or_default();
    let active_plugins = plugins.iter().filter(|p| p.running).count();
    let plugin_ram_mb: f64 = plugins
        .iter()
        .filter_map(|p| p.working_set_bytes)
        .sum::<u64>() as f64
        / (1024.0 * 1024.0);

    let (cur_theme, cur_font, cur_hotkey, lang, update_repo) = config
        .read()
        .map(|c| {
            (
                c.theme.clone(),
                c.typography.font_family.clone(),
                c.hotkey.clone(),
                c.lang(),
                c.update.repo.clone(),
            )
        })
        .unwrap_or_else(|_| {
            (
                "dark".into(),
                String::new(),
                "Alt+Space".into(),
                Lang::Zh,
                "q871958549/Tomoyo".into(),
            )
        });

    let mut items = Vec::new();

    if cmd == ":stats" || cmd == ":mem" || cmd == ":" || ":stats".starts_with(cmd) {
        append_stats_item(&mut items, provider_id, &plugins, active_plugins, plugin_ram_mb, &cur_theme, &cur_hotkey, lang);
    }

    if cmd == ":lang" || cmd.starts_with(":lang ") {
        let arg = cmd.strip_prefix(":lang").unwrap_or("").trim();
        for (code, label) in [("zh", "简体中文 (Chinese)"), ("en", "English (英文)")] {
            if arg.is_empty() || code.starts_with(arg) {
                items.push(diag_action(
                    provider_id,
                    &format!("diag:lang:{code}"),
                    format!(":lang {code} — {label}"),
                    lang.pick("回车立即切换界面语言并保存", "Enter to switch UI language immediately").into(),
                    9_920,
                    &code.to_uppercase(),
                    if lang.code() == code { "ACTIVE" } else { "LANG" },
                    label,
                    InternalCommandKind::SetLanguage { lang: code.into() },
                ));
            }
        }
    }

    if cmd == ":plugins" || cmd == ":" || ":plugins".starts_with(cmd) {
        append_plugins_items(&mut items, provider_id, cmd, &plugins, active_plugins);
    }

    if cmd.starts_with(":theme") || cmd == ":" || ":theme".starts_with(cmd) {
        append_theme_items(&mut items, provider_id, cmd, &cur_theme);
    }

    super::font_presets::append_font_items(&mut items, provider_id, cmd, &cur_font, lang);

    if cmd == ":update" || cmd == ":" || ":update".starts_with(cmd) {
        items.push(build_update_item(provider_id, updater, &update_repo, lang));
    }

    if cmd == ":settings" || cmd == ":" || ":settings".starts_with(cmd) {
        items.push(diag_action(
            provider_id,
            "diag:settings",
            ":settings — Open Graphical Settings Center 设置中心".into(),
            "Configure Hotkey, Themes, Window Size, Plugin Store & Updates (0 idle RAM)".into(),
            9_950,
            "SET",
            "UI",
            "Open Settings Center",
            InternalCommandKind::OpenSettingsWindow,
        ));
    }

    if cmd == ":logs" || cmd == ":log" || cmd == ":" || ":logs".starts_with(cmd) {
        items.push(build_logs_item(provider_id, lang));
    }

    if cmd == ":config" || cmd == ":" || ":config".starts_with(cmd) {
        let cfg_path = TomoyoConfig::config_path().to_string_lossy().into_owned();
        let mut it = diag_action(
            provider_id,
            "diag:config",
            ":config — Open config.toml".into(),
            format!("Edit hotkey, theme, search engines ({cfg_path})"),
            9_640,
            "CFG",
            "TOML",
            "Open config.toml",
            InternalCommandKind::OpenConfigFile,
        );
        it.copy_text = Some(cfg_path.clone());
        it.preview = Some(PreviewSpec::FilePreview { path: cfg_path });
        items.push(it);
    }

    if cmd == ":startup" || cmd == ":" || ":startup".starts_with(cmd) {
        items.push(ResultItem {
            id: "diag:startup".into(),
            provider_id: provider_id.into(),
            title: lang
                .pick(
                    ":startup — 本机开机启动项列表与状态检视",
                    ":startup — Inspect Local Startup Items & State",
                )
                .into(),
            subtitle: lang
                .pick(
                    "查看 Run / StartupApproved / 启动文件夹条目，支持关键词筛选、切换启用状态与打开目录",
                    "List Run, StartupApproved & Startup Folder entries with status filtering & toggle",
                )
                .into(),
            category: ResultCategory::System,
            score: 9_630,
            icon: IconSpec::Monogram("BOOT".into()),
            badge: Some("LIST".into()),
            copy_text: None,
            actions: vec![ActionSpec {
                id: "diag:startup".into(),
                label: lang.pick("进入启动项列表", "Open Startup List").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::FillQuery { query: ":startup ".into() },
            }],
            preview: None,
        });
    }

    if cmd == ":autostart" || cmd == ":" || ":autostart".starts_with(cmd) {
        let enabled = is_autostart_enabled();
        let sub = if cfg!(target_os = "linux") {
            "Toggles Tomoyo autostart (~/.config/autostart)"
        } else {
            "Toggles Tomoyo launcher login autostart (Task Scheduler TomoyoAutostart / HKCU Run)"
        };
        items.push(diag_action(
            provider_id,
            "diag:autostart",
            format!(":autostart — Tomoyo 开机自启 ({})", if enabled { "已开启" } else { "未开启" }),
            sub.into(),
            9_620,
            "RUN",
            if enabled { "ON" } else { "OFF" },
            if enabled { "Disable Launch at Login" } else { "Enable Launch at Login" },
            InternalCommandKind::ToggleAutostart,
        ));
    }

    if cmd == ":preview" || (":preview".starts_with(cmd) && cmd.len() > 1) {
        items.push(diag_action(
            provider_id,
            "diag:preview",
            ":preview — Toggle Right-Side Live Preview Pane (Ctrl+P)".into(),
            "Show or hide bounded file, clipboard, and plugin preview cards".into(),
            9_610,
            "PRV",
            "Ctrl+P",
            "Toggle Preview Pane",
            InternalCommandKind::TogglePreviewPane,
        ));
    }

    if cmd == ":gc" || cmd == ":" || ":gc".starts_with(cmd) {
        items.push(diag_action(
            provider_id,
            "diag:gc",
            ":gc — Hibernate & Trim Working Set Now".into(),
            "Release DIB surfaces, purge allocator pages, shrink SQLite & reap idle plugins".into(),
            9_600,
            "GC",
            "ANTI-LEAK",
            "Run Memory Trim",
            InternalCommandKind::TriggerHibernateGc,
        ));
    }

    if cmd == ":reload" || cmd == ":" || ":reload".starts_with(cmd) {
        items.push(diag_action(
            provider_id,
            "diag:reload",
            ":reload — Hot-Reload config.toml, Apps & Plugins".into(),
            "Re-read configuration, Start Menu apps, and all STDIO/WASM/WebView manifests".into(),
            9_500,
            "RE",
            "INDEX",
            "Reload All",
            InternalCommandKind::ReloadAll,
        ));
    }

    if cmd == ":quit" || cmd == ":exit" || cmd == ":" || ":quit".starts_with(cmd) {
        items.push(diag_action(
            provider_id,
            "diag:quit",
            ":quit — Exit Tomoyo Completely".into(),
            "Gracefully stop all plugin Job Objects & WASM sandboxes and exit".into(),
            9_000,
            "BYE",
            "EXIT",
            "Quit Tomoyo",
            InternalCommandKind::QuitApp,
        ));
    }

    items
}
