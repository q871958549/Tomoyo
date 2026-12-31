//! Bounded, binary-safe file & metadata preview generator for the right-side preview pane.
//! Strictly caps disk reads to 8 KB so previewing multi-GB files never spikes RAM or I/O.

pub(crate) use crate::preview_format::format_aligned_table;
use crate::preview_format::{
    format_delimited_table_preview, format_json_preview, format_size, is_known_binary_ext,
};
use crate::Lang;
use chrono::{DateTime, Local};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MAX_PREVIEW_READ_BYTES: usize = 8192;
pub(crate) const MAX_PREVIEW_LINES: usize = 26;

#[derive(Debug, Clone, Default)]
pub struct ResolvedPreview {
    pub title: String,
    pub meta_line: String,
    pub badges: Vec<String>,
    pub body: String,
    pub is_monospace: bool,
    /// Optional bounded RGBA thumbnail (`(width, height, rgba_bytes)`) for image previews.
    /// Dropped immediately on hibernation -> zero lingering RAM!
    pub image_rgba: Option<(u32, u32, Vec<u8>)>,
}

/// Decodes a local image (PNG/JPEG/WebP/BMP/GIF/ICO via Win32 WIC, falling back to pure-Rust PNG)
/// into a bounded RGBA thumbnail (`<= max_w x max_h`).
pub fn read_image_thumbnail(path_str: &str, max_w: u32, max_h: u32) -> ResolvedPreview {
    read_image_thumbnail_with_lang(path_str, max_w, max_h, Lang::Zh)
}

pub fn read_image_thumbnail_with_lang(
    path_str: &str,
    max_w: u32,
    max_h: u32,
    lang: Lang,
) -> ResolvedPreview {
    let path = Path::new(path_str);
    let title = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| lang.pick("图片预览", "Image Preview").into());
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let ext_label = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_uppercase())
        .filter(|e| !e.is_empty())
        .unwrap_or_else(|| "IMG".into());

    let decoded = crate::wic_thumb::decode_image_thumbnail_wic(path, max_w, max_h)
        .or_else(|| crate::wic_thumb::decode_png_thumbnail(path, max_w, max_h));

    let path_lbl = lang.pick("路径", "Path");
    match decoded {
        Some((sw, sh, dw, dh, rgba)) => ResolvedPreview {
            title,
            meta_line: format!("{ext_label} · {sw}×{sh} · {}", format_size(file_size)),
            body: format!("{path_lbl}: {path_str}"),
            is_monospace: false,
            image_rgba: Some((dw, dh, rgba)),
            ..Default::default()
        },
        None => ResolvedPreview {
            title,
            meta_line: format!("{} · {}", lang.pick("图片", "Image"), format_size(file_size)),
            body: format!(
                "{path_lbl}: {path_str}\n\n{}",
                lang.pick(
                    "（暂不支持解码该图片格式缩略图，按回车可直接打开）",
                    "(Thumbnail preview unavailable for this format; press Enter to open)"
                )
            ),
            is_monospace: false,
            ..Default::default()
        },
    }
}

/// Safely reads bounded metadata + text snippet for a file or folder path.
pub fn read_file_preview(path_str: &str) -> ResolvedPreview {
    read_file_preview_with_lang(path_str, Lang::Zh)
}

pub fn read_file_preview_with_lang(path_str: &str, lang: Lang) -> ResolvedPreview {
    let path = Path::new(path_str);
    let title = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path_str.to_string());

    let Ok(meta) = std::fs::metadata(path) else {
        return ResolvedPreview {
            title,
            meta_line: lang.pick("不可访问", "Unavailable").into(),
            body: format!(
                "{}:\n{path_str}\n\n{}",
                lang.pick("路径", "Path"),
                lang.pick("文件无法访问或已被移动删除。", "File is not accessible or no longer exists.")
            ),
            is_monospace: false,
            image_rgba: None,
            badges: Vec::new(),
        };
    };

    let modified = meta
        .modified()
        .ok()
        .map(|st| {
            let dt: DateTime<Local> = st.into();
            dt.format("%Y-%m-%d %H:%M").to_string()
        })
        .unwrap_or_else(|| "-".into());

    if meta.is_dir() {
        const MAX_COLLECTED: usize = 256;
        const MAX_COUNT: usize = 5_000;
        let mut collected: Vec<(bool, String)> = Vec::new();
        let mut total = 0usize;
        let mut count_capped = false;
        if let Ok(rd) = std::fs::read_dir(path) {
            for ent in rd.flatten() {
                total += 1;
                if collected.len() < MAX_COLLECTED {
                    let is_d = ent.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    collected.push((is_d, ent.file_name().to_string_lossy().into_owned()));
                }
                if total >= MAX_COUNT {
                    count_capped = true;
                    break;
                }
            }
        }
        collected.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
        });
        let shown = collected.len().min(18);
        let dir_mark = lang.pick("[目录] ", "[DIR] ");
        let file_pad = lang.pick("       ", "      ");
        let entries_preview: Vec<String> = collected
            .iter()
            .take(shown)
            .map(|(is_d, name)| format!("{}{name}", if *is_d { dir_mark } else { file_pad }))
            .collect();
        let total_txt = if count_capped {
            format!("{MAX_COUNT}+")
        } else {
            total.to_string()
        };
        let body = if entries_preview.is_empty() {
            lang.pick("（空文件夹）", "(Empty folder)").into()
        } else {
            let mut s = entries_preview.join("\n");
            if total > shown {
                let rem = total - shown;
                s.push_str(&match lang {
                    Lang::Zh => format!("\n... 还有 {rem}{} 项", if count_capped { "+" } else { "" }),
                    Lang::En => format!("\n... +{rem}{} more entries", if count_capped { "+" } else { "" }),
                });
            }
            s
        };
        let meta_line = match lang {
            Lang::Zh => format!("文件夹 · 共 {total_txt} 项 · 修改于 {modified}"),
            Lang::En => format!("Folder · {total_txt} items · Modified {modified}"),
        };
        return ResolvedPreview {
            title,
            meta_line,
            body,
            is_monospace: true,
            image_rgba: None,
            badges: Vec::new(),
        };
    }

    let size = meta.len();
    let size_str = format_size(size);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "ico" | "tif" | "tiff"
    ) && size <= 16 * 1024 * 1024
    {
        return read_image_thumbnail_with_lang(path_str, 280, 220, lang);
    }

    if let Some(rich) = crate::preview_docs::try_preview_document(path, &ext, &title, size, &size_str, &modified) {
        return rich;
    }

    let meta_line = format!(
        "{} · {} · {}",
        if ext.is_empty() { "FILE".into() } else { ext.to_uppercase() },
        size_str,
        modified
    );

    if size == 0 {
        return ResolvedPreview {
            title,
            meta_line,
            body: lang.pick("（空文件）", "(Empty file)").into(),
            is_monospace: false,
            image_rgba: None,
            badges: Vec::new(),
        };
    }

    // Bounded read (<= 8 KB)
    let mut buf = vec![0u8; (size as usize).min(MAX_PREVIEW_READ_BYTES)];
    let Ok(mut f) = File::open(path) else {
        return ResolvedPreview {
            title,
            meta_line,
            body: format!(
                "{}:\n{path_str}\n\n{}",
                lang.pick("路径", "Path"),
                lang.pick("（无法读取文件内容）", "(Unable to read file contents)")
            ),
            is_monospace: false,
            image_rgba: None,
            badges: Vec::new(),
        };
    };
    let n = f.read(&mut buf).unwrap_or(0);
    buf.truncate(n);

    // Binary file detection: NUL byte in first 512 bytes or non-UTF8 binary extension
    let inspect_len = buf.len().min(512);
    let has_nul = buf[..inspect_len].contains(&0);
    if has_nul || is_known_binary_ext(&ext) {
        let body = match lang {
            Lang::Zh => format!(
                "二进制 / 媒体文件\n\n路径：\n{path_str}\n\n大小：{size_str}（{size} 字节）\n修改时间：{modified}\n\n提示：回车打开 · Tab 定位目录 / 终端 · 拖拽可投递到其他应用"
            ),
            Lang::En => format!(
                "Binary / Media File\n\nPath:\n{path_str}\n\nSize: {size_str} ({size} bytes)\nModified: {modified}\n\nTip: Press Enter to open · Tab for Explorer / Terminal · Drag row to drop elsewhere"
            ),
        };
        return ResolvedPreview {
            title,
            meta_line,
            body,
            is_monospace: false,
            image_rgba: None,
            badges: Vec::new(),
        };
    }

    let text = String::from_utf8_lossy(&buf);
    let trimmed = text.trim();
    if ext == "json"
        && size as usize <= MAX_PREVIEW_READ_BYTES
        && let Some(pretty) = format_json_preview(trimmed)
    {
        return ResolvedPreview {
            title,
            meta_line: match lang {
                Lang::Zh => format!("JSON（已格式化） · {size_str} · {modified}"),
                Lang::En => format!("JSON (Formatted) · {size_str} · {modified}"),
            },
            body: pretty,
            is_monospace: true,
            image_rgba: None,
            badges: Vec::new(),
        };
    }
    if matches!(ext.as_str(), "csv" | "tsv")
        && let Some((cols, rows, formatted)) = format_delimited_table_preview(trimmed, ext == "tsv")
    {
        let kind = if ext == "tsv" { "TSV" } else { "CSV" };
        return ResolvedPreview {
            title,
            meta_line: match lang {
                Lang::Zh => format!("{kind} · {cols} 列 / {rows} 行预览 · {size_str} · {modified}"),
                Lang::En => format!("{kind} · {cols} cols / {rows} rows · {size_str} · {modified}"),
            },
            body: formatted,
            is_monospace: true,
            image_rgba: None,
            badges: Vec::new(),
        };
    }

    let mut lines: Vec<String> = text
        .lines()
        .take(MAX_PREVIEW_LINES)
        .map(|l| l.replace('\t', "  "))
        .collect();
    if size as usize > MAX_PREVIEW_READ_BYTES || text.lines().count() > MAX_PREVIEW_LINES {
        lines.push(lang.pick("...（预览已截断）", "... (preview truncated)").into());
    }

    ResolvedPreview {
        title,
        meta_line,
        body: lines.join("\n"),
        is_monospace: true,
        image_rgba: None,
        badges: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_prints_minified_json_file_preview() {
        let p = std::env::temp_dir().join(format!("tomoyo_prev_{}.json", std::process::id()));
        std::fs::write(&p, r#"{"app":"Tomoyo","port":8080,"ok":true}"#).unwrap();
        let prev = read_file_preview_with_lang(p.to_str().unwrap(), Lang::En);
        assert!(prev.meta_line.starts_with("JSON (Formatted)"));
        assert!(prev.body.contains("\"app\": \"Tomoyo\""));
        assert!(prev.body.lines().count() >= 4);
        let prev_zh = read_file_preview(p.to_str().unwrap());
        assert!(prev_zh.meta_line.starts_with("JSON（已格式化）"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn sorts_folder_entries_dirs_first_case_insensitive() {
        let dir = std::env::temp_dir().join(format!("tomoyo_dir_sort_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("zeta")).unwrap();
        std::fs::create_dir_all(dir.join("Alpha")).unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        std::fs::write(dir.join("A.txt"), "a").unwrap();
        let prev = read_file_preview_with_lang(dir.to_str().unwrap(), Lang::En);
        let lines: Vec<&str> = prev.body.lines().collect();
        assert_eq!(lines.len(), 4);
        assert!(lines[0].contains("Alpha") && lines[1].contains("zeta"));
        assert!(lines[2].contains("A.txt") && lines[3].contains("b.txt"));
        assert!(prev.meta_line.starts_with("Folder · 4 items"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_csv_with_quoted_fields_into_aligned_table() {
        let p = std::env::temp_dir().join(format!("tomoyo_prev_{}.csv", std::process::id()));
        std::fs::write(&p, "name,note,count\nalpha,\"hello, world\",12\nbeta,plain,9\n").unwrap();
        let prev = read_file_preview(p.to_str().unwrap());
        assert!(prev.meta_line.contains("CSV · 3 列"));
        assert!(prev.body.contains("hello, world"));
        assert!(prev.body.contains("─┼─"));
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn falls_back_cleanly_on_truncated_large_json() {
        let p = std::env::temp_dir().join(format!("tomoyo_large_{}.json", std::process::id()));
        let big = format!("[{}]", vec!["1234567890"; 1000].join(","));
        std::fs::write(&p, big).unwrap();
        let prev = read_file_preview(p.to_str().unwrap());
        assert!(prev.meta_line.starts_with("JSON ·"));
        assert!(prev.body.contains("1234567890"));
        let _ = std::fs::remove_file(&p);
    }
}
