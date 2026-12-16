//! Lightweight native zero-WebView Linux Super Panel (`Alt+Q` / tray / IPC) with async inline translation.

use crate::actions::{
    execute_action, read_clipboard_files, read_primary_selection_text, set_clipboard_text,
    shell_open,
};
use crate::context_card::{classify_text_kind, normalize_url, TextKind};
use crate::inline_trans_shared::{
    run_plugin_quick_translate, should_auto_inline_translate, InlineTransState,
};
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use crate::linux::{tomoyo_linux_super_panel_set_trans, tomoyo_linux_super_panel_show};
use crate::renderer::Rgb;
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tomoyo_core::{
    format_css_font_stack, is_safe_http_url, percent_encode_query, pinned_super_panel_flows,
    Lang, TomoyoConfig, PLUGIN_CAPTURE, PLUGIN_CLIPBOARD, PLUGIN_NOTES, PLUGIN_OCR,
    PLUGIN_TRANSLATE,
};
use tomoyo_plugin_host::PluginHost;
use tomoyo_protocol::{ActionKind, AttachedContext, OpenWebViewRequest};

#[derive(Debug, Clone)]
pub(super) enum LinuxSuperKind {
    OpenTranslator(String),
    OpenUrl(String),
    WebSearch(String),
    CopyText { text: String, toast: String },
    FillLauncher(String),
    AttachFiles(Vec<String>),
    RunFlow { flow_id: String, input: String },
    CoreAction(ActionKind),
}

fn append_pinned_flows(actions: &mut Vec<LinuxSuperAction>, input: &str, max_total: usize) {
    let flows = pinned_super_panel_flows();
    if flows.is_empty() { return; }
    while actions.len() + flows.len() > max_total && actions.len() > 1 { actions.pop(); }
    for f in flows {
        if actions.len() >= max_total { break; }
        actions.push(LinuxSuperAction {
            label: format!("⚡ {}", f.name),
            kind: LinuxSuperKind::RunFlow { flow_id: f.id, input: input.into() },
        });
    }
}

#[derive(Debug, Clone)]
pub(super) struct LinuxSuperAction {
    pub label: String,
    pub kind: LinuxSuperKind,
}

static SP_TRANS_SEQ: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static PENDING_ACTIONS: RefCell<Vec<LinuxSuperAction>> = const { RefCell::new(Vec::new()) };
    static LAST_INLINE_STATE: RefCell<(u64, Option<String>, Option<String>)> = const { RefCell::new((0, None, None)) };
}

fn rgb_u32(c: Rgb) -> u32 {
    ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32)
}

pub(super) fn format_inline_meta(engine_name: &str, phonetic: Option<&str>) -> String {
    match phonetic.map(str::trim).filter(|s| !s.is_empty()) {
        Some(ph) => format!("/{ph}/ · {engine_name}"),
        None => engine_name.to_string(),
    }
}

unsafe extern "C" fn on_super_panel_pick(_ctx: *mut c_void, idx: c_int) {
    if idx == -10 || idx == -11 {
        let act = LAST_INLINE_STATE.with(|cell| {
            let (_seq, src, tr) = &*cell.borrow();
            if idx == -10 {
                tr.clone().map(|text| LinuxSuperAction {
                    label: String::new(),
                    kind: LinuxSuperKind::CopyText { text, toast: "✓ 已复制译文".into() },
                })
            } else {
                src.clone().map(|text| LinuxSuperAction {
                    label: String::new(),
                    kind: LinuxSuperKind::OpenTranslator(text),
                })
            }
        });
        PENDING_ACTIONS.with(|cell| cell.borrow_mut().clear());
        if let Some(a) = act {
            schedule_on_ui(move || with_current_core(|st| st.exec_linux_super_action(a)));
        }
        return;
    }

    let picked = PENDING_ACTIONS.with(|cell| {
        let mut list = cell.borrow_mut();
        let out = (idx >= 0).then(|| list.get(idx as usize).cloned()).flatten();
        list.clear();
        out
    });
    if let Some(act) = picked {
        schedule_on_ui(move || with_current_core(|st| st.exec_linux_super_action(act)));
    }
}

fn apply_inline_trans_ui(seq: u64, state: InlineTransState) {
    match state {
        InlineTransState::Ready { translated, engine_name, phonetic, dict } => {
            LAST_INLINE_STATE.with(|cell| {
                let mut g = cell.borrow_mut();
                if g.0 == seq {
                    g.2 = Some(translated.clone());
                }
            });
            let meta = format_inline_meta(&engine_name, phonetic.as_deref());
            let c_tr = CString::new(translated).unwrap_or_default();
            let c_meta = CString::new(meta).unwrap_or_default();
            let c_dict = CString::new(dict.unwrap_or_default()).unwrap_or_default();
            unsafe {
                tomoyo_linux_super_panel_set_trans(seq, 1, c_tr.as_ptr(), c_meta.as_ptr(), c_dict.as_ptr());
            }
        }
        InlineTransState::Error { message } => {
            let c_msg = CString::new(message).unwrap_or_default();
            let empty = c"";
            unsafe {
                tomoyo_linux_super_panel_set_trans(seq, 0, c_msg.as_ptr(), empty.as_ptr(), empty.as_ptr());
            }
        }
        InlineTransState::Hidden | InlineTransState::Loading => {}
    }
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
            if spec.id == "plug:dev.tomoyo.notes:save_selection_note" {
                has_plugin_note_action = true;
            }
            if !actions.iter().any(|a| a.label == spec.label) {
                push(&mut actions, &spec.label, LinuxSuperKind::CoreAction(spec.kind));
            }
        }
        push(&mut actions, lang.pick("网页搜索", "Web Search"), LinuxSuperKind::WebSearch(raw.into()));
        if has_notes && !has_plugin_note_action {
            let snip: String = raw.replace(['\r', '\n'], " ").chars().take(180).collect();
            push(&mut actions, lang.pick("存为速记", "Save Note"), LinuxSuperKind::FillLauncher(format!("note + {snip}")));
        }
        push(&mut actions, lang.pick("复制纯文本", "Copy Text"), LinuxSuperKind::CopyText {
            text: raw.into(), toast: lang.pick("✓ 已复制纯文本", "✓ Copied text").into(),
        });
        actions.truncate(6);
        append_pinned_flows(&mut actions, raw, 6);
        return (hdr, actions);
    }

    if let Some(paths) = clip_files.filter(|p| !p.is_empty()) {
        let first = &paths[0];
        let name = Path::new(first).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| first.clone());
        let hdr = if paths.len() > 1 { format!("文件 ({}): {name}", paths.len()) } else { format!("文件: {name}") };
        let dir = Path::new(first).parent().filter(|_| !Path::new(first).is_dir()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| first.clone());
        let all_imgs = paths.iter().all(|p| tomoyo_core::image_decode::is_supported_image_path(Path::new(p)));
        if all_imgs && paths.len() >= 2 && has_cap {
            let cap = |id: &str, l: &str| ActionKind::PluginExecute { plugin_id: PLUGIN_CAPTURE.into(), action_id: id.into(), payload: serde_json::json!({ "paths": paths, "layout": l, "gap": 8, "padding": 12, "copy": true, "save": true, "reveal": true }) };
            push(&mut actions, lang.pick("竖向拼长图", "Vertical Stitch"), LinuxSuperKind::CoreAction(cap("merge_vertical", "vertical")));
            push(&mut actions, lang.pick("横向拼图", "Horizontal Stitch"), LinuxSuperKind::CoreAction(cap("merge_horizontal", "horizontal")));
            push(&mut actions, lang.pick("拼图工作台", "Merge Studio"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute { plugin_id: PLUGIN_CAPTURE.into(), action_id: "open_merge_studio".into(), payload: serde_json::json!({ "paths": paths, "layout": "vertical" }) }));
        }
        push(&mut actions, lang.pick("Tomoyo 智能匹配", "Tomoyo Match"), LinuxSuperKind::AttachFiles(paths.to_vec()));
        push(&mut actions, lang.pick("复制文件路径", "Copy Paths"), LinuxSuperKind::CopyText { text: paths.join("\n"), toast: lang.pick("✓ 已复制文件路径", "✓ Copied paths").into() });
        push(&mut actions, lang.pick("在此打开终端", "Open Terminal"), LinuxSuperKind::CoreAction(ActionKind::OpenTerminalAt { dir }));
        if all_imgs && paths.len() == 1 && has_ocr { push(&mut actions, lang.pick("离线识图 OCR", "Offline OCR"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute { plugin_id: PLUGIN_OCR.into(), action_id: "ocr_file".into(), payload: serde_json::json!({ "path": first }) })); }
        if all_imgs && paths.len() == 1 && has_cap { push(&mut actions, lang.pick("桌面贴图", "Pin Image"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute { plugin_id: PLUGIN_CAPTURE.into(), action_id: "pin_image".into(), payload: serde_json::json!({ "path": first }) })); }
        if paths.len() == 1 {
            for spec in host.file_actions_for_path(first) {
                if actions.len() >= 6 { break; }
                let dup = all_imgs && ((has_ocr && spec.id == "plug:dev.tomoyo.ocr:ocr_image") || (has_cap && spec.id == "plug:dev.tomoyo.capture:pin_image"));
                if !dup && !actions.iter().any(|a| a.label == spec.label) { push(&mut actions, &spec.label, LinuxSuperKind::CoreAction(spec.kind)); }
            }
        } else {
            for spec in host.multi_file_actions_for(paths) {
                if actions.len() >= 6 { break; }
                let dup = all_imgs && has_cap && spec.id.starts_with("plug:dev.tomoyo.capture:merge_");
                if !dup && !actions.iter().any(|a| a.label == spec.label) { push(&mut actions, &spec.label, LinuxSuperKind::CoreAction(spec.kind)); }
            }
        }
        actions.truncate(6);
        return (hdr, actions);
    }

    if has_cap {
        push(&mut actions, lang.pick("区域截图", "Region Capture"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute { plugin_id: PLUGIN_CAPTURE.into(), action_id: "run_region".into(), payload: serde_json::json!({ "mode": "region" }) }));
        push(&mut actions, lang.pick("桌面贴图", "Pin Clipboard"), LinuxSuperKind::CoreAction(ActionKind::PluginExecute { plugin_id: PLUGIN_CAPTURE.into(), action_id: "run_pin_clipboard".into(), payload: serde_json::json!({ "mode": "pin_clipboard" }) }));
    }
    if has_tr { push(&mut actions, lang.pick("多源翻译", "Translator"), LinuxSuperKind::OpenTranslator(String::new())); }
    if has_clip { push(&mut actions, lang.pick("剪贴板历史", "Clipboard"), LinuxSuperKind::FillLauncher("cb ".into())); }
    if has_notes { push(&mut actions, lang.pick("快速备忘录", "Quick Notes"), LinuxSuperKind::FillLauncher("note ".into())); }
    push(&mut actions, lang.pick("呼出 Tomoyo", "Open Tomoyo"), LinuxSuperKind::FillLauncher(String::new()));
    actions.truncate(6);
    append_pinned_flows(&mut actions, "", 6);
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

impl AppCore {
    pub(super) fn open_super_panel(&mut self) {
        let recent_rich_clip = self.last_rich_clip_at.is_some_and(|t| t.elapsed() <= Duration::from_secs(20));
        let sel = read_primary_selection_text();
        let files = if recent_rich_clip || sel.is_none() { read_clipboard_files() } else { None };
        let now_unix = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let recent_clip = self.last_clip_snapshot.as_ref().filter(|s| now_unix.saturating_sub(s.captured_at_unix) <= 30).map(|s| s.text.as_str());
        let (eff_sel, eff_files) = pick_super_panel_source(sel.as_deref(), files.as_deref(), recent_clip, recent_rich_clip);
        let Ok(cfg) = self.config.read().map(|c| c.clone()) else { return; };
        let (header, actions) = build_linux_super_actions(eff_sel, eff_files, &cfg, &self.plugin_host, self.lang);
        if actions.is_empty() { return; }

        let inline_spec = eff_sel
            .map(str::trim)
            .filter(|raw| {
                cfg.is_plugin_enabled(PLUGIN_TRANSLATE)
                    && should_auto_inline_translate(
                        raw,
                        classify_text_kind(raw).as_str(),
                        cfg.super_panel.auto_translate_selection,
                    )
            })
            .and_then(|raw| {
                self.plugin_host
                    .resolve_stdio_oneshot(PLUGIN_TRANSLATE)
                    .map(|spec| (raw.to_string(), spec))
            });

        let (show_inline, seq) = if let Some((ref src, _)) = inline_spec {
            let s = SP_TRANS_SEQ.fetch_add(1, Ordering::Relaxed);
            LAST_INLINE_STATE.with(|cell| *cell.borrow_mut() = (s, Some(src.clone()), None));
            (1, s)
        } else {
            LAST_INLINE_STATE.with(|cell| *cell.borrow_mut() = (0, None, None));
            (0, 0)
        };

        let c_hdr = CString::new(header).unwrap_or_default();
        let c_labels: Vec<CString> = actions.iter().map(|a| CString::new(a.label.as_str()).unwrap_or_default()).collect();
        let ptrs: Vec<*const c_char> = c_labels.iter().map(|c| c.as_ptr()).collect();
        let font_css = CString::new(format_css_font_stack(&self.typography.font_family, "sans-serif")).unwrap_or_default();
        let c_loading = CString::new(self.lang.pick("正在极速翻译…", "Translating…")).unwrap_or_default();
        let c_copy = CString::new(self.lang.pick("复制译文", "Copy")).unwrap_or_default();
        let c_open = CString::new(self.lang.pick("多源对照", "Compare")).unwrap_or_default();
        PENDING_ACTIONS.with(|cell| *cell.borrow_mut() = actions);
        let sel_len = eff_sel.map_or(0, |s| s.chars().count());
        let files_cnt = eff_files.map_or(0, <[String]>::len);
        tracing::info!(sel_len, files = files_cnt, inline = show_inline == 1, actions = ptrs.len(), "Opening Linux Super Panel");
        unsafe {
            tomoyo_linux_super_panel_show(
                c_hdr.as_ptr(), ptrs.as_ptr(), ptrs.len(),
                rgb_u32(self.theme.pop_bg), rgb_u32(self.theme.text_primary), rgb_u32(self.theme.text_muted),
                rgb_u32(self.theme.border), rgb_u32(self.theme.accent), font_css.as_ptr(),
                show_inline, seq, c_loading.as_ptr(), c_copy.as_ptr(), c_open.as_ptr(),
                on_super_panel_pick, std::ptr::null_mut(),
            );
        }
        crate::linux::compositor::present_wayland_window("Tomoyo Super Panel", None, true);

        if let Some((text, spec)) = inline_spec {
            let lang = self.lang;
            let _ = std::thread::Builder::new()
                .name("tomoyo-sp-trans".into())
                .spawn(move || {
                    let outcome = run_plugin_quick_translate(&spec, &text, lang);
                    schedule_on_ui(move || apply_inline_trans_ui(seq, outcome));
                });
        }
    }

    fn exec_linux_super_action(&mut self, act: LinuxSuperAction) {
        match act.kind {
            LinuxSuperKind::OpenTranslator(text) => {
                let trimmed = text.trim();
                let initial_query = if trimmed.chars().count() <= 2000 { serde_json::json!({ "text": trimmed, "target_lang": "" }).to_string() } else { String::new() };
                let req = OpenWebViewRequest { entry: None, title: Some("Tomoyo 多源翻译".into()), initial_query, width: Some(780), height: Some(620) };
                if let Some(wv) = self.plugin_host.resolve_webview_open(PLUGIN_TRANSLATE, &req) {
                    let out = execute_action(&wv, "sp:tr", &self.plugin_host, self.theme.is_dark);
                    if let Some(t) = out.toast { self.show_toast(&t); }
                }
            }
            LinuxSuperKind::OpenUrl(url) => { let _ = shell_open(&url, None, None); }
            LinuxSuperKind::WebSearch(q) => {
                let compact: String = q.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
                if compact.is_empty() { return; }
                let tmpl = self.config.read().ok().and_then(|c| c.web_searches.first().map(|e| e.url.clone())).unwrap_or_else(|| "https://www.bing.com/search?q={q}".into());
                let url = tmpl.replace("{q}", &percent_encode_query(&compact));
                if is_safe_http_url(&url) { let _ = shell_open(&url, None, None); }
            }
            LinuxSuperKind::CopyText { text, toast } => { let _ = set_clipboard_text(&text); self.show_toast(&toast); }
            LinuxSuperKind::FillLauncher(q) => { self.show_launcher_with_query(Some(&q)); }
            LinuxSuperKind::AttachFiles(paths) => {
                self.attached = Some(AttachedContext::Files { paths });
                self.show_launcher_with_query(Some(""));
            }
            LinuxSuperKind::RunFlow { flow_id, input } => {
                self.execute_workflow(&flow_id, &input);
            }
            LinuxSuperKind::CoreAction(kind) => {
                let out = execute_action(&kind, "sp:act", &self.plugin_host, self.theme.is_dark);
                if let Some(q) = out.fill_query { self.show_launcher_with_query(Some(&q)); }
                if let Some(t) = out.toast { self.show_toast(&t); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_capped_contextual_actions_for_text_files_and_empty() {
        let mut cfg = TomoyoConfig::default();
        let host = PluginHost::new(Vec::new());
        let (_h, acts) = build_linux_super_actions(Some("https://github.com/q871958549/Tomoyo"), None, &cfg, &host, Lang::Zh);
        assert!(acts.len() <= 6 && acts.iter().any(|a| matches!(a.kind, LinuxSuperKind::OpenUrl(_))));
        let (_h2, facts) = build_linux_super_actions(None, Some(&["/tmp/a.png".into()]), &cfg, &host, Lang::Zh);
        assert!(facts.len() <= 6 && facts.iter().any(|a| matches!(a.kind, LinuxSuperKind::AttachFiles(_))));
        let (_h2m, mf) = build_linux_super_actions(None, Some(&["/tmp/a.png".into(), "/tmp/b.jpg".into()]), &cfg, &host, Lang::Zh);
        assert!(mf.len() <= 6 && mf.iter().any(|a| a.label.contains("拼长图")));
        cfg.disabled_plugins.push(PLUGIN_TRANSLATE.into());
        let (_h3, eacts) = build_linux_super_actions(None, None, &cfg, &host, Lang::Zh);
        assert!(eacts.len() <= 6 && !eacts.iter().any(|a| matches!(a.kind, LinuxSuperKind::OpenTranslator(_))));
    }

    #[test]
    fn recent_rich_clipboard_beats_stale_primary_selection() {
        let files = vec!["/tmp/shot.png".to_string()];
        assert_eq!(pick_super_panel_source(Some("stale"), Some(&files), Some("clip"), true), (None, Some(files.as_slice())));
        assert_eq!(pick_super_panel_source(Some("fresh"), Some(&files), Some("clip"), false), (Some("fresh"), None));
        assert_eq!(pick_super_panel_source(Some("  "), Some(&files), Some("clip"), false), (None, Some(files.as_slice())));
        assert_eq!(pick_super_panel_source(None, None, Some("copied"), false), (Some("copied"), None));
    }

    #[test]
    fn formats_inline_meta_and_checks_auto_translate_eligibility() {
        assert_eq!(format_inline_meta("Google 翻译", Some("həˈloʊ")), "/həˈloʊ/ · Google 翻译");
        assert_eq!(format_inline_meta("DeepL", None), "DeepL");
        assert!(should_auto_inline_translate("hello world", "plain", true));
        assert!(!should_auto_inline_translate("https://tomoyo.dev", "url", true));
    }
}
