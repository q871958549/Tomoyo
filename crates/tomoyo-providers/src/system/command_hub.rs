//! Zero-friction `?` / `？` / `/` scenario-grouped command & shortcut discovery hub.

use tomoyo_core::{score_match, IndexedText, Lang};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PreviewSpec, ResultCategory, ResultItem,
};

struct HubEntry {
    id: &'static str,
    group_zh: &'static str,
    group_en: &'static str,
    trigger: &'static str,
    title_zh: &'static str,
    title_en: &'static str,
    sub_zh: &'static str,
    sub_en: &'static str,
    badge: &'static str,
    aliases: &'static str,
    action: ActionKind,
}

pub(super) fn is_command_hub_query(trimmed: &str) -> bool {
    trimmed.starts_with('?')
        || trimmed.starts_with('？')
        || (trimmed.starts_with('/') && !trimmed[1..].contains('/'))
}

fn fill_act(id: &'static str, zh_lbl: &'static str, en_lbl: &'static str, q: &str, sc: Option<&'static str>, lang: Lang) -> ActionSpec {
    ActionSpec {
        id: id.into(),
        label: lang.pick(zh_lbl, en_lbl).into(),
        shortcut: sc.map(Into::into),
        kind: ActionKind::FillQuery { query: q.into() },
    }
}

fn cheat_sheet_preview(lang: Lang, group: &str) -> PreviewSpec {
    let zh = lang == Lang::Zh;
    PreviewSpec::KeyValue {
        title: if zh {
            format!("Tomoyo 快捷操作速查 · {group}")
        } else {
            format!("Tomoyo Quick Guide · {group}")
        },
        entries: vec![
            ("Enter".into(), lang.pick("直接执行或填入指令", "Run or Fill Command").into()),
            ("Tab / Ctrl+K".into(), lang.pick("展开更多动作菜单", "Open Action Menu").into()),
            ("Ctrl + E".into(), lang.pick("在独立窗口打开工作台", "Open Standalone Workbench").into()),
            ("Ctrl + P".into(), lang.pick("开关右侧实时预览", "Toggle Preview Pane").into()),
            ("Ctrl + ,".into(), lang.pick("打开设置中心", "Open Settings Center").into()),
            ("/  或  ?".into(), lang.pick("随时唤出本指令速查", "Open Command Hub").into()),
        ],
    }
}

#[allow(clippy::too_many_arguments)]
fn scenario_card(
    id: &'static str,
    provider_id: &str,
    score: i64,
    title: &str,
    subtitle: &str,
    mono: &str,
    badge: &str,
    actions: Vec<ActionSpec>,
    prev_title: &str,
    entries: &[(&str, &str)],
) -> ResultItem {
    ResultItem {
        id: id.into(),
        provider_id: provider_id.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        category: ResultCategory::System,
        score,
        icon: IconSpec::Monogram(mono.into()),
        badge: Some(badge.into()),
        copy_text: None,
        actions,
        preview: Some(PreviewSpec::KeyValue {
            title: prev_title.into(),
            entries: entries.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect(),
        }),
    }
}

fn build_scenario_group_cards(provider_id: &str, lang: Lang) -> Vec<ResultItem> {
    vec![
        scenario_card(
            "hub:group:tools", provider_id, 9_940,
            lang.pick("高频工具  ·  截图 / 剪贴板 / 翻译 / 便签", "Daily Tools  ·  Capture / Clipboard / Translate / Notes"),
            lang.pick("截图贴图 (cap) · 剪贴板历史 (cb) · 划词翻译 (tr) · 随手便签 (note) — 按 Tab 选择直达", "Capture (cap) · Clipboard (cb) · Translate (tr) · Notes (note) — Press Tab to jump"),
            lang.pick("高频", "TOP"), lang.pick("高频工具", "Daily Tools"),
            vec![
                fill_act("cap", "截图与桌面贴图 (cap)", "Screenshot & Pin (cap)", "cap", Some("Enter"), lang),
                fill_act("cb", "查看剪贴板历史 (cb )", "Clipboard History (cb )", "cb ", Some("Ctrl+Enter"), lang),
                fill_act("tr", "多源划词翻译 (tr )", "Multi-Engine Translate (tr )", "tr ", Some("Shift+Enter"), lang),
                fill_act("note", "随手记便签 (note )", "Quick Markdown Notes (note )", "note ", None, lang),
            ],
            lang.pick("高频工具场景速查", "Daily Tools Quick Start"),
            &[
                ("cap", lang.pick("智能区域截图、标注、长截图与桌面贴图", "Region capture, annotate, scroll & desktop pin")),
                ("cb ", lang.pick("搜索最近复制的文字与图片（Ctrl+E 打开工作台）", "Search copied text & images (Ctrl+E for workbench)")),
                ("tr ", lang.pick("输入 tr <文字> 多引擎对照翻译", "Type tr <text> for multi-engine translation")),
                ("note ", lang.pick("输入 note <内容> 秒记本地 Markdown 便签", "Type note <text> to save a local Markdown note")),
            ],
        ),
        scenario_card(
            "hub:group:search", provider_id, 9_920,
            lang.pick("精准搜索  ·  找文件 / 文档筛选 / 计算换算", "Smart Search  ·  Files / Doc Filter / Calculator"),
            lang.pick("找本机文件 (f ) · 筛选文档 (@pdf) · 即时计算换算 (= ) — 按 Tab 选择直达", "Find files (f ) · Filter docs (@pdf) · Instant calculator (= ) — Press Tab to jump"),
            lang.pick("搜索", "FIND"), lang.pick("精准搜索", "Smart Search"),
            vec![
                fill_act("file", "找本机文件 (f )", "Find Local Files (f )", "f ", Some("Enter"), lang),
                fill_act("pdf", "按类型筛选文档 (f @pdf )", "Filter PDF & Office Docs (f @pdf )", "f @pdf ", Some("Ctrl+Enter"), lang),
                fill_act("calc", "即时计算与换算 (= )", "Calculator & Conversions (= )", "= ", Some("Shift+Enter"), lang),
                fill_act("win", "切换已打开窗口 (w )", "Switch Open Windows (w )", "w ", None, lang),
            ],
            lang.pick("精准搜索场景速查", "Smart Search Examples"),
            &[
                ("f 今天 合同", lang.pick("直接用日常口语按时间、大小、目录找文件", "Find files by date, size, or folder in plain words")),
                ("f @pdf / @excel", lang.pick("按文档、表格、演示稿、图片类型秒筛", "Filter instantly by PDF, Excel, PPT, or images")),
                ("= 128 * 64", lang.pick("算术表达式、进制转换与单位换算", "Math expressions, hex/binary & unit conversions")),
                ("w 浏览器", lang.pick("按标题模糊搜索并激活已打开的窗口", "Fuzzy-find and focus any open desktop window")),
            ],
        ),
        scenario_card(
            "hub:group:auto", provider_id, 9_900,
            lang.pick("自动化与设置  ·  工作流 / 短语 / 设置中心 / 检查更新", "Automation & Settings  ·  Flows / Snippets / Settings / Update"),
            lang.pick("一键工作流 (flow ) · 快捷短语 (snip ) · 设置中心 (:settings) · 检查更新 (:update)", "Workflows (flow ) · Snippets (snip ) · Settings (:settings) · Check Updates (:update)"),
            lang.pick("设置", "AUTO"), lang.pick("自动化与设置", "Automation"),
            vec![
                ActionSpec {
                    id: "settings".into(),
                    label: lang.pick("打开设置中心 (:settings / Ctrl+,)", "Open Settings (:settings / Ctrl+,)").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::InternalCommand { command: InternalCommandKind::OpenSettingsWindow },
                },
                fill_act("flow", "运行一键工作流 (flow )", "Run Workflows (flow )", "flow ", Some("Ctrl+Enter"), lang),
                fill_act("snip", "搜索快捷短语 (snip )", "Insert Text Snippets (snip )", "snip ", Some("Shift+Enter"), lang),
                fill_act("update", "检查版本更新 (:update)", "Check for Updates (:update)", ":update", None, lang),
            ],
            lang.pick("自动化与设置速查", "Automation & Settings Guide"),
            &[
                ("flow ", lang.pick("一键连开常用软件、目录、网页或脚本", "Launch multi-step apps, folders, URLs, or scripts")),
                ("snip ", lang.pick("快速检索常用回复、邮箱地址与代码片段并贴回", "Paste reusable templates, emails & code snippets")),
                (":settings", lang.pick("打开图形化设置中心（快捷键 Ctrl+,）", "Open Settings Center (or press Ctrl+,)")),
                (":update", lang.pick("检查并一键升级 Tomoyo 最新版本", "Check and install the latest Tomoyo release")),
            ],
        ),
    ]
}

fn hub_catalog(lang: Lang) -> [HubEntry; 15] {
    let plug_q = if lang == Lang::Zh { "插件 " } else { "plugin " };
    [
        HubEntry {
            id: "hub:capture", group_zh: "高频工具", group_en: "Daily Tools", trigger: "cap",
            title_zh: "cap  ·  截图、标注与桌面贴图", title_en: "cap  ·  Screenshot & Desktop Pin",
            sub_zh: "【高频工具】区域磁吸截图、马赛克标注、滚动长截图，或把图片贴在桌面置顶",
            sub_en: "[Daily Tools] Snap region screenshots, annotate, scroll-capture, or pin to desktop",
            badge: "cap", aliases: "capture screenshot pin 截图 贴图 标注 长截图",
            action: ActionKind::FillQuery { query: "cap".into() },
        },
        HubEntry {
            id: "hub:clipboard", group_zh: "高频工具", group_en: "Daily Tools", trigger: "cb",
            title_zh: "cb  ·  剪贴板历史与收藏粘贴", title_en: "cb  ·  Clipboard History & Paste",
            sub_zh: "【高频工具】找回最近复制的文字或图片；按 Ctrl+E 可打开独立剪贴板工作台",
            sub_en: "[Daily Tools] Search copied text & images; press Ctrl+E for standalone workbench",
            badge: "cb", aliases: "clipboard 剪贴板 粘贴 历史 stack",
            action: ActionKind::FillQuery { query: "cb ".into() },
        },
        HubEntry {
            id: "hub:translate", group_zh: "高频工具", group_en: "Daily Tools", trigger: "tr",
            title_zh: "tr  ·  多源对照翻译与润色", title_en: "tr  ·  Multi-Engine Translation",
            sub_zh: "【高频工具】例：tr hello world（兼容 fy）· 支持多引擎对照与学术/代码风格",
            sub_en: "[Daily Tools] Example: tr hello world (or fy) · Multi-engine translation & polish",
            badge: "tr", aliases: "translate tr fy 翻译 词典 润色",
            action: ActionKind::FillQuery { query: "tr ".into() },
        },
        HubEntry {
            id: "hub:notes", group_zh: "高频工具", group_en: "Daily Tools", trigger: "note",
            title_zh: "note  ·  随手便签与本地备忘录", title_en: "note  ·  Quick Markdown Notes",
            sub_zh: "【高频工具】搜索已有便签，或输入 note <内容> 秒记一条（Ctrl+E 独立窗编辑）",
            sub_en: "[Daily Tools] Search notes or type note <text> to save instantly (Ctrl+E to edit)",
            badge: "note", aliases: "note markdown 便签 备忘录 笔记",
            action: ActionKind::FillQuery { query: "note ".into() },
        },
        HubEntry {
            id: "hub:file", group_zh: "精准搜索", group_en: "Smart Search", trigger: "f",
            title_zh: "f  ·  找本机文件（支持日常口语）", title_en: "f  ·  Natural-Language File Search",
            sub_zh: "【精准搜索】直接搜：f 今天 合同 · f 大文件 · f 近7天 报告 · f 下载目录",
            sub_en: "[Smart Search] Try: f today report · f large · f last7days · f downloads",
            badge: "f ", aliases: "file everything search 找文件 文件 搜索 今天 大文件",
            action: ActionKind::FillQuery { query: "f ".into() },
        },
        HubEntry {
            id: "hub:doc_filter", group_zh: "精准搜索", group_en: "Smart Search", trigger: "@pdf",
            title_zh: "@pdf  ·  按类型秒筛文档与图片", title_en: "@pdf  ·  Filter by Document Type",
            sub_zh: "【精准搜索】在找文件时加上 @pdf、@word、@excel、@ppt 或 @img 精准锁定类型",
            sub_en: "[Smart Search] Combine f with @pdf, @word, @excel, @ppt, or @img to narrow results",
            badge: "@pdf", aliases: "pdf doc word excel ppt img 文档筛选 文档 表格 图片",
            action: ActionKind::FillQuery { query: "f @pdf ".into() },
        },
        HubEntry {
            id: "hub:calc", group_zh: "精准搜索", group_en: "Smart Search", trigger: "=",
            title_zh: "=  ·  即时计算与单位换算", title_en: "=  ·  Instant Calculator & Units",
            sub_zh: "【精准搜索】输入 = 128*64 或直接输入算式，回车即可复制计算结果",
            sub_en: "[Smart Search] Type = 128*64 or math expressions, press Enter to copy answer",
            badge: "= ", aliases: "calc math 计算 换算 计算器 算式",
            action: ActionKind::FillQuery { query: "= ".into() },
        },
        HubEntry {
            id: "hub:windows", group_zh: "精准搜索", group_en: "Smart Search", trigger: "w",
            title_zh: "w  ·  极速切换已打开窗口", title_en: "w  ·  Instant Window Switcher",
            sub_zh: "【精准搜索】按窗口标题模糊查找并一键切换到前台",
            sub_en: "[Smart Search] Fuzzy-search open desktop windows and focus immediately",
            badge: "w ", aliases: "window switch 窗口 切换",
            action: ActionKind::FillQuery { query: "w ".into() },
        },
        HubEntry {
            id: "hub:flow", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: "flow",
            title_zh: "flow  ·  一键串联工作流", title_en: "flow  ·  One-Click Workflows",
            sub_zh: "【自动化与设置】一键同时打开常用软件组合、工作目录、网页或自动化脚本",
            sub_en: "[Automation & Settings] Trigger multi-step app, folder, URL, or script workflows",
            badge: "flow", aliases: "flow workflow 工作流 自动化",
            action: ActionKind::FillQuery { query: "flow ".into() },
        },
        HubEntry {
            id: "hub:snip", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: "snip",
            title_zh: "snip  ·  常用短语与文本模板", title_en: "snip  ·  Quick Text Snippets",
            sub_zh: "【自动化与设置】检索常用回复、地址、代码模板，回车直接粘贴到当前窗口",
            sub_en: "[Automation & Settings] Search saved phrases & templates, press Enter to paste",
            badge: "snip", aliases: "snip snippet 短语 片段 模板 常用语",
            action: ActionKind::FillQuery { query: "snip ".into() },
        },
        HubEntry {
            id: "hub:settings", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: ":settings",
            title_zh: ":settings  ·  打开 Tomoyo 设置中心 (Ctrl+,)", title_en: ":settings  ·  Open Tomoyo Settings (Ctrl+,)",
            sub_zh: "【自动化与设置】集中管理全局快捷键、外观主题、搜索范围、工作流与插件",
            sub_en: "[Automation & Settings] Configure hotkeys, appearance, search scope, flows & plugins",
            badge: "SET", aliases: "settings ctrl+, 设置 设置中心 主题 字体 热键 快捷键",
            action: ActionKind::InternalCommand { command: InternalCommandKind::OpenSettingsWindow },
        },
        HubEntry {
            id: "hub:update", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: ":update",
            title_zh: ":update  ·  检查版本更新", title_en: ":update  ·  Check for Updates",
            sub_zh: "【自动化与设置】查看当前版本与更新日志，支持一键下载校验并自动升级",
            sub_en: "[Automation & Settings] Check release notes and auto-install the latest version",
            badge: "UPD", aliases: "update upgrade 检查更新 更新 升级 版本",
            action: ActionKind::FillQuery { query: ":update".into() },
        },
        HubEntry {
            id: "hub:plugins", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: "plugin",
            title_zh: "插件  ·  管理已装插件与扩展", title_en: "plugins  ·  Manage Installed Plugins",
            sub_zh: "【自动化与设置】查看或开关已安装插件，回车直达对应插件设置页",
            sub_en: "[Automation & Settings] Inspect installed plugins or jump straight to plugin settings",
            badge: "PLG", aliases: "plugin plugins 插件 扩展 市场",
            action: ActionKind::FillQuery { query: plug_q.into() },
        },
        HubEntry {
            id: "hub:startup", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: ":startup",
            title_zh: ":startup  ·  管理开机启动项", title_en: ":startup  ·  Manage Startup Apps",
            sub_zh: "【自动化与设置】查看本机开机自启软件列表，支持一键启用或关闭",
            sub_en: "[Automation & Settings] List and toggle local startup applications",
            badge: "BOOT", aliases: "startup autostart boot 开机 启动项 自启",
            action: ActionKind::FillQuery { query: ":startup ".into() },
        },
        HubEntry {
            id: "hub:port", group_zh: "自动化与设置", group_en: "Automation & Settings", trigger: "port",
            title_zh: "port / kill  ·  查端口占用与结束进程", title_en: "port / kill  ·  Inspect Ports & Processes",
            sub_zh: "【自动化与设置】输入 port 3000 查占用程序，或输入 kill <名称> 快速结束进程",
            sub_en: "[Automation & Settings] Type port 3000 to inspect listeners or kill <name> to stop",
            badge: "port", aliases: "port kill process 端口 进程 查杀",
            action: ActionKind::FillQuery { query: "port ".into() },
        },
    ]
}

pub(super) fn build_command_hub_items(
    provider_id: &str,
    trimmed: &str,
    lang: Lang,
) -> Vec<ResultItem> {
    let zh = lang == Lang::Zh;
    let kw = trimmed
        .trim_start_matches(['?', '？', '/'])
        .trim()
        .to_lowercase();

    let mut out = if kw.is_empty() {
        build_scenario_group_cards(provider_id, lang)
    } else {
        Vec::new()
    };

    for (idx, e) in hub_catalog(lang).into_iter().enumerate() {
        let title = if zh { e.title_zh } else { e.title_en };
        let subtitle = if zh { e.sub_zh } else { e.sub_en };
        let group = if zh { e.group_zh } else { e.group_en };
        let hay = format!("{title} {subtitle} {} {group}", e.aliases);
        let trig_low = e.trigger.to_ascii_lowercase();
        let score = if kw.is_empty() {
            9_600 - (idx as i64 * 20)
        } else if trig_low == kw || trig_low.trim_start_matches([':', '@']) == kw {
            25_000 - (idx as i64 * 10)
        } else if let Some(ts) = score_match(&kw, &IndexedText::new(title)) {
            ts + 2_000
        } else if let Some(s) = score_match(&kw, &IndexedText::new(&hay)) {
            s
        } else if hay.to_lowercase().contains(&kw) {
            7_000 - (idx as i64 * 20)
        } else {
            continue;
        };
        let is_direct = matches!(e.action, ActionKind::InternalCommand { .. });
        let mut actions = vec![ActionSpec {
            id: "use".into(),
            label: if is_direct {
                lang.pick("立即打开", "Open Now").into()
            } else {
                lang.pick("填入并开始使用", "Use Command").into()
            },
            shortcut: Some("Enter".into()),
            kind: e.action,
        }];
        if e.id == "hub:update" {
            actions.push(ActionSpec {
                id: "check_now".into(),
                label: lang.pick("立即联网检查更新", "Check Updates Now").into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::InternalCommand { command: InternalCommandKind::CheckForUpdates },
            });
        }
        out.push(ResultItem {
            id: e.id.into(),
            provider_id: provider_id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            category: ResultCategory::System,
            score,
            icon: IconSpec::Monogram(e.badge.into()),
            badge: Some(e.badge.into()),
            copy_text: None,
            actions,
            preview: Some(cheat_sheet_preview(lang, group)),
        });
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.score));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_question_and_single_slash_without_path_false_positives() {
        assert!(is_command_hub_query("?"));
        assert!(is_command_hub_query("？文件"));
        assert!(is_command_hub_query("/"));
        assert!(is_command_hub_query("/截图"));
        assert!(!is_command_hub_query("/usr/bin/env"));
        assert!(!is_command_hub_query("cargo"));
    }

    #[test]
    fn root_hub_surfaces_three_scenario_group_cards_first_in_zh_and_en() {
        for q in ["/", "?", "？"] {
            let zh = build_command_hub_items("builtin.system", q, Lang::Zh);
            assert!(zh.len() >= 12);
            assert_eq!(zh[0].id, "hub:group:tools");
            assert_eq!(zh[1].id, "hub:group:search");
            assert_eq!(zh[2].id, "hub:group:auto");
            assert!(zh[0].title.contains("高频工具"));
            assert!(zh[1].title.contains("精准搜索"));
            assert!(zh[2].title.contains("自动化与设置"));
            assert_eq!(zh[0].actions.len(), 4);
        }
        let en = build_command_hub_items("builtin.system", "/", Lang::En);
        assert_eq!(en[0].id, "hub:group:tools");
        assert!(en[0].title.contains("Daily Tools"));
    }

    #[test]
    fn filters_hub_entries_smoothly_for_slash_and_question_keywords() {
        let cap = build_command_hub_items("builtin.system", "? 截图", Lang::Zh);
        assert_eq!(cap[0].id, "hub:capture");
        let tr = build_command_hub_items("builtin.system", "/tr", Lang::Zh);
        assert_eq!(tr[0].id, "hub:translate");
        let pdf = build_command_hub_items("builtin.system", "/pdf", Lang::Zh);
        assert_eq!(pdf[0].id, "hub:doc_filter");
        let set = build_command_hub_items("builtin.system", "/settings", Lang::En);
        assert_eq!(set[0].id, "hub:settings");
        let upd = build_command_hub_items("builtin.system", "?update", Lang::Zh);
        assert_eq!(upd[0].id, "hub:update");
    }
}
