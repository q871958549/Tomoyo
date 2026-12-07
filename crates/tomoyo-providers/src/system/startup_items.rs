//! Plan C UI builder & filter engine for the on-demand `:startup` inspector.

use super::startup_os::{
    enumerate_startup_entries, resolve_common_startup_folder, resolve_user_startup_folder,
    StartupEntry, StartupSource, StartupStatus,
};
use chrono::{DateTime, FixedOffset};
use tomoyo_core::{score_match, IndexedText, Lang};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, ResultCategory, ResultItem,
};

fn act(id: &str, label: &str, shortcut: Option<&str>, kind: ActionKind) -> ActionSpec {
    ActionSpec {
        id: id.into(),
        label: label.into(),
        shortcut: shortcut.map(ToString::to_string),
        kind,
    }
}

pub fn system_startup_settings_action() -> ActionKind {
    if cfg!(target_os = "linux") {
        ActionKind::LaunchPath {
            path: "systemsettings".into(),
            args: Some("kcm_autostart".into()),
            working_dir: None,
        }
    } else {
        ActionKind::LaunchPath { path: "ms-settings:startupapps".into(), args: None, working_dir: None }
    }
}

pub fn build_startup_list_items(provider_id: &str, filter: &str, lang: Lang) -> Vec<ResultItem> {
    let entries = enumerate_startup_entries();
    let total = entries.len();
    let enabled = entries.iter().filter(|e| e.is_enabled()).count();
    let disabled = total.saturating_sub(enabled);
    let missing = entries.iter().filter(|e| !e.exe_exists && e.exe_path.is_some()).count();

    let mut out = Vec::new();
    let kw = filter.trim().to_lowercase();
    if kw.is_empty() || "summary total 汇总 统计 全部 启动项".contains(&kw) {
        out.push(build_summary_item(provider_id, &entries, total, enabled, disabled, missing, lang));
    }

    for (idx, (entry, bonus)) in filter_startup_entries(&entries, filter, lang).into_iter().enumerate() {
        out.push(build_entry_item(provider_id, entry, idx, bonus, lang));
    }
    out
}

pub fn filter_startup_entries<'a>(
    entries: &'a [StartupEntry],
    filter: &str,
    lang: Lang,
) -> Vec<(&'a StartupEntry, i64)> {
    let tokens: Vec<String> = filter
        .split_whitespace()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if tokens.is_empty() {
        return entries.iter().map(|e| (e, 0)).collect();
    }

    let mut matched = Vec::new();
    for entry in entries {
        let hay_text = format!("{} {} {} {}", entry.name, entry.command, entry.source.code(), entry.source.label(lang));
        let hay_idx = IndexedText::new(&hay_text);
        let mut score_sum = 0i64;
        let mut all_ok = true;

        for tok in &tokens {
            let token_ok = match tok.as_str() {
                "enabled" | "on" | "启用" | "已启用" => entry.is_enabled(),
                "disabled" | "off" | "禁用" | "已禁用" => !entry.is_enabled(),
                "missing" | "缺失" | "无效" => !entry.exe_exists && entry.exe_path.is_some(),
                "hkcu" | "用户" | "user" => matches!(
                    entry.source,
                    StartupSource::HkcuRun
                        | StartupSource::HkcuRunOnce
                        | StartupSource::UserStartupFolder
                        | StartupSource::LinuxUserAutostart
                ),
                "hklm" | "系统" | "machine" | "system" => matches!(
                    entry.source,
                    StartupSource::HklmRun
                        | StartupSource::HklmRun32
                        | StartupSource::CommonStartupFolder
                        | StartupSource::LinuxSystemAutostart
                ),
                "folder" | "目录" | "文件夹" => matches!(
                    entry.source,
                    StartupSource::UserStartupFolder | StartupSource::CommonStartupFolder
                ),
                "task" | "任务" => matches!(entry.source, StartupSource::TomoyoTask),
                other => match score_match(other, &hay_idx) {
                    Some(s) => {
                        score_sum += s;
                        true
                    }
                    None => false,
                },
            };
            if !token_ok {
                all_ok = false;
                break;
            }
        }
        if all_ok {
            matched.push((entry, score_sum));
        }
    }
    matched
}

fn build_summary_item(
    provider_id: &str,
    entries: &[StartupEntry],
    total: usize,
    enabled: usize,
    disabled: usize,
    missing: usize,
    lang: Lang,
) -> ResultItem {
    let hkcu_cnt = entries.iter().filter(|e| matches!(e.source, StartupSource::HkcuRun | StartupSource::HkcuRunOnce | StartupSource::LinuxUserAutostart)).count();
    let hklm_cnt = entries.iter().filter(|e| matches!(e.source, StartupSource::HklmRun | StartupSource::HklmRun32 | StartupSource::LinuxSystemAutostart)).count();
    let folder_cnt = entries.iter().filter(|e| matches!(e.source, StartupSource::UserStartupFolder | StartupSource::CommonStartupFolder)).count();
    let title = match lang {
        Lang::Zh => format!("本机开机启动项 · 共 {total} 项（已启用 {enabled} · 已禁用 {disabled}）"),
        Lang::En => format!("Startup Items · {total} Total ({enabled} Enabled · {disabled} Disabled)"),
    };
    let mut actions = vec![
        act("open_sys_startup", lang.pick("打开系统启动应用设置", "Open System Startup Apps"), Some("Enter"), system_startup_settings_action()),
        act("open_user_startup", lang.pick("打开用户启动文件夹", "Open User Startup Folder"), None, ActionKind::LaunchPath { path: resolve_user_startup_folder(), args: None, working_dir: None }),
        act("open_common_startup", lang.pick("打开公共启动文件夹", "Open Common Startup Folder"), None, ActionKind::LaunchPath { path: resolve_common_startup_folder(), args: None, working_dir: None }),
    ];
    if cfg!(windows) {
        actions.push(act(
            "open_taskmgr_startup",
            lang.pick("打开任务管理器「启动应用」", "Open Task Manager Startup"),
            None,
            ActionKind::LaunchPath { path: "taskmgr.exe".into(), args: Some("/0 /startup".into()), working_dir: None },
        ));
    }
    actions.push(act(
        "refresh_startup",
        lang.pick("刷新启动项列表", "Refresh Startup List"),
        None,
        ActionKind::InternalCommand { command: InternalCommandKind::RefreshQuery },
    ));

    ResultItem {
        id: "startup:summary".into(),
        provider_id: provider_id.into(),
        title,
        subtitle: lang
            .pick(
                "输入关键词筛选（软件名 / 已启用 / 已禁用 / 缺失 / hkcu / folder）· 回车直达系统设置",
                "Filter by name, enabled, disabled, missing, hkcu, folder · Enter for System Startup",
            )
            .into(),
        category: ResultCategory::System,
        score: 10_500,
        icon: IconSpec::Monogram("BOOT".into()),
        badge: Some(format!("{enabled}/{total}")),
        copy_text: None,
        actions,
        preview: Some(PreviewSpec::KeyValue {
            title: lang.pick("开机启动项分布概览", "Startup Breakdown").into(),
            entries: vec![
                (lang.pick("已启用", "Enabled").into(), enabled.to_string()),
                (lang.pick("已禁用", "Disabled").into(), disabled.to_string()),
                (lang.pick("路径缺失", "Missing Target").into(), missing.to_string()),
                (lang.pick("用户 Run / 自启", "User Run / Autostart").into(), hkcu_cnt.to_string()),
                (lang.pick("本机 HKLM / 系统", "Machine / System").into(), hklm_cnt.to_string()),
                (lang.pick("启动文件夹", "Startup Folders").into(), folder_cnt.to_string()),
                (lang.pick("快捷筛选词", "Filter Tokens").into(), "已启用 · 已禁用 · 缺失 · hkcu · hklm · folder".into()),
            ],
        }),
    }
}

fn format_status(status: StartupStatus, lang: Lang) -> String {
    match status {
        StartupStatus::Enabled => lang.pick("已启用", "Enabled").into(),
        StartupStatus::Disabled { since_utc_secs: Some(ts) } => {
            let dt = DateTime::from_timestamp(ts, 0)
                .and_then(|u| FixedOffset::east_opt(8 * 3600).map(|tz| u.with_timezone(&tz)))
                .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                .unwrap_or_else(|| ts.to_string());
            match lang {
                Lang::Zh => format!("已禁用（{dt}）"),
                Lang::En => format!("Disabled ({dt})"),
            }
        }
        StartupStatus::Disabled { since_utc_secs: None } => lang.pick("已禁用", "Disabled").into(),
    }
}

fn build_entry_item(
    provider_id: &str,
    entry: &StartupEntry,
    idx: usize,
    bonus: i64,
    lang: Lang,
) -> ResultItem {
    let missing = !entry.exe_exists && entry.exe_path.is_some();
    let badge = if missing {
        lang.pick("路径缺失", "MISSING")
    } else if entry.is_enabled() {
        lang.pick("已启用", "ON")
    } else {
        lang.pick("已禁用", "OFF")
    };
    let src_lbl = entry.source.label(lang);
    let subtitle = if missing {
        format!("[{src_lbl}] {} · ⚠ {}", entry.command, lang.pick("目标文件不存在", "Missing file"))
    } else {
        format!("[{src_lbl}] {}", entry.command)
    };
    let icon = match entry.exe_path.as_deref() {
        Some(p) if entry.exe_exists => IconSpec::ShellPath(p.to_string()),
        _ => IconSpec::Monogram(if entry.is_enabled() { "RUN" } else { "OFF" }.into()),
    };

    let mut actions = Vec::new();
    if entry.is_tomoyo {
        let lbl = if entry.is_enabled() {
            lang.pick("关闭 Tomoyo 开机自启", "Disable Tomoyo Autostart")
        } else {
            lang.pick("开启 Tomoyo 开机自启", "Enable Tomoyo Autostart")
        };
        actions.push(act("toggle_tomoyo", lbl, Some("Enter"), ActionKind::InternalCommand { command: InternalCommandKind::ToggleAutostart }));
    } else if entry.source.supports_toggle() {
        let next = !entry.is_enabled();
        let lbl = if next {
            lang.pick("启用此开机启动项", "Enable Startup Item")
        } else {
            lang.pick("禁用此开机启动项", "Disable Startup Item")
        };
        actions.push(act(
            "toggle_item",
            lbl,
            Some("Enter"),
            ActionKind::InternalCommand {
                command: InternalCommandKind::ToggleStartupItem {
                    source: entry.source.code().into(),
                    name: entry.toggle_key().into(),
                    enable: next,
                },
            },
        ));
    }
    if let Some(exe) = entry.exe_path.as_deref().filter(|_| entry.exe_exists) {
        let sc = actions.is_empty().then_some("Enter");
        actions.push(act("reveal", lang.pick("打开目标文件所在位置", "Reveal Executable"), sc, ActionKind::RevealInExplorer { path: exe.into() }));
    }
    let sc_sys = actions.is_empty().then_some("Enter");
    actions.push(act("open_sys", lang.pick("打开系统启动应用设置", "Open System Startup Apps"), sc_sys, system_startup_settings_action()));
    actions.push(act("copy_cmd", lang.pick("复制启动命令", "Copy Launch Command"), None, ActionKind::CopyText { text: entry.command.clone(), paste_immediately: false }));
    actions.push(act("copy_loc", lang.pick("复制注册表 / 目录位置", "Copy Source Location"), None, ActionKind::CopyText { text: entry.location.clone(), paste_immediately: false }));

    let target_desc = match (&entry.exe_path, entry.exe_exists) {
        (Some(p), true) => p.clone(),
        (Some(p), false) => format!("{p} ({})", lang.pick("未找到", "Missing")),
        (None, _) => "-".into(),
    };
    ResultItem {
        id: format!("startup:{}:{}", entry.source.code(), entry.toggle_key()),
        provider_id: provider_id.into(),
        title: entry.name.clone(),
        subtitle,
        category: ResultCategory::System,
        score: (9_800 - idx as i64 * 12) + bonus,
        icon,
        badge: Some(badge.into()),
        copy_text: Some(entry.command.clone()),
        actions,
        preview: Some(PreviewSpec::KeyValue {
            title: entry.name.clone(),
            entries: vec![
                (lang.pick("状态", "Status").into(), format_status(entry.status, lang)),
                (lang.pick("来源", "Source").into(), src_lbl.into()),
                (lang.pick("作用域", "Scope").into(), entry.source.scope_label(lang).into()),
                (lang.pick("目标路径", "Target").into(), target_desc),
                (lang.pick("启动命令", "Command").into(), entry.command.clone()),
                (lang.pick("存储位置", "Location").into(), entry.location.clone()),
            ],
        }),
    }
}
