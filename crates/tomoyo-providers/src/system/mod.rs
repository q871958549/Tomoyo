//! System commands, Super Match attached-capsule actions, Auto-Update (`:update`), and Diagnostics.

mod command_hub;
mod diag_commands;
mod diagnostics;
mod font_presets;
mod plugins_catalog;
mod plugins_quick;
mod plugins_search;
mod shortcuts;
mod startup_items;
pub(crate) mod startup_os;
#[cfg(test)]
mod startup_tests;
mod super_match;
mod super_match_images;
mod updates;

pub use startup_os::set_startup_item_enabled;

use diagnostics::build_diagnostics_items;
use std::sync::{Arc, RwLock};
use super_match::build_super_match_items;
use tomoyo_core::{
    score_match, ExternalPluginBridge, IndexedText, Lang, Provider, TomoyoConfig, UpdateManager,
    PLUGIN_CAPTURE, PLUGIN_OCR,
};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, QueryContext, ResultCategory,
    ResultItem, SearchFilter, SystemCommandKind,
};

struct SysEntry {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    badge: &'static str,
    indexed: IndexedText,
    kind: ActionKind,
}

pub struct SystemProvider {
    commands: Vec<SysEntry>,
    shortcuts: Vec<shortcuts::SystemShortcut>,
    plugin_bridge: Option<Arc<dyn ExternalPluginBridge>>,
    catalog: RwLock<plugins_catalog::CatalogIndex>,
    config: Arc<RwLock<TomoyoConfig>>,
    updater: Arc<UpdateManager>,
}

impl SystemProvider {
    pub fn new(
        plugin_bridge: Option<Arc<dyn ExternalPluginBridge>>,
        config: Arc<RwLock<TomoyoConfig>>,
        updater: Arc<UpdateManager>,
    ) -> Self {
        let specs: [(&str, &str, &str, &str, ActionKind); 9] = if cfg!(target_os = "linux") {
            [
                (
                    "sys:command_hub",
                    "指令与快捷键速查 Help / 帮助",
                    "输入 ? 或 / 随时查看全部内置指令与自然语言文件筛选技巧",
                    "?",
                    ActionKind::FillQuery { query: "?".into() },
                ),
                (
                    "sys:tomoyo_settings",
                    "Tomoyo 设置中心 Settings",
                    "打开图形化设置中心（主题、快捷键录入、语言、文件搜索、插件市场、检查更新）",
                    "SET",
                    ActionKind::InternalCommand { command: InternalCommandKind::OpenSettingsWindow },
                ),
                (
                    "sys:check_update",
                    "检查更新 Check for Updates",
                    "联网检查 GitHub 最新 Release 版本并查看更新日志",
                    "UPD",
                    ActionKind::InternalCommand { command: InternalCommandKind::CheckForUpdates },
                ),
                (
                    "sys:lock",
                    "Lock Screen 锁屏",
                    "立即锁定当前桌面会话 (loginctl lock-session)",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::LockWorkstation },
                ),
                (
                    "sys:sleep",
                    "Sleep 睡眠",
                    "进入低功耗挂起睡眠模式 (systemctl suspend)",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::Sleep },
                ),
                (
                    "sys:recycle",
                    "Empty Trash 清空回收站",
                    "清空桌面回收站文件 (gio trash --empty)",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::EmptyRecycleBin },
                ),
                (
                    "sys:settings",
                    "System Settings 系统设置",
                    "打开 KDE / 桌面系统设置中心",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::OpenSettings },
                ),
                (
                    "sys:taskmgr",
                    "System Monitor 系统监视器",
                    "打开系统监视器查看进程与资源占用",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::OpenTaskManager },
                ),
                (
                    "sys:terminal",
                    "Terminal 终端",
                    "打开系统默认终端模拟器",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::OpenTerminal },
                ),
            ]
        } else {
            [
                (
                    "sys:command_hub",
                    "指令与快捷键速查 Help / 帮助",
                    "输入 ? 或 / 随时查看全部内置指令与自然语言文件筛选技巧",
                    "?",
                    ActionKind::FillQuery { query: "?".into() },
                ),
                (
                    "sys:tomoyo_settings",
                    "Tomoyo 设置中心 Settings",
                    "打开图形化设置中心（主题、快捷键自动录入、语言、Everything、插件市场、检查更新）",
                    "SET",
                    ActionKind::InternalCommand { command: InternalCommandKind::OpenSettingsWindow },
                ),
                (
                    "sys:check_update",
                    "检查更新 Check for Updates",
                    "联网检查 GitHub 最新 Release 版本并查看更新日志",
                    "UPD",
                    ActionKind::InternalCommand { command: InternalCommandKind::CheckForUpdates },
                ),
                (
                    "sys:lock",
                    "Lock Screen 锁屏",
                    "Lock your Windows workstation immediately",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::LockWorkstation },
                ),
                (
                    "sys:sleep",
                    "Sleep 睡眠",
                    "Put computer into low-power sleep mode",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::Sleep },
                ),
                (
                    "sys:recycle",
                    "Empty Recycle Bin 清空回收站",
                    "Permanently clear Windows Recycle Bin",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::EmptyRecycleBin },
                ),
                (
                    "sys:settings",
                    "Windows Settings 系统设置",
                    "Open Windows Settings (ms-settings:)",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::OpenSettings },
                ),
                (
                    "sys:taskmgr",
                    "Task Manager 任务管理器",
                    "Open Windows Task Manager",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::OpenTaskManager },
                ),
                (
                    "sys:terminal",
                    "Terminal 终端",
                    "Open Windows Terminal / PowerShell",
                    "SYS",
                    ActionKind::SystemCommand { command: SystemCommandKind::OpenTerminal },
                ),
            ]
        };

        let commands = specs
            .into_iter()
            .map(|(id, title, subtitle, badge, kind)| SysEntry {
                id,
                title,
                subtitle,
                badge,
                indexed: IndexedText::new(title),
                kind,
            })
            .collect();

        Self {
            commands,
            shortcuts: shortcuts::build_system_shortcuts(),
            plugin_bridge,
            catalog: RwLock::new(plugins_catalog::CatalogIndex::load_local()),
            config,
            updater,
        }
    }
}

impl Provider for SystemProvider {
    fn id(&self) -> &'static str {
        "builtin.system"
    }

    fn name(&self) -> &'static str {
        "System Commands & Diagnostics"
    }

    fn prefixes(&self) -> &'static [&'static str] {
        &[":"]
    }

    fn reload(&self) {
        if let Ok(mut cat) = self.catalog.write() {
            *cat = plugins_catalog::CatalogIndex::load_local();
        }
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let (lang, has_capture, has_ocr) = self
            .config
            .read()
            .map(|c| {
                (
                    c.lang(),
                    c.is_plugin_enabled(PLUGIN_CAPTURE),
                    c.is_plugin_enabled(PLUGIN_OCR),
                )
            })
            .unwrap_or((Lang::Zh, true, true));

        if let Some(attached) = &ctx.attached {
            let mut out = build_super_match_items(
                self.id(),
                attached,
                &ctx.trimmed,
                self.plugin_bridge.as_deref(),
                (has_capture, has_ocr),
                lang,
            );
            if !ctx.trimmed.trim().is_empty()
                && let Some(bridge) = &self.plugin_bridge
            {
                out.extend(plugins_search::query_attached_plugins(
                    self.id(),
                    bridge.as_ref(),
                    &ctx.trimmed,
                    lang,
                ));
                out.extend(plugins_quick::query_attached_quick_entries(
                    self.id(),
                    bridge.as_ref(),
                    &ctx.trimmed,
                    attached,
                    lang,
                ));
            }
            return out;
        }

        let trimmed = ctx.trimmed.as_str();
        if trimmed.starts_with(':') {
            let lower = trimmed.to_lowercase();
            if lower == ":startup" || lower.starts_with(":startup ") {
                let tail = trimmed.get(":startup".len()..).unwrap_or("").trim();
                return startup_items::build_startup_list_items(self.id(), tail, lang);
            }
            return build_diagnostics_items(
                self.id(),
                &lower,
                self.plugin_bridge.as_ref(),
                &self.config,
                &self.updater,
            );
        }
        if command_hub::is_command_hub_query(trimmed) {
            return command_hub::build_command_hub_items(self.id(), trimmed, lang);
        }
        if !matches!(ctx.filter, SearchFilter::All | SearchFilter::Plugin) {
            return Vec::new();
        }

        if ctx.filter == SearchFilter::Plugin {
            let mut out = Vec::new();
            let mut installed_ids = std::collections::HashSet::new();
            if let Some(bridge) = &self.plugin_bridge {
                for p in bridge.search_entries() {
                    installed_ids.insert(p.id.to_ascii_lowercase());
                }
                out.extend(plugins_search::query_installed_plugins(
                    self.id(),
                    bridge.as_ref(),
                    ctx,
                    lang,
                ));
                out.extend(plugins_quick::query_plugin_quick_entries(
                    self.id(),
                    bridge.as_ref(),
                    ctx,
                    lang,
                ));
            }
            if let Ok(cat) = self.catalog.read() {
                out.extend(cat.query_uninstalled(self.id(), &installed_ids, ctx, lang));
            }
            return out;
        }

        if trimmed.is_empty() {
            return Vec::new();
        }

        let mut out: Vec<ResultItem> = self.commands
            .iter()
            .filter_map(|cmd| {
                let s = score_match(trimmed, &cmd.indexed)?;
                Some(ResultItem {
                    id: cmd.id.into(),
                    provider_id: self.id().into(),
                    title: cmd.title.into(),
                    subtitle: cmd.subtitle.into(),
                    category: ResultCategory::System,
                    score: s - 200,
                    icon: IconSpec::Monogram(cmd.badge.into()),
                    badge: Some(cmd.badge.into()),
                    copy_text: None,
                    actions: vec![ActionSpec {
                        id: "exec".into(),
                        label: cmd.title.into(),
                        shortcut: Some("Enter".into()),
                        kind: cmd.kind.clone(),
                    }],
                    preview: None,
                })
            })
            .collect();
        out.extend(shortcuts::query_system_shortcuts(
            self.id(),
            &self.shortcuts,
            trimmed,
            lang,
        ));
        if let Some(bridge) = &self.plugin_bridge {
            let mut installed_ids = std::collections::HashSet::new();
            for p in bridge.search_entries() {
                installed_ids.insert(p.id.to_ascii_lowercase());
            }
            out.extend(plugins_search::query_installed_plugins(
                self.id(),
                bridge.as_ref(),
                ctx,
                lang,
            ));
            out.extend(plugins_quick::query_plugin_quick_entries(
                self.id(),
                bridge.as_ref(),
                ctx,
                lang,
            ));
            if let Ok(cat) = self.catalog.read() {
                out.extend(cat.query_uninstalled(self.id(), &installed_ids, ctx, lang));
            }
        }
        out
    }
}
