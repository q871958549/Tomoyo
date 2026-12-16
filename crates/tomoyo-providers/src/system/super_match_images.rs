//! Multi-image merge & single-image Super Match result cards for pasted/attached files.

use serde_json::json;
use tomoyo_core::{ExternalPluginBridge, Lang, PLUGIN_CAPTURE, PLUGIN_OCR};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, PreviewSpec, ResultCategory, ResultItem,
};

struct MergeActionOpts<'a> {
    id: &'a str,
    label: &'a str,
    shortcut: Option<&'a str>,
    action_id: &'a str,
    layout: &'a str,
    gap: u32,
    padding: u32,
    radius: u32,
    cols: u32,
    sort: &'a str,
    format: &'a str,
    save: bool,
    pin: bool,
}

fn build_merge_action(image_paths: &[String], o: MergeActionOpts<'_>) -> ActionSpec {
    ActionSpec {
        id: o.id.into(),
        label: o.label.into(),
        shortcut: o.shortcut.map(Into::into),
        kind: ActionKind::PluginExecute {
            plugin_id: PLUGIN_CAPTURE.into(),
            action_id: o.action_id.into(),
            payload: json!({
                "paths": image_paths,
                "layout": o.layout,
                "align": "fit",
                "sort": o.sort,
                "gap": o.gap,
                "padding": o.padding,
                "radius": o.radius,
                "cols": o.cols,
                "bg": "#FFFFFF",
                "format": o.format,
                "copy": true,
                "save": o.save,
                "reveal": o.save && !o.pin,
                "pin": o.pin,
            }),
        },
    }
}

pub(super) fn build_multi_image_super_match(
    provider_id: &str,
    all_paths: &[String],
    image_paths: &[String],
    bridge: Option<&dyn ExternalPluginBridge>,
    has_capture: bool,
    lang: Lang,
) -> Vec<ResultItem> {
    let n = image_paths.len();
    let names_summary: Vec<String> = image_paths
        .iter()
        .take(5)
        .filter_map(|p| std::path::Path::new(p).file_name().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    let sub_names = if n > 5 {
        format!("{} … (+{})", names_summary.join(", "), n - 5)
    } else {
        names_summary.join(", ")
    };

    let kv_rows: Vec<(String, String)> = image_paths
        .iter()
        .take(8)
        .enumerate()
        .map(|(i, p)| {
            let fnm = std::path::Path::new(p)
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.clone());
            (format!("#{}", i + 1), fnm)
        })
        .collect();
    let mk_preview = |mode_title: &str| {
        Some(PreviewSpec::KeyValue {
            title: format!("{mode_title} ({n})"),
            entries: kv_rows.clone(),
        })
    };

    let mut out = if has_capture {
        vec![
        ResultItem {
            id: "super:img_merge:vertical".into(),
            provider_id: provider_id.into(),
            title: match lang {
                Lang::Zh => format!("竖向拼接为长图（{n} 张图片 · 自动对齐宽度）"),
                Lang::En => format!("Stitch Vertically into Long Image ({n} images)"),
            },
            subtitle: format!("{} · {}", lang.pick("自动复制、保存并定位成品 · Tab 选无缝/JPG/贴图", "Copy, Save & Reveal · Tab for seamless/JPG/Pin"), sub_names),
            category: ResultCategory::Plugin,
            score: 10_950,
            icon: IconSpec::Monogram("长图".into()),
            badge: Some(lang.pick("长图", "VERT").into()),
            copy_text: None,
            actions: vec![
                build_merge_action(image_paths, MergeActionOpts { id: "merge_v", label: lang.pick("竖向拼接并复制定位", "Stitch Vertically & Reveal"), shortcut: Some("Enter"), action_id: "merge_vertical", layout: "vertical", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_v_seamless", label: lang.pick("无缝竖向拼接 (0px 间距)", "Seamless Vertical (0px gap)"), shortcut: None, action_id: "merge_vertical", layout: "vertical", gap: 0, padding: 0, radius: 0, cols: 0, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_v_jpg", label: lang.pick("竖拼并保存为小体积 JPG", "Stitch Vertically as JPG"), shortcut: None, action_id: "merge_vertical", layout: "vertical", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "jpg", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_v_pin", label: lang.pick("竖拼后直接桌面贴图 (Pin)", "Stitch & Pin to Desktop"), shortcut: None, action_id: "merge_vertical", layout: "vertical", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "png", save: true, pin: true }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_v_natural", label: lang.pick("按文件名自然排序竖拼", "Natural Filename Order Vertical"), shortcut: None, action_id: "merge_vertical", layout: "vertical", gap: 8, padding: 12, radius: 0, cols: 0, sort: "natural", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_v_clip_only", label: lang.pick("仅复制到剪贴板（不落盘）", "Copy to Clipboard Only"), shortcut: None, action_id: "merge_vertical", layout: "vertical", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "png", save: false, pin: false }),
            ],
            preview: mk_preview(lang.pick("竖向拼接长图", "Vertical Stitch")),
        },
        ResultItem {
            id: "super:img_merge:horizontal".into(),
            provider_id: provider_id.into(),
            title: match lang {
                Lang::Zh => format!("横向拼接为宽图（{n} 张图片 · 自动对齐高度）"),
                Lang::En => format!("Stitch Horizontally into Wide Image ({n} images)"),
            },
            subtitle: format!("{} · {}", lang.pick("横向对比拼接 · 复制保存并定位成品 · Tab 选无缝/JPG/贴图", "Side-by-side stitch & reveal · Tab for options"), sub_names),
            category: ResultCategory::Plugin,
            score: 10_850,
            icon: IconSpec::Monogram("宽图".into()),
            badge: Some(lang.pick("宽图", "HORZ").into()),
            copy_text: None,
            actions: vec![
                build_merge_action(image_paths, MergeActionOpts { id: "merge_h", label: lang.pick("横向拼接并复制定位", "Stitch Horizontally & Reveal"), shortcut: Some("Enter"), action_id: "merge_horizontal", layout: "horizontal", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_h_seamless", label: lang.pick("无缝横向拼接 (0px 间距)", "Seamless Horizontal (0px gap)"), shortcut: None, action_id: "merge_horizontal", layout: "horizontal", gap: 0, padding: 0, radius: 0, cols: 0, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_h_jpg", label: lang.pick("横拼并保存为小体积 JPG", "Stitch Horizontally as JPG"), shortcut: None, action_id: "merge_horizontal", layout: "horizontal", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "jpg", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_h_pin", label: lang.pick("横拼后直接桌面贴图 (Pin)", "Stitch & Pin to Desktop"), shortcut: None, action_id: "merge_horizontal", layout: "horizontal", gap: 8, padding: 12, radius: 0, cols: 0, sort: "input", format: "png", save: true, pin: true }),
            ],
            preview: mk_preview(lang.pick("横向拼接宽图", "Horizontal Stitch")),
        },
        ResultItem {
            id: "super:img_merge:grid".into(),
            provider_id: provider_id.into(),
            title: match lang {
                Lang::Zh => format!("网格宫格拼图（{n} 张图片 · 自动分列）"),
                Lang::En => format!("Grid Collage ({n} images · Auto Columns)"),
            },
            subtitle: lang.pick("适合多张凭证与对比图 · Tab 可切换 2列 / 3列 / 贴图", "Great for receipts & galleries · Tab for 2-col / 3-col / Pin").into(),
            category: ResultCategory::Plugin,
            score: 10_750,
            icon: IconSpec::Monogram("宫格".into()),
            badge: Some(lang.pick("宫格", "GRID").into()),
            copy_text: None,
            actions: vec![
                build_merge_action(image_paths, MergeActionOpts { id: "merge_g", label: lang.pick("自动宫格拼图并复制定位", "Auto Grid Collage & Reveal"), shortcut: Some("Enter"), action_id: "merge_grid", layout: "grid", gap: 10, padding: 14, radius: 8, cols: 0, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_g2", label: lang.pick("2 列网格拼图", "2-Column Grid"), shortcut: None, action_id: "merge_grid", layout: "grid", gap: 10, padding: 14, radius: 8, cols: 2, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_g3", label: lang.pick("3 列网格拼图", "3-Column Grid"), shortcut: None, action_id: "merge_grid", layout: "grid", gap: 10, padding: 14, radius: 8, cols: 3, sort: "input", format: "png", save: true, pin: false }),
                build_merge_action(image_paths, MergeActionOpts { id: "merge_g_pin", label: lang.pick("宫格拼图并桌面贴图 (Pin)", "Grid & Pin to Desktop"), shortcut: None, action_id: "merge_grid", layout: "grid", gap: 10, padding: 14, radius: 8, cols: 0, sort: "input", format: "png", save: true, pin: true }),
            ],
            preview: mk_preview(lang.pick("网格宫格拼图", "Grid Collage")),
        },
        ResultItem {
            id: "super:img_merge:studio".into(),
            provider_id: provider_id.into(),
            title: lang.pick("打开拼图工作台（拖拽排序 · 间距圆角 · 实时预览）", "Open Merge Studio (Drag Reorder · Live Preview)").into(),
            subtitle: lang.pick("可视化调整顺序、背景色、圆角与导出格式 · 关闭即释放全部内存", "Interactive reorder, padding, radius & format · 0 idle RAM").into(),
            category: ResultCategory::Plugin,
            score: 10_650,
            icon: IconSpec::Monogram("拼图".into()),
            badge: Some(lang.pick("工作台", "STUDIO").into()),
            copy_text: None,
            actions: vec![ActionSpec {
                id: "open_merge_studio".into(),
                label: lang.pick("打开拼图工作台", "Open Merge Studio").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: PLUGIN_CAPTURE.into(),
                    action_id: "open_merge_studio".into(),
                    payload: json!({ "paths": image_paths, "layout": "vertical" }),
                },
            }],
            preview: mk_preview(lang.pick("拼图工作台", "Merge Studio")),
        },
    ]
    } else {
        Vec::new()
    };

    if let Some(br) = bridge {
        for spec in br.multi_file_actions_for(all_paths) {
            if spec.id.starts_with("plug:dev.tomoyo.capture:merge_")
                || spec.id == "plug:dev.tomoyo.capture:open_merge_studio"
            {
                continue;
            }
            out.push(ResultItem {
                id: format!("super:multi:{}", spec.id),
                provider_id: provider_id.into(),
                title: spec.label.clone(),
                subtitle: format!("{n} {}", lang.pick("个文件批量插件动作", "files plugin action")),
                category: ResultCategory::Plugin,
                score: 10_550,
                icon: IconSpec::Monogram("✦".into()),
                badge: Some(lang.pick("批量", "BATCH").into()),
                copy_text: None,
                actions: vec![spec],
                preview: None,
            });
        }
    }
    out
}

pub(super) fn append_single_image_file_actions(
    items: &mut Vec<ResultItem>,
    provider_id: &str,
    path: &str,
    plugins_enabled: (bool, bool),
    lang: Lang,
) {
    let (has_capture, has_ocr) = plugins_enabled;
    if has_capture {
        items.push(ResultItem {
            id: "super:file:pin_img".into(),
            provider_id: provider_id.into(),
            title: lang.pick("将该图片贴图置顶到桌面 (Pin)", "Pin Image to Desktop").into(),
            subtitle: path.to_string(),
            category: ResultCategory::Plugin,
            score: 10_620,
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
                    payload: json!({ "path": path }),
                },
            }],
            preview: Some(PreviewSpec::FilePreview { path: path.to_string() }),
        });
    }
    if has_ocr {
        items.push(ResultItem {
            id: "super:file:ocr_img".into(),
            provider_id: provider_id.into(),
            title: lang.pick("离线识图取字 OCR", "Offline OCR Text Extraction").into(),
            subtitle: path.to_string(),
            category: ResultCategory::Plugin,
            score: 10_580,
            icon: IconSpec::Monogram("OCR".into()),
            badge: Some("OCR".into()),
            copy_text: None,
            actions: vec![ActionSpec {
                id: "ocr_file".into(),
                label: lang.pick("识别图中文字", "Recognize Text").into(),
                shortcut: Some("Enter".into()),
                kind: ActionKind::PluginExecute {
                    plugin_id: PLUGIN_OCR.into(),
                    action_id: "ocr_file".into(),
                    payload: json!({ "path": path }),
                },
            }],
            preview: Some(PreviewSpec::FilePreview { path: path.to_string() }),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_actions_set_expected_reveal_flags() {
        let imgs = vec!["a.png".to_string(), "b.png".to_string()];
        let items = build_multi_image_super_match("test", &imgs, &imgs, None, true, Lang::Zh);
        let acts = &items[0].actions;
        let payload_of = |id: &str| match &acts.iter().find(|a| a.id == id).unwrap().kind {
            ActionKind::PluginExecute { payload, .. } => payload.clone(),
            _ => panic!("expected PluginExecute"),
        };
        assert_eq!(payload_of("merge_v")["reveal"], json!(true));
        assert_eq!(payload_of("merge_v_pin")["reveal"], json!(false));
        assert_eq!(payload_of("merge_v_pin")["pin"], json!(true));
        assert_eq!(payload_of("merge_v_clip_only")["reveal"], json!(false));
        assert_eq!(payload_of("merge_v_clip_only")["save"], json!(false));
    }
}
