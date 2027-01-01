//! Action builders & source picker for the native Linux Super Panel.

use crate::context_card::{classify_text_kind, normalize_url, TextKind};
use std::path::{Path, PathBuf};
use tomoyo_core::{
    list_super_panel_scripts, pinned_super_panel_flows, Lang, ScriptMode, TomoyoConfig,
    PLUGIN_CAPTURE, PLUGIN_CLIPBOARD, PLUGIN_NOTES, PLUGIN_OCR, PLUGIN_TRANSLATE,
};
use tomoyo_plugin_host::PluginHost;
use tomoyo_protocol::ActionKind;

#[derive(Debug, Clone)]
pub(super) enum LinuxSuperKind {
    OpenTranslator(String),
    OpenUrl(String),
    WebSearch(String),
    CopyText { text: String, toast: String },
    FillLauncher(String),
    AttachFiles(Vec<String>),
    RunFlow { flow_id: String, input: String },
    RunScript { keyword: String, title: String, mode: ScriptMode, path: PathBuf, input: String },
    CoreAction(ActionKind),
}

#[derive(Debug, Clone)]
pub(super) struct LinuxSuperAction {
    pub label: String,
    pub kind: LinuxSuperKind,
}

fn append_pinned_flows_and_scripts(actions: &mut Vec<LinuxSuperAction>, input: &str, max_total: usize) {
    let flows = pinned_super_panel_flows();
    let scripts = list_super_panel_scripts();
    if flows.is_empty() && scripts.is_empty() {
        return;
    }
    let extra = flows.len() + scripts.len();
    while actions.len() + extra > max_total && actions.len() > 1 {
        if let Some(rm) = actions.iter().rposition(|a| !matches!(a.kind, LinuxSuperKind::FillLauncher(_))) {
            actions.remove(rm);
        } else {
            break;
        }
    }
    let insert_at = actions
        .iter()
        .rposition(|a| matches!(a.kind, LinuxSuperKind::FillLauncher(_)))
        .unwrap_or(actions.len());
    let mut to_add = Vec::new();
    for f in flows {
        if actions.len() + to_add.len() >= max_total {
            break;
        }
        to_add.push(LinuxSuperAction {
            label: format!("⚡ {}", f.name),
            kind: LinuxSuperKind::RunFlow { flow_id: f.id, input: input.into() },
        });
    }
    for sc in scripts {
        if actions.len() + to_add.len() >= max_total {
            break;
        }
        to_add.push(LinuxSuperAction {
            label: format!("⌘ {}", sc.title),
            kind: LinuxSuperKind::RunScript {
                keyword: sc.keyword,
                title: sc.title,
                mode: sc.mode,
                path: sc.path,
                input: input.into(),
            },
        });
    }
    actions.splice(insert_at..insert_at, to_add);
}

pub(super) fn build_linux_super_actions(
    sel_text: Option<&str>,
    clip_files: Option<&[String]>,
    cfg: &TomoyoConfig,
    host: &PluginHost,
    lang: Lang,
) -> (String, Vec<LinuxSuperAction>) {
    let (has_tr, has_notes, has_cap, has_ocr, has_clip) = (
        cfg.is_plugin_enabled(PLUGIN_TRANSLATE),
        cfg.is_plugin_enabled(PLUGIN_NOTES),
        cfg.is_plugin_enabled(PLUGIN_CAPTURE),
        cfg.is_plugin_enabled(PLUGIN_OCR),
        cfg.is_plugin_enabled(PLUGIN_CLIPBOARD),
    );
    let mut actions = Vec::new();
    let push = |out: &mut Vec<LinuxSuperAction>, lbl: &str, kind: LinuxSuperKind| {
        out.push(LinuxSuperAction { label: lbl.into(), kind });
    };

    if let Some(raw) = sel_text.map(str::trim).filter(|s| !s.is_empty()) {
        let kind = classify_text_kind(raw);
        let clip_preview: String = raw.replace(['\r', '\n', '\t'], " ").chars().take(26).collect();
        let hdr = format!("选中: {clip_preview}");
        if has_tr {
            push(&mut actions, lang.pick("多源对照翻译", "Translate"), LinuxSuperKind::OpenTranslator(raw.into()));
        }
        push(&mut actions, lang.pick("复制纯文本", "Copy Text"), LinuxSuperKind::CopyText {
            text: raw.into(),
            toast: lang.pick("✓ 已复制纯文本", "✓ Copied text").into(),
        });
        if kind == TextKind::Url && let Some(url) = normalize_url(raw) {
            push(&mut actions, lang.pick("打开链接", "Open URL"), LinuxSuperKind::OpenUrl(url));
        }
        if kind == TextKind::Path {
            let clean = raw.trim_matches('"').to_string();
            push(&mut actions, lang.pick("打开路径", "Open Path"), LinuxSuperKind::CoreAction(ActionKind::LaunchPath { path: clean, args: None, working_dir: None }));
        }
        if kind == TextKind::Color && has_cap {
            push(&mut actions, lang.pick("贴图色卡", "Pin Color"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute {
                plugin_id: PLUGIN_CAPTURE.into(), action_id: "pin_text".into(), payload: serde_json::json!({ "text": raw }),
            }));
        }
        let mut has_plugin_note_action = false;
        for spec in host.text_actions_for(raw, kind.as_str()).into_iter().take(2) {
            if spec.id == "plug:dev.tomoyo.notes:save_selection_note" { has_plugin_note_action = true; }
            if !actions.iter().any(|a| a.label == spec.label) {
                push(&mut actions, &spec.label, LinuxSuperKind::CoreAction(spec.kind));
            }
        }
        push(&mut actions, lang.pick("网页搜索", "Web Search"), LinuxSuperKind::WebSearch(raw.into()));
        if has_notes && !has_plugin_note_action {
            let snip: String = raw.replace(['\r', '\n'], " ").chars().take(180).collect();
            push(&mut actions, lang.pick("存为速记", "Save Note"), LinuxSuperKind::FillLauncher(format!("note + {snip}")));
        }
        actions.truncate(6);
        append_pinned_flows_and_scripts(&mut actions, raw, 8);
        return (hdr, actions);
    }

    if let Some(paths) = clip_files.filter(|p| !p.is_empty()) {
        let first = &paths[0];
        let name = Path::new(first).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| first.clone());
        let hdr = if paths.len() > 1 { format!("文件 ({}): {name}", paths.len()) } else { format!("文件: {name}") };
        let dir = Path::new(first).parent().filter(|_| !Path::new(first).is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| first.clone());
        let all_imgs = paths.iter().all(|p| tomoyo_core::image_decode::is_supported_image_path(Path::new(p)));
        if all_imgs && paths.len() >= 2 && has_cap {
            let cap = |id: &str, l: &str| ActionKind::PluginExecute {
                plugin_id: PLUGIN_CAPTURE.into(), action_id: id.into(),
                payload: serde_json::json!({ "paths": paths, "layout": l, "gap": 8, "padding": 12, "copy": true, "save": true, "reveal": true }),
            };
            push(&mut actions, lang.pick("竖向拼长图", "Vertical Stitch"), LinuxSuperKind::CoreAction(cap("merge_vertical", "vertical")));
            push(&mut actions, lang.pick("横向拼图", "Horizontal Stitch"), LinuxSuperKind::CoreAction(cap("merge_horizontal", "horizontal")));
            push(&mut actions, lang.pick("拼图工作台", "Merge Studio"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute {
                plugin_id: PLUGIN_CAPTURE.into(), action_id: "open_merge_studio".into(), payload: serde_json::json!({ "paths": paths, "layout": "vertical" }),
            }));
        }
        push(&mut actions, lang.pick("Tomoyo 智能匹配", "Tomoyo Match"), LinuxSuperKind::AttachFiles(paths.to_vec()));
        push(&mut actions, lang.pick("复制文件路径", "Copy Paths"), LinuxSuperKind::CopyText {
            text: paths.join("\n"), toast: lang.pick("✓ 已复制文件路径", "✓ Copied paths").into(),
        });
        push(&mut actions, lang.pick("在此打开终端", "Open Terminal"), LinuxSuperKind::CoreAction(ActionKind::OpenTerminalAt { dir }));
        if all_imgs && paths.len() == 1 && has_ocr {
            push(&mut actions, lang.pick("离线识图 OCR", "Offline OCR"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute {
                plugin_id: PLUGIN_OCR.into(), action_id: "ocr_file".into(), payload: serde_json::json!({ "path": first }),
            }));
        }
        if all_imgs && paths.len() == 1 && has_cap {
            push(&mut actions, lang.pick("桌面贴图", "Pin Image"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute {
                plugin_id: PLUGIN_CAPTURE.into(), action_id: "pin_image".into(), payload: serde_json::json!({ "path": first }),
            }));
        }
        if paths.len() == 1 {
            for spec in host.file_actions_for_path(first) {
                if actions.len() >= 6 { break; }
                let dup = all_imgs && ((has_ocr && spec.id == "plug:dev.tomoyo.ocr:ocr_image") || (has_cap && spec.id == "plug:dev.tomoyo.capture:pin_image"));
                if !dup && !actions.iter().any(|a| a.label == spec.label) {
                    push(&mut actions, &spec.label, LinuxSuperKind::CoreAction(spec.kind));
                }
            }
        } else {
            for spec in host.multi_file_actions_for(paths) {
                if actions.len() >= 6 { break; }
                let dup = all_imgs && has_cap && spec.id.starts_with("plug:dev.tomoyo.capture:merge_");
                if !dup && !actions.iter().any(|a| a.label == spec.label) {
                    push(&mut actions, &spec.label, LinuxSuperKind::CoreAction(spec.kind));
                }
            }
        }
        actions.truncate(6);
        return (hdr, actions);
    }

    if has_cap {
        push(&mut actions, lang.pick("区域截图", "Region Capture"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute {
            plugin_id: PLUGIN_CAPTURE.into(), action_id: "run_region".into(), payload: serde_json::json!({ "mode": "region" }),
        }));
        push(&mut actions, lang.pick("桌面贴图", "Pin Clipboard"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute {
            plugin_id: PLUGIN_CAPTURE.into(), action_id: "run_pin_clipboard".into(), payload: serde_json::json!({ "mode": "pin_clipboard" }),
        }));
    }
    if has_tr { push(&mut actions, lang.pick("多源翻译", "Translator"), LinuxSuperKind::OpenTranslator(String::new())); }
    if has_clip { push(&mut actions, lang.pick("剪贴板历史", "Clipboard"), LinuxSuperKind::FillLauncher("cb ".into())); }
    if has_notes { push(&mut actions, lang.pick("快速备忘录", "Quick Notes"), LinuxSuperKind::FillLauncher("note ".into())); }
    push(&mut actions, lang.pick("呼出 Tomoyo", "Open Tomoyo"), LinuxSuperKind::FillLauncher(String::new()));
    actions.truncate(6);
    append_pinned_flows_and_scripts(&mut actions, "", 8);
    (lang.pick("Tomoyo 超级面板", "Tomoyo Super Panel").into(), actions)
}

pub(super) fn pick_super_panel_source<'a>(
    sel: Option<&'a str>,
    files: Option<&'a [String]>,
    recent_clip_text: Option<&'a str>,
    recent_rich_clip: bool,
) -> (Option<&'a str>, Option<&'a [String]>) {
    if recent_rich_clip && files.is_some_and(|f| !f.is_empty()) {
        return (None, files);
    }
    if sel.is_some_and(|s| !s.trim().is_empty()) {
        return (sel, None);
    }
    if files.is_some_and(|f| !f.is_empty()) {
        return (None, files);
    }
    (recent_clip_text.filter(|s| !s.trim().is_empty()), None)
}
