//! Super Match attached-capsule actions for pasted Images (`CF_DIB`) and Files (`CF_HDROP`).
//!
//! Anti-Bloat Invariant: ZERO large binary reads or Base64 allocations during `query()`.

use super::super_match_images::{append_single_image_file_actions, build_multi_image_super_match};
use std::path::Path;
use tomoyo_core::image_decode::is_supported_image_path;
use tomoyo_core::{score_match, ExternalPluginBridge, IndexedText, Lang, PLUGIN_CAPTURE};
use tomoyo_protocol::{
    ActionKind, ActionSpec, AttachedContext, IconSpec, InternalCommandKind, PreviewSpec,
    ResultCategory, ResultItem,
};

pub fn build_super_match_items(
    provider_id: &str,
    attached: &AttachedContext,
    filter: &str,
    bridge: Option<&dyn ExternalPluginBridge>,
    plugins_enabled: (bool, bool),
    lang: Lang,
) -> Vec<ResultItem> {
    let (has_capture, has_ocr) = plugins_enabled;
    let mut items = Vec::new();
    let f = filter.to_lowercase();

    match attached {
        AttachedContext::Image {
            path,
            width,
            height,
        } => {
            let file_kb = std::fs::metadata(path).map(|m| m.len() / 1024).unwrap_or(0);
            if has_ocr {
                items.push(ResultItem {
                    id: "super:img:ocr".into(),
                    provider_id: provider_id.into(),
                    title: lang.pick("OCR 识别图片中的文字（离线 WinRT · 0 常驻内存）", "Offline OCR Text Recognition (WinRT · 0 Idle RAM)").into(),
                    subtitle: lang.pick("回车立即识别并可打开原图对照审校窗，15 秒空闲自动销毁", "Enter to recognize & inspect text side-by-side, auto-reaped after 15s").into(),
                    category: ResultCategory::Plugin,
                    score: 10_600,
                    icon: IconSpec::Monogram("OCR".into()),
                    badge: Some("OCR".into()),
                    copy_text: None,
                    actions: vec![ActionSpec {
                        id: "run_ocr".into(),
                        label: lang.pick("立即识别图片文字", "Recognize Text Now").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::FillQuery { query: "ocr".into() },
                    }],
                    preview: Some(PreviewSpec::ImagePreview { path: path.clone(), width: *width, height: *height }),
                });
            }
            if has_capture {
                items.push(ResultItem {
                    id: "super:img:pin".into(),
                    provider_id: provider_id.into(),
                    title: lang.pick("将该图片贴图置顶到桌面 (Pin)", "Pin Pasted Image to Desktop").into(),
                    subtitle: format!("{width}×{height} PNG · {file_kb} KB"),
                    category: ResultCategory::Plugin,
                    score: 10_550,
                    icon: IconSpec::Monogram("PIN".into()),
                    badge: Some("PIN".into()),
                    copy_text: None,
                    actions: vec![ActionSpec {
                        id: "pin_image".into(),
                        label: lang.pick("桌面贴图", "Pin Image").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::PluginExecute {
                            plugin_id: PLUGIN_CAPTURE.into(),
                            action_id: "pin_image".into(),
                            payload: serde_json::json!({ "path": path }),
                        },
                    }],
                    preview: Some(PreviewSpec::ImagePreview { path: path.clone(), width: *width, height: *height }),
                });
            }
            items.push(ResultItem {
                id: "super:img:open".into(),
                provider_id: provider_id.into(),
                title: lang.pick("打开粘贴的图片", "Open Pasted Image").into(),
                subtitle: format!("{width}×{height} PNG · {file_kb} KB · {path}"),
                category: ResultCategory::File,
                score: 10_500,
                icon: IconSpec::Monogram("IMG".into()),
                badge: Some(format!("{width}×{height}")),
                copy_text: Some(path.clone()),
                actions: vec![
                    ActionSpec {
                        id: "open".into(),
                        label: lang.pick("用系统看图打开", "Open Image").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::LaunchPath { path: path.clone(), args: None, working_dir: None },
                    },
                    ActionSpec {
                        id: "reveal".into(),
                        label: lang.pick("在资源管理器定位", "Reveal in Explorer").into(),
                        shortcut: None,
                        kind: ActionKind::RevealInExplorer { path: path.clone() },
                    },
                ],
                preview: Some(PreviewSpec::ImagePreview { path: path.clone(), width: *width, height: *height }),
            });
            items.push(ResultItem {
                id: "super:img:b64".into(),
                provider_id: provider_id.into(),
                title: lang.pick("复制图片为 Base64 Data URI", "Copy Image as Base64 Data URI").into(),
                subtitle: lang.pick("按回车按需编码 data:image/png;base64,...（零搜索期内存开销）", "Encodes data:image/png;base64,... lazily on Enter (0 query RAM)").into(),
                category: ResultCategory::Calc,
                score: 10_400,
                icon: IconSpec::Monogram("B64".into()),
                badge: Some("BASE64".into()),
                copy_text: None,
                actions: vec![ActionSpec {
                    id: "copy_b64".into(),
                    label: lang.pick("编码并复制 Base64", "Encode & Copy Base64").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::InternalCommand {
                        command: InternalCommandKind::CopyImageAsBase64 { path: path.clone() },
                    },
                }],
                preview: Some(PreviewSpec::ImagePreview { path: path.clone(), width: *width, height: *height }),
            });
            items.push(ResultItem {
                id: "super:img:reveal".into(),
                provider_id: provider_id.into(),
                title: lang.pick("在资源管理器中定位该图片文件", "Reveal Image File in Explorer").into(),
                subtitle: path.clone(),
                category: ResultCategory::Folder,
                score: 10_300,
                icon: IconSpec::Monogram("DIR".into()),
                badge: Some("PNG".into()),
                copy_text: Some(path.clone()),
                actions: vec![ActionSpec {
                    id: "reveal".into(),
                    label: lang.pick("在资源管理器定位", "Reveal in Explorer").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::RevealInExplorer { path: path.clone() },
                }],
                preview: Some(PreviewSpec::ImagePreview { path: path.clone(), width: *width, height: *height }),
            });
        }
        AttachedContext::Files { paths } => {
            if let Some(first) = paths.first() {
                let image_paths: Vec<String> = paths
                    .iter()
                    .filter(|p| is_supported_image_path(Path::new(p)))
                    .cloned()
                    .collect();
                if image_paths.len() >= 2 {
                    items.extend(build_multi_image_super_match(
                        provider_id,
                        paths,
                        &image_paths,
                        bridge,
                        has_capture,
                        lang,
                    ));
                } else {
                    if paths.len() == 1 && image_paths.len() == 1 {
                        append_single_image_file_actions(&mut items, provider_id, first, (has_capture, has_ocr), lang);
                    }
                    if paths.len() == 1 && let Some(br) = bridge {
                        let ext_lower = Path::new(first)
                            .extension()
                            .and_then(|s| s.to_str())
                            .map(str::to_ascii_lowercase)
                            .unwrap_or_default();
                        for spec in br.file_actions_for(first, &ext_lower) {
                            let dup_builtin = image_paths.len() == 1
                                && ((has_ocr && matches!(spec.id.as_str(), "plug:dev.tomoyo.ocr:ocr_image" | "plug:dev.tomoyo.ocr:ocr_file"))
                                    || (has_capture && spec.id == "plug:dev.tomoyo.capture:pin_image"));
                            if !dup_builtin && !items.iter().any(|it| it.title == spec.label) {
                                items.push(ResultItem {
                                    id: format!("super:file:{}", spec.id),
                                    provider_id: provider_id.into(),
                                    title: spec.label.clone(),
                                    subtitle: first.clone(),
                                    category: ResultCategory::Plugin,
                                    score: 10_520,
                                    icon: IconSpec::Monogram("✦".into()),
                                    badge: Some(lang.pick("插件", "PLUGIN").into()),
                                    copy_text: None,
                                    actions: vec![spec],
                                    preview: Some(PreviewSpec::FilePreview { path: first.clone() }),
                                });
                            }
                        }
                    } else if paths.len() >= 2 && let Some(br) = bridge {
                        for spec in br.multi_file_actions_for(paths) {
                            items.push(ResultItem {
                                id: format!("super:multi:{}", spec.id),
                                provider_id: provider_id.into(),
                                title: spec.label.clone(),
                                subtitle: format!("{} {}", paths.len(), lang.pick("个文件批量动作", "files action")),
                                category: ResultCategory::Plugin,
                                score: 10_600,
                                icon: IconSpec::Monogram("✦".into()),
                                badge: Some(lang.pick("批量", "BATCH").into()),
                                copy_text: None,
                                actions: vec![spec],
                                preview: None,
                            });
                        }
                    }
                }

                let joined = paths.join("\n");
                let parent = Path::new(first)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| first.clone());

                items.push(ResultItem {
                    id: "super:files:copy_paths".into(),
                    provider_id: provider_id.into(),
                    title: match lang {
                        Lang::Zh => format!("复制已粘贴的 {} 个文件路径", paths.len()),
                        Lang::En => format!("Copy {} Pasted File Path(s)", paths.len()),
                    },
                    subtitle: first.clone(),
                    category: ResultCategory::File,
                    score: 10_350,
                    icon: IconSpec::ShellPath(first.clone()),
                    badge: Some(format!("{} files", paths.len())),
                    copy_text: Some(joined.clone()),
                    actions: vec![ActionSpec {
                        id: "copy".into(),
                        label: lang.pick("复制全部路径", "Copy All Paths").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::CopyText { text: joined, paste_immediately: false },
                    }],
                    preview: Some(PreviewSpec::FilePreview { path: first.clone() }),
                });

                items.push(ResultItem {
                    id: "super:files:terminal".into(),
                    provider_id: provider_id.into(),
                    title: lang.pick("在文件所在目录打开终端", "Open Terminal at File Directory").into(),
                    subtitle: parent.clone(),
                    category: ResultCategory::Folder,
                    score: 10_200,
                    icon: IconSpec::Monogram("CMD".into()),
                    badge: Some("TERM".into()),
                    copy_text: Some(parent.clone()),
                    actions: vec![ActionSpec {
                        id: "term".into(),
                        label: lang.pick("打开终端", "Open Terminal").into(),
                        shortcut: Some("Enter".into()),
                        kind: ActionKind::OpenTerminalAt { dir: parent },
                    }],
                    preview: None,
                });
            }
        }
    }

    items.push(ResultItem {
        id: "super:clear".into(),
        provider_id: provider_id.into(),
        title: lang.pick("清除当前粘贴胶囊（或按 Backspace）", "Clear Attached Capsule (or press Backspace)").into(),
        subtitle: lang.pick("返回普通搜索模式", "Return to normal search mode").into(),
        category: ResultCategory::System,
        score: 9_900,
        icon: IconSpec::Monogram("CLR".into()),
        badge: Some("ESC".into()),
        copy_text: None,
        actions: vec![ActionSpec {
            id: "clear".into(),
            label: lang.pick("清除粘贴胶囊", "Clear Capsule").into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::InternalCommand { command: InternalCommandKind::ClearAttachedContext },
        }],
        preview: None,
    });

    if !f.is_empty() {
        items.retain(|it| {
            it.title.to_lowercase().contains(&f)
                || it.subtitle.to_lowercase().contains(&f)
                || score_match(filter, &IndexedText::new(&it.title)).is_some()
        });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_multi_image_merge_actions_when_two_or_more_images_attached() {
        let attached = AttachedContext::Files {
            paths: vec![r"C:\tmp\r1.jpg".into(), r"C:\tmp\r2.png".into(), r"C:\tmp\r3.webp".into()],
        };
        let items = build_super_match_items("sys", &attached, "", None, (true, true), Lang::Zh);
        assert!(items.iter().any(|i| i.id == "super:img_merge:vertical" && i.score == 10_950));
        assert!(items.iter().any(|i| i.id == "super:img_merge:horizontal"));
        assert!(items.iter().any(|i| i.id == "super:img_merge:grid"));
        assert!(items.iter().any(|i| i.id == "super:img_merge:studio"));
        assert!(!items.iter().any(|i| i.id == "super:files:sha256"));

        let disabled_items = build_super_match_items("sys", &attached, "", None, (false, false), Lang::Zh);
        assert!(!disabled_items.iter().any(|i| i.id.starts_with("super:img_merge:")));
    }
}
