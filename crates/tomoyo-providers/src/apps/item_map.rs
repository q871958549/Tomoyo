//! Maps `AppEntry` records into Tomoyo protocol `ResultItem` cards.

use super::{custom_dirs, AppEntry};
use std::path::Path;
use tomoyo_core::Lang;
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, PreviewSpec, ResultCategory, ResultItem,
};

pub(super) fn to_result_item(app: &AppEntry, score: i64, lang: Lang) -> ResultItem {
    if app.is_file {
        return custom_dirs::custom_file_to_result_item(app, score, lang);
    }
    if app.is_folder {
        return ResultItem {
            id: app.id.clone(),
            provider_id: "builtin.apps".into(),
            title: app.name.clone(),
            subtitle: app.subtitle.clone(),
            category: ResultCategory::Folder,
            score,
            icon: IconSpec::ShellPath(app.path.clone()),
            badge: Some(lang.pick("文件夹", "Folder").into()),
            copy_text: Some(app.path.clone()),
            actions: vec![
                ActionSpec {
                    id: "open".into(),
                    label: lang.pick("打开文件夹", "Open Folder").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::LaunchPath {
                        path: app.path.clone(),
                        args: None,
                        working_dir: Some(app.path.clone()),
                    },
                },
                ActionSpec {
                    id: "reveal".into(),
                    label: lang.pick("在资源管理器中定位", "Reveal in Explorer").into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::RevealInExplorer { path: app.path.clone() },
                },
                ActionSpec {
                    id: "terminal".into(),
                    label: lang.pick("在此处打开终端", "Open Terminal Here").into(),
                    shortcut: Some("Shift+Enter".into()),
                    kind: ActionKind::OpenTerminalAt { dir: app.path.clone() },
                },
                ActionSpec {
                    id: "copy_path".into(),
                    label: lang.pick("复制完整路径", "Copy Full Path").into(),
                    shortcut: Some("Ctrl+C".into()),
                    kind: ActionKind::CopyText { text: app.path.clone(), paste_immediately: false },
                },
            ],
            preview: Some(PreviewSpec::FilePreview { path: app.path.clone() }),
        };
    }

    let parent = if app.is_uwp {
        String::new()
    } else {
        Path::new(&app.path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    };

    let work_dir = if parent.is_empty() { None } else { Some(parent) };
    let mut actions = vec![ActionSpec {
        id: "launch".into(),
        label: lang.pick("启动应用", "Launch Application").into(),
        shortcut: Some("Enter".into()),
        kind: ActionKind::LaunchPath {
            path: app.path.clone(),
            args: app.launch_args.clone(),
            working_dir: work_dir.clone(),
        },
    }];

    if !app.is_uwp {
        actions.push(ActionSpec {
            id: "reveal".into(),
            label: lang.pick("打开文件位置", "Open File Location").into(),
            shortcut: Some("Ctrl+Enter".into()),
            kind: ActionKind::RevealInExplorer { path: app.path.clone() },
        });
        actions.push(ActionSpec {
            id: "copy_path".into(),
            label: lang.pick("复制路径", "Copy Path").into(),
            shortcut: Some("Shift+Enter".into()),
            kind: ActionKind::CopyText { text: app.path.clone(), paste_immediately: false },
        });
        actions.push(ActionSpec {
            id: "run_admin".into(),
            label: lang.pick("以管理员身份运行", "Run as Administrator").into(),
            shortcut: Some("Ctrl+Shift+Enter".into()),
            kind: ActionKind::LaunchAsAdmin {
                path: app.path.clone(),
                args: app.launch_args.clone(),
                working_dir: work_dir,
            },
        });
    }

    let icon = if app.is_uwp {
        if let Some(aumid) = app.launch_args.as_deref().filter(|a| a.starts_with("shell:AppsFolder\\")) {
            IconSpec::ShellPath(aumid.to_string())
        } else {
            let mono: String = app.name.chars().filter(|c| !c.is_whitespace()).take(2).collect();
            IconSpec::Monogram(if mono.is_empty() { "APP".into() } else { mono })
        }
    } else {
        IconSpec::ShellPath(app.path.clone())
    };

    ResultItem {
        id: app.id.clone(),
        provider_id: "builtin.apps".into(),
        title: app.name.clone(),
        subtitle: app.subtitle.clone(),
        category: ResultCategory::App,
        score,
        icon,
        badge: if app.is_uwp { Some("UWP".into()) } else { None },
        copy_text: Some(app.path.clone()),
        actions,
        preview: None,
    }
}
