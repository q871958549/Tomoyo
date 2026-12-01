//! Quick `:font` launcher command builder backed by `tomoyo_core::BUILTIN_FONT_PRESETS`.

use tomoyo_core::{resolve_installed_gdi_face, Lang, BUILTIN_FONT_PRESETS};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, ResultCategory, ResultItem,
};

fn matches_preset(cur_family: &str, p: &tomoyo_core::FontPreset) -> bool {
    let t = cur_family.trim();
    t.eq_ignore_ascii_case(p.family) || (!p.legacy_family.is_empty() && t.eq_ignore_ascii_case(p.legacy_family))
}

pub(super) fn append_font_items(
    items: &mut Vec<ResultItem>,
    provider_id: &str,
    cmd: &str,
    cur_family: &str,
    lang: Lang,
) {
    if !(cmd.starts_with(":font") || cmd == ":" || ":font".starts_with(cmd)) {
        return;
    }
    if cmd.starts_with(":font") {
        let arg = cmd.strip_prefix(":font").unwrap_or("").trim().to_ascii_lowercase();
        for (idx, p) in BUILTIN_FONT_PRESETS.iter().enumerate() {
            let name = match lang {
                Lang::Zh => p.name_zh,
                Lang::En => p.name_en,
            };
            let desc = match lang {
                Lang::Zh => p.desc_zh,
                Lang::En => p.desc_en,
            };
            let hit = arg.is_empty()
                || p.id.contains(&arg)
                || p.name_zh.to_ascii_lowercase().contains(&arg)
                || p.name_en.to_ascii_lowercase().contains(&arg)
                || p.family.to_ascii_lowercase().contains(&arg);
            if !hit {
                continue;
            }
            let active = matches_preset(cur_family, p);
            let resolved_note = if p.family.is_empty() {
                String::new()
            } else if let Some(face) = resolve_installed_gdi_face(p.family) {
                format!(" · {}: {face}", lang.pick("本机命中", "Resolved"))
            } else {
                format!(" · {}", lang.pick("未安装（回退系统默认）", "Not installed (uses OS default)"))
            };
            items.push(ResultItem {
                id: format!("diag:font:{}", p.id),
                provider_id: provider_id.into(),
                title: format!(":font {} — {name}", p.id),
                subtitle: if active {
                    format!("{} · {desc}{resolved_note}", lang.pick("当前使用中", "Active"))
                } else {
                    format!("{desc}{resolved_note}")
                },
                category: ResultCategory::System,
                score: 9_650 - (idx as i64) * 15,
                icon: IconSpec::Monogram("Aa".into()),
                badge: Some(if active { "ACTIVE" } else { "FONT" }.into()),
                copy_text: None,
                actions: vec![ActionSpec {
                    id: format!("diag:font:{}", p.id),
                    label: lang.pick("立即切换字体方案", "Apply Font Preset").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::InternalCommand {
                        command: InternalCommandKind::SetFontFamily {
                            family: p.family.into(),
                            label: name.into(),
                        },
                    },
                }],
                preview: None,
            });
        }
        return;
    }

    let active_label = BUILTIN_FONT_PRESETS
        .iter()
        .find(|p| matches_preset(cur_family, p))
        .map(|p| match lang {
            Lang::Zh => p.name_zh,
            Lang::En => p.name_en,
        })
        .unwrap_or_else(|| if cur_family.trim().is_empty() { "Native OS" } else { cur_family.trim() });

    items.push(ResultItem {
        id: "diag:font:hint".into(),
        provider_id: provider_id.into(),
        title: format!(":font — 快捷切换字体方案 (当前: {active_label})"),
        subtitle: lang
            .pick(
                "一键切换 系统原生 / 极简现代 / 雅致正黑 / 极客等宽 / 温润文楷",
                "Switch Native OS / Minimal Modern / Clean Hei / Crisp Geek / Editorial Kai",
            )
            .into(),
        category: ResultCategory::System,
        score: 9_650,
        icon: IconSpec::Monogram("Aa".into()),
        badge: Some("FONT".into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "fill_font".into(),
            label: lang.pick("选择字体方案", "Choose Font Preset").into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::FillQuery { query: ":font ".into() },
        }],
        preview: None,
    });
}
