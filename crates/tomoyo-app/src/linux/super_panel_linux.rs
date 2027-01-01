//! Lightweight native zero-WebView Linux Super Panel (`Alt+Q` / tray / IPC) with async inline translation.

#[path = "super_panel_linux_actions.rs"]
mod actions_builder;

use crate::actions::{
    execute_action, read_clipboard_files, read_clipboard_text, read_primary_selection_text,
    set_clipboard_text, shell_open,
};
use crate::context_card::classify_text_kind;
use crate::inline_trans_shared::{
    run_plugin_quick_translate, should_auto_inline_translate, InlineTransState,
};
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use crate::linux::{tomoyo_linux_super_panel_set_trans, tomoyo_linux_super_panel_show};
use crate::renderer::Rgb;
use actions_builder::{
    build_linux_super_actions, pick_super_panel_source, LinuxSuperAction, LinuxSuperKind,
};
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tomoyo_core::{
    data_dir, format_css_font_stack, is_safe_http_url, percent_encode_query,
    run_script_text_transform_in, ScriptMode, PLUGIN_TRANSLATE,
};
use tomoyo_protocol::{AttachedContext, OpenWebViewRequest};

#[cfg(test)]
use tomoyo_core::{Lang, TomoyoConfig};
#[cfg(test)]
use tomoyo_plugin_host::PluginHost;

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
            LinuxSuperKind::CopyText { text, toast } => {
                self.show_toast(if set_clipboard_text(&text) { &toast } else {
                    self.lang.pick("复制失败，请重试", "Copy failed. Try again.")
                });
            }
            LinuxSuperKind::FillLauncher(q) => { self.show_launcher_with_query(Some(&q)); }
            LinuxSuperKind::AttachFiles(paths) => {
                self.attached = Some(AttachedContext::Files { paths });
                self.show_launcher_with_query(Some(""));
            }
            LinuxSuperKind::RunFlow { flow_id, input } => self.execute_workflow(&flow_id, &input),
            LinuxSuperKind::RunScript { keyword, title, mode, path, input } => {
                let clip = read_clipboard_text().unwrap_or_default();
                self.show_toast(&format!("正在运行脚本「{title}」…"));
                let _ = std::thread::Builder::new().name("tomoyo-sp-script".into()).spawn(move || {
                    let toast = match mode {
                        ScriptMode::Exec => match tomoyo_providers::script_commands::spawn_script_async(&path, &input) {
                            Ok(()) => format!("✓ 已运行脚本：{title}"),
                            Err(e) => format!("⚠ {e}"),
                        },
                        ScriptMode::Inline => {
                            let dir = data_dir().join("scripts");
                            match run_script_text_transform_in(&dir, &keyword, &input, &clip, Duration::from_millis(3_000)) {
                                Ok(out) if !out.is_empty() => {
                                    if set_clipboard_text(&out) {
                                        format!("✓ {title} 已复制结果")
                                    } else {
                                        format!("⚠ {title} 结果复制失败")
                                    }
                                }
                                Ok(_) => format!("✓ {title} 已完成（无输出）"),
                                Err(e) => format!("⚠ {e}"),
                            }
                        }
                    };
                    schedule_on_ui(move || with_current_core(|st| st.show_toast(&toast)));
                });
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
#[path = "super_panel_linux_tests.rs"]
mod tests;
