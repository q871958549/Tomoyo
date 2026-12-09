//! Plan A (Startup Fast Entry) & Plan B (High-Frequency System Deep-Links Matrix).

use super::startup_items::system_startup_settings_action;
use super::startup_os::{resolve_common_startup_folder, resolve_user_startup_folder};
use tomoyo_core::{
    is_autostart_enabled, score_match, score_match_with_alias, IndexedText, Lang,
};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, ResultCategory, ResultItem,
};

pub struct SystemShortcut {
    id: &'static str,
    title_zh: &'static str,
    title_en: &'static str,
    sub_zh: &'static str,
    sub_en: &'static str,
    badge: &'static str,
    group_zh: &'static str,
    group_en: &'static str,
    command_preview: &'static str,
    indexed_zh: IndexedText,
    indexed_en: IndexedText,
    alias_indexed: IndexedText,
    score_bias: i64,
    min_alias_chars: usize,
    actions: Vec<(&'static str, &'static str, &'static str, ActionKind)>,
}

impl SystemShortcut {
    fn title_idx(&self, lang: Lang) -> &IndexedText {
        if lang == Lang::Zh { &self.indexed_zh } else { &self.indexed_en }
    }
}

fn launch(path: &str, args: Option<&str>) -> ActionKind {
    ActionKind::LaunchPath {
        path: path.to_string(),
        args: args.map(ToString::to_string),
        working_dir: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn entry(
    id: &'static str,
    title_zh: &'static str,
    title_en: &'static str,
    sub_zh: &'static str,
    sub_en: &'static str,
    badge: &'static str,
    aliases: &'static str,
    group_zh: &'static str,
    group_en: &'static str,
    command_preview: &'static str,
    score_bias: i64,
    actions: Vec<(&'static str, &'static str, &'static str, ActionKind)>,
) -> SystemShortcut {
    SystemShortcut {
        id,
        title_zh,
        title_en,
        sub_zh,
        sub_en,
        badge,
        group_zh,
        group_en,
        command_preview,
        indexed_zh: IndexedText::new(title_zh),
        indexed_en: IndexedText::new(title_en),
        alias_indexed: IndexedText::new(aliases),
        score_bias,
        min_alias_chars: 2,
        actions,
    }
}

pub fn build_system_shortcuts() -> Vec<SystemShortcut> {
    let user_dir = resolve_user_startup_folder();
    let common_dir = resolve_common_startup_folder();
    let mut out = vec![
        entry(
            "sys:startup_apps",
            if cfg!(target_os = "linux") { "开机启动项 · Startup & Autostart Settings" } else { "开机启动项 · Windows Startup Apps" },
            if cfg!(target_os = "linux") { "Startup & Autostart Settings" } else { "Windows Startup Apps" },
            if cfg!(target_os = "linux") { "打开桌面环境开机自启设置 (kcm_autostart) · Tab 查看本机启动项" } else { "直达 Windows 设置「应用 → 启动」(ms-settings:startupapps) · Tab 查看列表/目录" },
            if cfg!(target_os = "linux") { "Open desktop autostart settings · Tab for item inspector" } else { "Open Windows Startup Apps (ms-settings:startupapps) · Tab for list/folders" },
            "BOOT",
            "启动项 开机启动 开机自启 自启动 启动应用 startup startupapps autostart boot qdx kjzd kjqd ms-settings:startupapps taskmgr",
            "启动与自启",
            "Startup & Boot",
            if cfg!(target_os = "linux") { "systemsettings kcm_autostart" } else { "ms-settings:startupapps" },
            0,
            if cfg!(target_os = "linux") {
                vec![
                    ("open", "打开开机启动设置", "Open Startup Settings", system_startup_settings_action()),
                    ("list", "浏览本机开机启动项列表 (:startup)", "Browse Startup Items (:startup)", ActionKind::FillQuery { query: ":startup ".into() }),
                    ("user_dir", "打开用户 Autostart 目录", "Open ~/.config/autostart", launch(&user_dir, None)),
                ]
            } else {
                vec![
                    ("open", "打开 Windows 启动应用设置", "Open Windows Startup Apps", launch("ms-settings:startupapps", None)),
                    ("list", "浏览本机开机启动项列表 (:startup)", "Browse Startup Items (:startup)", ActionKind::FillQuery { query: ":startup ".into() }),
                    ("user_dir", "打开用户启动文件夹", "Open User Startup Folder", launch(&user_dir, None)),
                    ("common_dir", "打开公共启动文件夹", "Open Common Startup Folder", launch(&common_dir, None)),
                    ("taskmgr", "打开任务管理器「启动应用」", "Open Task Manager Startup Tab", launch("taskmgr.exe", Some("/0 /startup"))),
                ]
            },
        ),
        entry(
            "sys:startup_list",
            "开机启动项列表 · Startup Items (:startup)",
            "Local Startup Items Inspector (:startup)",
            "按需实时列出 Run / StartupApproved / 启动目录全部条目与启用状态（支持开关切换）",
            "Inspect Run / StartupApproved / Startup folder items & toggle state live",
            "LIST",
            "启动项列表 启动项 开机启动 自启列表 自启 启动程序 startup list inspector :startup qdx qdxlb",
            "启动与自启",
            "Startup & Boot",
            ":startup",
            -200,
            vec![
                ("inspect", "浏览并筛选全部启动项 (:startup)", "Inspect & Filter Startup Items", ActionKind::FillQuery { query: ":startup ".into() }),
                ("sys_set", "打开系统启动应用设置", "Open System Startup Apps", system_startup_settings_action()),
                ("user_dir", "打开用户启动文件夹", "Open User Startup Folder", launch(&user_dir, None)),
            ],
        ),
        entry(
            "sys:startup_folder",
            "开机启动文件夹 · Startup Folder",
            "Startup Folder",
            "打开当前用户启动目录（放入 .lnk / 脚本即开机自动执行）· Tab 打开公共目录",
            "Open user Startup folder (drop shortcuts or scripts to run at login)",
            "DIR",
            "启动文件夹 启动目录 启动项 开机启动目录 开机启动 shell:startup startup folder common startup qdwjj qdml qdx",
            "启动与自启",
            "Startup & Boot",
            if cfg!(target_os = "linux") { "~/.config/autostart" } else { "shell:startup" },
            -400,
            vec![
                ("open_user", "打开用户启动文件夹", "Open User Startup Folder", launch(&user_dir, None)),
                ("open_common", "打开公共启动文件夹", "Open Common Startup Folder", launch(&common_dir, None)),
                ("copy_user", "复制用户启动目录路径", "Copy Startup Folder Path", ActionKind::CopyText { text: user_dir.clone(), paste_immediately: false }),
                ("sys_set", "打开系统启动应用设置", "Open System Startup Apps", system_startup_settings_action()),
            ],
        ),
    ];

    if cfg!(target_os = "linux") {
        out.extend([
            entry("sys:display", "显示与缩放设置 · Display Settings", "Display Settings", "打开显示器分辨率与缩放配置", "Configure displays, resolution & scaling", "SYS", "显示 分辨率 缩放 display monitor screen kcm_kscreen", "系统设置", "System Settings", "systemsettings kcm_kscreen", -350, vec![("open", "打开显示设置", "Open Display Settings", launch("systemsettings", Some("kcm_kscreen")))]),
            entry("sys:network", "网络设置 · Network Settings", "Network Settings", "打开网络与 Wi-Fi 连接管理", "Open Network & Wi-Fi settings", "SYS", "网络 wifi 以太网 代理 network kcm_networkmanagement", "系统设置", "System Settings", "systemsettings kcm_networkmanagement", -350, vec![("open", "打开网络设置", "Open Network Settings", launch("systemsettings", Some("kcm_networkmanagement")))]),
            entry("sys:bluetooth", "蓝牙与设备 · Bluetooth Settings", "Bluetooth Settings", "打开蓝牙配对与设备管理", "Open Bluetooth devices panel", "SYS", "蓝牙 设备 bluetooth kcm_bluetooth", "系统设置", "System Settings", "systemsettings kcm_bluetooth", -350, vec![("open", "打开蓝牙设置", "Open Bluetooth Settings", launch("systemsettings", Some("kcm_bluetooth")))]),
            entry("sys:sound", "声音与音频设置 · Audio Settings", "Audio Settings", "打开音频输入输出与音量设置", "Configure sound output and microphone", "SYS", "声音 音频 音量 麦克风 sound audio pulseaudio", "系统设置", "System Settings", "systemsettings kcm_pulseaudio", -350, vec![("open", "打开声音设置", "Open Sound Settings", launch("systemsettings", Some("kcm_pulseaudio")))]),
            entry("sys:power", "电源与休眠设置 · Power Settings", "Power Settings", "打开电源管理与屏幕休眠配置", "Configure power & sleep settings", "SYS", "电源 睡眠 休眠 power sleep battery", "系统设置", "System Settings", "systemsettings kcm_powerdevilprofilesconfig", -350, vec![("open", "打开电源设置", "Open Power Settings", launch("systemsettings", Some("kcm_powerdevilprofilesconfig")))]),
        ]);
    } else {
        out.extend([
            entry("sys:apps_features", "已安装的应用 / 卸载程序 · Installed Apps", "Installed Apps & Uninstall", "直达 Windows 应用与功能列表 (ms-settings:appsfeatures) · Tab 打开经典卸载", "Open Windows Installed Apps · Tab for appwiz.cpl", "APP", "卸载程序 应用与功能 已安装应用 uninstall appsfeatures appwiz xzcx yyzgn", "系统设置", "System Settings", "ms-settings:appsfeatures", -350, vec![("open", "打开已安装应用", "Open Installed Apps", launch("ms-settings:appsfeatures", None)), ("appwiz", "打开经典「程序和功能」(appwiz.cpl)", "Open Classic Programs (appwiz.cpl)", launch("appwiz.cpl", None))]),
            entry("sys:env_vars", "系统环境变量 · Environment Variables", "Environment Variables", "直接打开用户与系统环境变量编辑窗口 (EditEnvironmentVariables)", "Open Windows Environment Variables editor", "ENV", "环境变量 path 系统变量 用户变量 environment variables sysdm hjbl", "系统工具", "Admin Tools", "rundll32 sysdm.cpl,EditEnvironmentVariables", -350, vec![("open", "打开环境变量窗口", "Open Environment Variables", launch("rundll32.exe", Some("sysdm.cpl,EditEnvironmentVariables"))), ("sysdm", "打开系统属性 (sysdm.cpl)", "Open System Properties", launch("sysdm.cpl", None))]),
            entry("sys:devmgmt", "设备管理器 · Device Manager", "Device Manager", "查看硬件设备、驱动状态与端口 (devmgmt.msc)", "Open Windows Device Manager (devmgmt.msc)", "SYS", "设备管理器 驱动 硬件 串口 device manager devmgmt sbglq", "系统工具", "Admin Tools", "devmgmt.msc", -350, vec![("open", "打开设备管理器", "Open Device Manager", launch("devmgmt.msc", None))]),
            entry("sys:services", "系统服务管理 · Windows Services", "Windows Services", "启动、停止或配置 Windows 后台服务 (services.msc)", "Open Windows Services console (services.msc)", "SVC", "服务 系统服务 后台服务 services msc fw", "系统工具", "Admin Tools", "services.msc", -350, vec![("open", "打开服务管理器", "Open Services", launch("services.msc", None))]),
            entry("sys:diskmgmt", "磁盘管理 · Disk Management", "Disk Management", "管理磁盘分区、卷与盘符 (diskmgmt.msc)", "Open Windows Disk Management (diskmgmt.msc)", "DISK", "磁盘管理 分区 硬盘 卷 disk management diskmgmt cpgl", "系统工具", "Admin Tools", "diskmgmt.msc", -350, vec![("open", "打开磁盘管理", "Open Disk Management", launch("diskmgmt.msc", None))]),
            entry("sys:network", "网络与 Internet 设置 · Network Settings", "Network & Internet Settings", "直达网络状态设置 (ms-settings:network-status) · Tab 打开网络连接 (ncpa.cpl)", "Open Network & Internet · Tab for ncpa.cpl", "NET", "网络设置 网络连接 网卡 wifi 代理 proxy network ncpa wl", "系统设置", "System Settings", "ms-settings:network-status", -350, vec![("open", "打开网络设置", "Open Network Settings", launch("ms-settings:network-status", None)), ("ncpa", "打开网络连接适配器 (ncpa.cpl)", "Open Network Connections (ncpa.cpl)", launch("ncpa.cpl", None))]),
            entry("sys:bluetooth", "蓝牙与设备 · Bluetooth & Devices", "Bluetooth & Devices", "直达蓝牙与外设配对管理 (ms-settings:bluetooth)", "Open Windows Bluetooth & Devices", "BT", "蓝牙 设备 耳机 鼠标 bluetooth devices ly", "系统设置", "System Settings", "ms-settings:bluetooth", -350, vec![("open", "打开蓝牙与设备", "Open Bluetooth & Devices", launch("ms-settings:bluetooth", None))]),
            entry("sys:display", "显示与分辨率设置 · Display Settings", "Display Settings", "调整显示器分辨率、DPI 缩放与多屏排列 (ms-settings:display)", "Open Windows Display Settings", "DSP", "显示设置 分辨率 缩放 刷新率 多屏 display monitor hdr xssz", "系统设置", "System Settings", "ms-settings:display", -350, vec![("open", "打开显示设置", "Open Display Settings", launch("ms-settings:display", None))]),
            entry("sys:sound", "声音与音频设备 · Sound Settings", "Sound Settings", "调整输入输出设备与系统音量 (ms-settings:sound) · Tab 打开经典面板", "Open Windows Sound Settings · Tab for mmsys.cpl", "SND", "声音设置 音频 扬声器 麦克风 sound audio mmsys sy", "系统设置", "System Settings", "ms-settings:sound", -350, vec![("open", "打开声音设置", "Open Sound Settings", launch("ms-settings:sound", None)), ("mmsys", "打开经典声音面板 (mmsys.cpl)", "Open Classic Sound Panel (mmsys.cpl)", launch("mmsys.cpl", None))]),
            entry("sys:win_update", "Windows 更新 · Windows Update", "Windows Update", "检查并安装 Windows 系统更新与补丁 (ms-settings:windowsupdate)", "Open Windows Update settings", "UPD", "windows 更新 系统更新 补丁 windowsupdate gx", "系统设置", "System Settings", "ms-settings:windowsupdate", -350, vec![("open", "打开 Windows 更新", "Open Windows Update", launch("ms-settings:windowsupdate", None))]),
            entry("sys:default_apps", "默认应用设置 · Default Apps", "Default Apps", "更改默认浏览器、编辑器与文件关联 (ms-settings:defaultapps)", "Open Windows Default Apps settings", "DEF", "默认应用 默认浏览器 文件关联 defaultapps mryy", "系统设置", "System Settings", "ms-settings:defaultapps", -350, vec![("open", "打开默认应用", "Open Default Apps", launch("ms-settings:defaultapps", None))]),
            entry("sys:power_sleep", "电源与睡眠设置 · Power & Sleep", "Power & Sleep", "配置息屏时间、电源计划与高性能模式 (ms-settings:powersleep)", "Open Power & Sleep · Tab for powercfg.cpl", "PWR", "电源 睡眠 休眠 电源计划 power sleep powercfg dy", "系统设置", "System Settings", "ms-settings:powersleep", -350, vec![("open", "打开电源与睡眠", "Open Power & Sleep", launch("ms-settings:powersleep", None)), ("pwr", "打开经典电源选项 (powercfg.cpl)", "Open Power Options (powercfg.cpl)", launch("powercfg.cpl", None))]),
            entry("sys:storage", "存储与空间清理 · Storage Sense", "Storage Settings", "查看磁盘占用与存储感知清理 (ms-settings:storagesense)", "Open Windows Storage settings", "DSK", "存储 空间清理 磁盘空间 storage cleanup cc", "系统设置", "System Settings", "ms-settings:storagesense", -350, vec![("open", "打开存储设置", "Open Storage Settings", launch("ms-settings:storagesense", None))]),
        ]);
    }
    out
}

pub fn query_system_shortcuts(
    provider_id: &str,
    catalog: &[SystemShortcut],
    query: &str,
    lang: Lang,
) -> Vec<ResultItem> {
    let trimmed = query.trim();
    let q_chars = trimmed.chars().count();
    if q_chars == 0 || (q_chars < 2 && trimmed.is_ascii()) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for sc in catalog {
        let title_idx = sc.title_idx(lang);
        let Some(s) = (if q_chars >= sc.min_alias_chars {
            score_match_with_alias(trimmed, title_idx, Some(&sc.alias_indexed))
        } else {
            score_match(trimmed, title_idx)
        }) else {
            continue;
        };
        let base_score = s - 150 + sc.score_bias;
        let actions: Vec<ActionSpec> = sc
            .actions
            .iter()
            .enumerate()
            .map(|(idx, (id, lzh, len, kind))| ActionSpec {
                id: (*id).into(),
                label: lang.pick(lzh, len).into(),
                shortcut: (idx == 0).then(|| "Enter".into()),
                kind: kind.clone(),
            })
            .collect();
        let title = lang.pick(sc.title_zh, sc.title_en);
        let subtitle = lang.pick(sc.sub_zh, sc.sub_en);
        out.push(ResultItem {
            id: sc.id.into(),
            provider_id: provider_id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            category: ResultCategory::System,
            score: base_score,
            icon: IconSpec::Monogram(sc.badge.into()),
            badge: Some(sc.badge.into()),
            copy_text: Some(sc.command_preview.into()),
            actions,
            preview: Some(PreviewSpec::KeyValue {
                title: title.into(),
                entries: vec![
                    (lang.pick("功能分组", "Group").into(), lang.pick(sc.group_zh, sc.group_en).into()),
                    (lang.pick("执行目标", "Target").into(), sc.command_preview.into()),
                    (lang.pick("说明", "Details").into(), subtitle.into()),
                ],
            }),
        });
    }

    let tomoyo_idx = IndexedText::new("Tomoyo 开机自启 Autostart Launch at Login");
    let tomoyo_alias = IndexedText::new("tomoyo 开机启动 启动项 自启 自启动 开机自启 autostart startup launch at login qdx kjzq zq :autostart");
    let tomoyo_hit = if q_chars >= 2 {
        score_match_with_alias(query, &tomoyo_idx, Some(&tomoyo_alias))
    } else {
        score_match(query, &tomoyo_idx)
    }
    .map(|s| s - 150 - 520);
    if let Some(score) = tomoyo_hit {
        let on = is_autostart_enabled();
        let title = match lang {
            Lang::Zh => format!("Tomoyo 开机自启（当前：{}）", if on { "已开启" } else { "未开启" }),
            Lang::En => format!("Tomoyo Autostart (Current: {})", if on { "Enabled" } else { "Disabled" }),
        };
        let subtitle = match lang {
            Lang::Zh => format!("切换 Tomoyo 自身开机静默自启（不影响其他软件）· 点击或回车立即{}", if on { "关闭" } else { "开启" }),
            Lang::En => format!("Toggle Tomoyo launch at login · Enter to {}", if on { "disable" } else { "enable" }),
        };
        out.push(ResultItem {
            id: "sys:tomoyo_autostart".into(),
            provider_id: provider_id.into(),
            title: title.clone(),
            subtitle: subtitle.clone(),
            category: ResultCategory::System,
            score,
            icon: IconSpec::Monogram("RUN".into()),
            badge: Some(if on { lang.pick("已开启", "ON") } else { lang.pick("未开启", "OFF") }.into()),
            copy_text: None,
            actions: vec![
                ActionSpec {
                    id: "toggle".into(),
                    label: if on { lang.pick("关闭 Tomoyo 开机自启", "Disable Tomoyo Autostart") } else { lang.pick("开启 Tomoyo 开机自启", "Enable Tomoyo Autostart") }.into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::InternalCommand { command: InternalCommandKind::ToggleAutostart },
                },
                ActionSpec {
                    id: "inspect_all".into(),
                    label: lang.pick("查看本机全部开机启动项 (:startup)", "Inspect All Startup Items (:startup)").into(),
                    shortcut: None,
                    kind: ActionKind::FillQuery { query: ":startup ".into() },
                },
            ],
            preview: Some(PreviewSpec::KeyValue {
                title,
                entries: vec![
                    (lang.pick("当前状态", "Status").into(), if on { lang.pick("已开启", "Enabled") } else { lang.pick("未开启", "Disabled") }.into()),
                    (lang.pick("作用范围", "Scope").into(), lang.pick("仅控制 Tomoyo 启动器自身", "Tomoyo Launcher only").into()),
                    (lang.pick("实现机制", "Mechanism").into(), if cfg!(target_os = "linux") { "~/.config/autostart" } else { "Task Scheduler TomoyoAutostart / HKCU Run" }.into()),
                ],
            }),
        });
    }
    out
}
