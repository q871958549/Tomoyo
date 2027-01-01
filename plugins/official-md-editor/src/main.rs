//! Official standalone Tomoyo plugin: Dedicated Markdown Editor powered by `s1dashu/quiet-md` (MIT).
//!
//! Strictly decoupled from Quick Notes (`dev.tomoyo.notes`) and keeps zero UI bloat inside
//! `tomoyo.exe`: discovers or SHA-256 installs `Quiet.md`, previews local `.md` files inline,
//! and opens/creates standalone Markdown documents directly in Quiet.md.

mod items;
mod quiet_discovery;
mod quiet_install;

use items::{
    build_create_doc_item, build_open_doc_item, build_primary_launcher_item, parse_create_title,
};
use quiet_discovery::{
    create_md_file, docs_dir_from, find_quiet_md, is_md_file, read_md_doc, scan_markdown_docs,
};
use std::path::{Path, PathBuf};
use tomoyo_sdk::{
    AttachedContext, ExecuteRequest, ExecuteResponse, PluginMeta, QueryContext, ResultItem,
    TomoyoPlugin,
};

const PLUGIN_ID: &str = "dev.tomoyo.markdown-editor";
const QUIET_MD_URL: &str = "https://github.com/s1dashu/quiet-md";

struct MarkdownEditorPlugin;

impl TomoyoPlugin for MarkdownEditorPlugin {
    fn meta(&self) -> PluginMeta {
        PluginMeta::new("Quiet.md Markdown 编辑器", "2.6.0")
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let custom_bin = ctx
            .plugin_settings
            .get("custom_bin_path")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let quiet_exe = find_quiet_md(custom_bin);
        let docs_dir = docs_dir_from(ctx);
        let raw_args = ctx.args.trim();
        let unquoted = raw_args.trim_matches('"').trim();
        let open_after = ctx
            .plugin_settings
            .get("open_new_in_quiet")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let mut out = Vec::new();

        if let Some(AttachedContext::Files { paths }) = &ctx.attached {
            for p_str in paths {
                let p = Path::new(p_str);
                if is_md_file(p)
                    && let Some(doc) = read_md_doc(p)
                {
                    out.push(build_open_doc_item(&doc, quiet_exe.as_deref(), 9_980));
                }
            }
        }
        if !unquoted.is_empty() {
            let p = Path::new(unquoted);
            if is_md_file(p)
                && let Some(doc) = read_md_doc(p)
            {
                out.push(build_open_doc_item(&doc, quiet_exe.as_deref(), 9_990));
                return out;
            }
        }

        if let Some(title) = parse_create_title(raw_args) {
            out.push(build_create_doc_item(&title, &docs_dir, quiet_exe.as_deref(), open_after, 9_950, false));
            return out;
        }

        if quiet_exe.is_none() || raw_args.is_empty() {
            out.push(build_primary_launcher_item(&docs_dir, quiet_exe.as_deref()));
        }

        let docs = scan_markdown_docs(&docs_dir);
        let tokens: Vec<String> = raw_args.split_whitespace().map(|t| t.to_ascii_lowercase()).collect();
        for (i, doc) in docs
            .iter()
            .filter(|d| {
                tokens.is_empty()
                    || tokens.iter().all(|t| {
                        d.title.to_ascii_lowercase().contains(t)
                            || d.path.to_string_lossy().to_ascii_lowercase().contains(t)
                            || d.body_preview.to_ascii_lowercase().contains(t)
                    })
            })
            .take(12)
            .enumerate()
        {
            out.push(build_open_doc_item(doc, quiet_exe.as_deref(), 9_400 - i as i64));
        }

        if !raw_args.is_empty() {
            out.push(build_create_doc_item(raw_args, &docs_dir, quiet_exe.as_deref(), open_after, 8_200, true));
        }
        out
    }

    fn execute(&self, req: &ExecuteRequest) -> ExecuteResponse {
        if req.action_id == "install_quiet_md" {
            quiet_install::spawn_verified_install();
            return ExecuteResponse {
                hide_window: false,
                toast: Some("正在插件后台 SHA-256 校验下载并安装 Quiet.md…".into()),
                ..Default::default()
            };
        }
        if req.action_id == "open_md_file" {
            let path_str = req.payload.get("path").and_then(|v| v.as_str()).unwrap_or("").trim();
            if path_str.is_empty() || !Path::new(path_str).is_file() {
                return ExecuteResponse { hide_window: false, toast: Some("未找到目标 Markdown 文件".into()), ..Default::default() };
            }
            let custom_bin = req
                .plugin_settings
                .get("custom_bin_path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if let Some(qm) = find_quiet_md(custom_bin) {
                quiet_install::spawn_detached_editor(&qm, path_str);
                return ExecuteResponse { hide_window: true, ..Default::default() };
            }
            return ExecuteResponse {
                hide_window: false,
                toast: Some("未检测到 Quiet.md，已打开插件安装入口".into()),
                fill_query: Some(format!("md \"{path_str}\"")),
                ..Default::default()
            };
        }
        if req.action_id != "create_and_open" {
            return ExecuteResponse::default();
        }
        let title = req.payload.get("title").and_then(|v| v.as_str()).unwrap_or("未命名文档");
        let dir = req
            .payload
            .get("dir")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let qm_exe = req.payload.get("quiet_exe").and_then(|v| v.as_str()).unwrap_or("");
        let open_after = req.payload.get("open_after").and_then(|v| v.as_bool()).unwrap_or(true);

        match create_md_file(&dir, title) {
            Ok(created) => {
                if open_after && !qm_exe.is_empty() && Path::new(qm_exe).is_file() {
                    quiet_install::spawn_detached_editor(Path::new(qm_exe), &created.to_string_lossy());
                    return ExecuteResponse {
                        hide_window: true,
                        toast: Some(format!("已新建并用 Quiet.md 打开：{}", created.file_name().unwrap_or_default().to_string_lossy())),
                        ..Default::default()
                    };
                }
                ExecuteResponse {
                    hide_window: false,
                    toast: Some(format!("已创建 Markdown 文档：{}", created.display())),
                    fill_query: Some(format!("md \"{}\"", created.display())),
                    ..Default::default()
                }
            }
            Err(e) => ExecuteResponse { hide_window: false, toast: Some(e), ..Default::default() },
        }
    }
}

fn main() {
    tomoyo_sdk::run(MarkdownEditorPlugin);
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
