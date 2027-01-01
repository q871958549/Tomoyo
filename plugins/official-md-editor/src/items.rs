//! Result-item builders for the standalone Quiet.md Markdown editor plugin.

use crate::quiet_discovery::MdDoc;
use crate::{PLUGIN_ID, QUIET_MD_URL};
use std::path::Path;
use tomoyo_sdk::{ActionKind, ActionSpec, IconSpec, PreviewSpec, ResultCategory, ResultItem};

pub(crate) fn parse_create_title(args: &str) -> Option<String> {
    let rest = args
        .strip_prefix("+ ")
        .or_else(|| args.strip_prefix('+'))
        .or_else(|| args.strip_prefix("new "))
        .or_else(|| args.strip_prefix("新建 "))?
        .trim();
    if rest.is_empty() {
        None
    } else {
        Some(rest.chars().take(72).collect())
    }
}

pub(crate) fn build_open_doc_item(doc: &MdDoc, quiet_exe: Option<&Path>, score: i64) -> ResultItem {
    let path_str = doc.path.to_string_lossy().into_owned();
    let mut actions = Vec::new();
    if let Some(qm) = quiet_exe {
        actions.push(ActionSpec {
            id: "open_quiet_md".into(),
            label: "在 Quiet.md 中打开编辑".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::LaunchPath {
                path: qm.to_string_lossy().into_owned(),
                args: Some(format!("\"{path_str}\"")),
                working_dir: doc.path.parent().map(|p| p.to_string_lossy().into_owned()),
            },
        });
    } else {
        actions.push(ActionSpec {
            id: "install_quiet_md".into(),
            label: "下载安装 Quiet.md (MIT · SHA-256 校验)".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::PluginExecute {
                plugin_id: PLUGIN_ID.into(),
                action_id: "install_quiet_md".into(),
                payload: serde_json::Value::Null,
            },
        });
    }
    actions.push(ActionSpec {
        id: "open_default".into(),
        label: "用系统默认关联程序打开 .md".into(),
        shortcut: Some("Ctrl+Enter".into()),
        kind: ActionKind::LaunchPath {
            path: path_str.clone(),
            args: None,
            working_dir: None,
        },
    });
    actions.push(ActionSpec {
        id: "reveal".into(),
        label: "在资源管理器中定位文件".into(),
        shortcut: Some("Shift+Enter".into()),
        kind: ActionKind::RevealInExplorer { path: path_str.clone() },
    });

    ResultItem {
        id: format!("mde:doc:{path_str}"),
        provider_id: PLUGIN_ID.into(),
        title: doc.title.clone(),
        subtitle: format!("{} · {}", path_str, doc.snippet),
        category: ResultCategory::Plugin,
        score,
        icon: IconSpec::Monogram("MD".into()),
        badge: Some(if quiet_exe.is_some() { "Quiet.md" } else { "MD" }.into()),
        copy_text: Some(doc.body_preview.clone()),
        actions,
        preview: Some(PreviewSpec::Text {
            title: doc
                .path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| doc.title.clone()),
            body: doc.body_preview.clone(),
        }),
    }
}

pub(crate) fn build_create_doc_item(
    title: &str,
    docs_dir: &Path,
    quiet_exe: Option<&Path>,
    open_after: bool,
    score: i64,
    is_quick: bool,
) -> ResultItem {
    let qm_str = quiet_exe
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let label = if quiet_exe.is_some() && open_after {
        "创建并在 Quiet.md 中打开"
    } else if is_quick {
        "创建并编辑文档"
    } else {
        "创建 .md 文档"
    };
    ResultItem {
        id: if is_quick { "mde:create_quick" } else { "mde:create" }.into(),
        provider_id: PLUGIN_ID.into(),
        title: if is_quick {
            format!("新建 Markdown 文档「{title}.md」")
        } else {
            format!("新建 Markdown 文档：{title}")
        },
        subtitle: format!(
            "保存至 {} · {}",
            docs_dir.display(),
            if is_quick { "与快速备忘录目录隔离" } else { "回车创建并打开编辑" }
        ),
        category: ResultCategory::Plugin,
        score,
        icon: IconSpec::Monogram("MD+".into()),
        badge: Some(if is_quick { "CREATE" } else { "NEW" }.into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "create_and_open".into(),
            label: label.into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::PluginExecute {
                plugin_id: PLUGIN_ID.into(),
                action_id: "create_and_open".into(),
                payload: serde_json::json!({
                    "title": title,
                    "dir": docs_dir.to_string_lossy(),
                    "quiet_exe": qm_str,
                    "open_after": open_after
                }),
            },
        }],
        preview: (!is_quick).then(|| PreviewSpec::Text {
            title: format!("{title}.md"),
            body: format!("# {title}\n\n（独立 Markdown 文档，位于 {}）", docs_dir.display()),
        }),
    }
}

pub(crate) fn build_primary_launcher_item(docs_dir: &Path, quiet_exe: Option<&Path>) -> ResultItem {
    if let Some(qm) = quiet_exe {
        return ResultItem {
            id: "mde:launch_quiet_md".into(),
            provider_id: PLUGIN_ID.into(),
            title: "启动 Quiet.md 桌面 Markdown 编辑器".into(),
            subtitle: format!("MIT 开源 Rust/GPUI 原生编辑器 · 已就绪 ({})", qm.display()),
            category: ResultCategory::Plugin,
            score: 10_000,
            icon: IconSpec::Monogram("QM".into()),
            badge: Some("Quiet.md".into()),
            copy_text: None,
            actions: vec![
                ActionSpec {
                    id: "launch_qm".into(),
                    label: "打开 Quiet.md 窗口".into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::LaunchPath {
                        path: qm.to_string_lossy().into_owned(),
                        args: None,
                        working_dir: qm.parent().map(|p| p.to_string_lossy().into_owned()),
                    },
                },
                ActionSpec {
                    id: "open_docs_dir".into(),
                    label: "打开本地 Markdown 文档库目录".into(),
                    shortcut: Some("Ctrl+Enter".into()),
                    kind: ActionKind::LaunchPath {
                        path: docs_dir.to_string_lossy().into_owned(),
                        args: None,
                        working_dir: None,
                    },
                },
            ],
            preview: Some(PreviewSpec::KeyValue {
                title: "Quiet.md Markdown 编辑器 (独立解耦)".into(),
                entries: vec![
                    ("定位分工".into(), "专注长文排版与所见即所得 Markdown 编辑（与备忘录分离）".into()),
                    ("开源引擎".into(), "s1dashu/quiet-md (MIT · Rust + GPUI)".into()),
                    ("可执行路径".into(), qm.to_string_lossy().into_owned()),
                    ("默认文档目录".into(), docs_dir.to_string_lossy().into_owned()),
                ],
            }),
        };
    }

    ResultItem {
        id: "mde:install_quiet_md".into(),
        provider_id: PLUGIN_ID.into(),
        title: "一键安装 Quiet.md 桌面 Markdown 编辑器（SHA-256 校验）".into(),
        subtitle: "从 github.com/s1dashu/quiet-md 官方 Releases 校验部署 · 零 Tomoyo 主程序膨胀".into(),
        category: ResultCategory::Plugin,
        score: 10_000,
        icon: IconSpec::Monogram("DL".into()),
        badge: Some("INSTALL".into()),
        copy_text: None,
        actions: vec![
            ActionSpec {
                id: "install_qm".into(),
                label: "SHA-256 校验下载并安装 Quiet.md".into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: PLUGIN_ID.into(),
                    action_id: "install_quiet_md".into(),
                    payload: serde_json::Value::Null,
                },
            },
            ActionSpec {
                id: "open_repo".into(),
                label: "浏览 GitHub 仓库 (s1dashu/quiet-md)".into(),
                shortcut: Some("Ctrl+Enter".into()),
                kind: ActionKind::OpenUrl { url: QUIET_MD_URL.into() },
            },
        ],
        preview: Some(PreviewSpec::KeyValue {
            title: "集成独立编辑器：Quiet.md (MIT)".into(),
            entries: vec![
                ("为什么分离".into(), "保持 Tomoyo 主内核 < 6.5 MB 与 2 MB 休眠红线，同时提供原生 GPUI Markdown 体验".into()),
                ("官方源".into(), QUIET_MD_URL.into()),
                ("验证方式".into(), "官方 SHA256SUMS 逐字节核验后静默安装".into()),
            ],
        }),
    }
}
