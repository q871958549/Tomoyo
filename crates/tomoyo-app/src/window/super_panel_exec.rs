//! Asynchronous action execution bridge for the Windows Native Super Panel.

use super::super_panel_ctrl::{AsyncExecOutcome, WM_APP_SP_EXEC_DONE};
use super::AppShell;
use crate::actions::{execute_action, read_clipboard_text, set_clipboard_text, shell_open};
use crate::super_panel::{SuperActionKind, SuperPanelExec};
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tomoyo_core::{
    data_dir, is_safe_http_url, percent_encode_query, run_script_text_transform_in, ScriptMode,
    PLUGIN_TRANSLATE,
};
use tomoyo_protocol::{ActionKind, AttachedContext, OpenWebViewRequest};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

impl AppShell {
    pub(super) fn on_super_panel_exec(&mut self) {
        let taken = self.super_panel.exec_slot.lock().ok().and_then(|mut g| g.take());
        let Some(exec) = taken else {
            return;
        };
        let saved_fg = self.super_panel.source_fg_hwnd;
        dispatch_super_panel_exec(self, exec, saved_fg);
    }

    pub(super) fn on_super_panel_exec_done(&mut self) {
        let taken = self.super_panel.exec_done_slot.lock().ok().and_then(|mut g| g.take());
        if let Some(outcome) = taken {
            self.apply_async_exec_outcome(outcome);
        }
    }

    pub(super) fn apply_async_exec_outcome(&mut self, outcome: AsyncExecOutcome) {
        let saved_fg = self.super_panel.source_fg_hwnd;
        if let Some(q) = outcome.fill_query {
            self.show_launcher_with_query(Some(&q));
            if saved_fg != 0 {
                self.inter.prev_foreground_hwnd = saved_fg;
            }
        }
        if let Some(t) = outcome.toast {
            self.show_toast(&t);
        }
    }

    /// Launches the Multi-Engine Translator WebView immediately off the UI thread without
    /// waiting on any in-flight STDIO RPC or stalling `WH_MOUSE_LL`.
    pub(super) fn spawn_open_translator_async(&self, text: String) {
        let plugin_host = Arc::clone(&self.plugin_host);
        let is_dark = self.theme.is_dark;
        let done_slot = Arc::clone(&self.super_panel.exec_done_slot);
        let hwnd_raw = self.hwnd.0 as usize;
        let _ = std::thread::Builder::new()
            .name("tomoyo-sp-tr-open".into())
            .spawn(move || {
                let trimmed = text.trim();
                write_last_translate_request(trimmed, "");
                let initial_query = if trimmed.chars().count() <= 2000 {
                    serde_json::json!({ "text": trimmed, "target_lang": "" }).to_string()
                } else {
                    String::new()
                };
                let wv_req = OpenWebViewRequest {
                    entry: None,
                    title: Some("Tomoyo 多源翻译".into()),
                    initial_query,
                    width: Some(780),
                    height: Some(620),
                };
                let action = plugin_host
                    .resolve_webview_open(PLUGIN_TRANSLATE, &wv_req)
                    .unwrap_or_else(|| ActionKind::PluginExecute {
                        plugin_id: PLUGIN_TRANSLATE.into(),
                        action_id: "open_tr".into(),
                        payload: serde_json::json!({ "text": trimmed, "target_lang": "" }),
                    });
                let out = execute_action(&action, "sp:open_tr", &plugin_host, is_dark);
                if let Some(toast) = out.toast {
                    tracing::warn!(toast = %toast, "Super Panel OpenTranslator reported warning");
                    notify_exec_done(
                        done_slot,
                        hwnd_raw,
                        AsyncExecOutcome { fill_query: out.fill_query, toast: Some(toast) },
                    );
                }
            });
    }

    pub(super) fn spawn_core_action_async(&self, kind: ActionKind) {
        let plugin_host = Arc::clone(&self.plugin_host);
        let is_dark = self.theme.is_dark;
        let done_slot = Arc::clone(&self.super_panel.exec_done_slot);
        let hwnd_raw = self.hwnd.0 as usize;
        let _ = std::thread::Builder::new()
            .name("tomoyo-sp-exec".into())
            .spawn(move || {
                let out = execute_action(&kind, "sp:action", &plugin_host, is_dark);
                if out.fill_query.is_some() || out.toast.is_some() {
                    notify_exec_done(
                        done_slot,
                        hwnd_raw,
                        AsyncExecOutcome { fill_query: out.fill_query, toast: out.toast },
                    );
                }
            });
    }

    pub(super) fn spawn_script_action_async(
        &self,
        keyword: String,
        title: String,
        mode: ScriptMode,
        path: PathBuf,
        input: String,
    ) {
        let clip = read_clipboard_text().unwrap_or_default();
        let done_slot = Arc::clone(&self.super_panel.exec_done_slot);
        let hwnd_raw = self.hwnd.0 as usize;
        let _ = std::thread::Builder::new()
            .name("tomoyo-sp-script".into())
            .spawn(move || {
                let toast = match mode {
                    ScriptMode::Exec => match tomoyo_providers::script_commands::spawn_script_async(&path, &input) {
                        Ok(()) => format!("✓ 已运行脚本：{title}"),
                        Err(e) => format!("⚠ {e}"),
                    },
                    ScriptMode::Inline => {
                        let dir = data_dir().join("scripts");
                        match run_script_text_transform_in(&dir, &keyword, &input, &clip, Duration::from_millis(3_000)) {
                            Ok(out) if !out.is_empty() => {
                                let copied = set_clipboard_text(&out);
                                if copied {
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
                notify_exec_done(done_slot, hwnd_raw, AsyncExecOutcome { fill_query: None, toast: Some(toast) });
            });
    }
}

fn dispatch_super_panel_exec(shell: &mut AppShell, exec: SuperPanelExec, saved_fg: isize) {
    match exec.kind {
        SuperActionKind::QuickTranslate => {}
        SuperActionKind::OpenTranslator(text) => shell.spawn_open_translator_async(text),
        SuperActionKind::CopyText { text, toast } => {
            shell.show_toast(if set_clipboard_text(&text) {
                &toast
            } else {
                shell.lang.pick("复制失败，请重试", "Copy failed. Try again.")
            });
        }
        SuperActionKind::OpenUrl(url) => {
            if is_safe_http_url(&url) && !shell_open(&url, None, None) {
                tracing::warn!(url = %url, "Super Panel OpenUrl failed");
            }
        }
        SuperActionKind::WebSearch(query) => {
            let compact: String = query.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect();
            if compact.is_empty() {
                return;
            }
            let tmpl = shell
                .config
                .read()
                .ok()
                .and_then(|c| c.web_searches.first().map(|e| e.url.clone()))
                .unwrap_or_else(|| "https://www.bing.com/search?q={q}".into());
            let url = tmpl.replace("{q}", &percent_encode_query(&compact));
            if is_safe_http_url(&url) && !shell_open(&url, None, None) {
                tracing::warn!(url = %url, "Super Panel WebSearch failed");
            }
        }
        SuperActionKind::FillLauncher(q) => {
            shell.show_launcher_with_query(Some(&q));
            if saved_fg != 0 {
                shell.inter.prev_foreground_hwnd = saved_fg;
            }
        }
        SuperActionKind::AttachFiles(paths) => {
            shell.show_launcher_with_query(Some(""));
            if saved_fg != 0 {
                shell.inter.prev_foreground_hwnd = saved_fg;
            }
            shell.attached = Some(AttachedContext::Files { paths });
            shell.dispatch_query();
            shell.invalidate();
        }
        SuperActionKind::RunFlow { flow_id, input } => shell.execute_workflow(&flow_id, &input),
        SuperActionKind::RunScript { keyword, title, mode, path, input } => {
            shell.show_toast(&format!("正在运行脚本「{title}」…"));
            shell.spawn_script_action_async(keyword, title, mode, path, input);
        }
        SuperActionKind::CoreAction(kind) => {
            if matches!(kind, ActionKind::PluginExecute { .. } | ActionKind::OpenWebView { .. }) {
                shell.spawn_core_action_async(kind);
            } else {
                let out = execute_action(&kind, "sp:action", &shell.plugin_host, shell.theme.is_dark);
                shell.apply_async_exec_outcome(AsyncExecOutcome {
                    fill_query: out.fill_query,
                    toast: out.toast,
                });
            }
        }
    }
}

fn notify_exec_done(slot: Arc<Mutex<Option<AsyncExecOutcome>>>, hwnd_raw: usize, outcome: AsyncExecOutcome) {
    if let Ok(mut g) = slot.lock() {
        *g = Some(outcome);
    }
    unsafe {
        let _ = PostMessageW(Some(HWND(hwnd_raw as *mut c_void)), WM_APP_SP_EXEC_DONE, WPARAM(0), LPARAM(0));
    }
}

fn write_last_translate_request(text: &str, target_lang: &str) {
    let dir = data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let body = serde_json::json!({ "text": text, "target_lang": target_lang }).to_string();
    let _ = std::fs::write(dir.join("last_translate_req.json"), body);
}
