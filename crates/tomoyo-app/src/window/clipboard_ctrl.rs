//! Zero-overhead debounced OS clipboard event dispatcher & generic result-action shortcuts.
//!
//! Coalesces multi-step clipboard bursts (OneCommander, Explorer, Excel, Word `OleSetClipboard`
//! and `Preferred DropEffect` / `OleFlushClipboard`) with a 120 ms settle timer and reads all
//! required formats in ONE `< 0.3 ms` lock so Tomoyo never triggers `CLIPBRD_E_CANT_OPEN`.

use super::AppShell;
use crate::actions::{
    cache_png_bytes, clipboard_source_app_name, decode_and_cache_dib_bytes, execute_action,
    read_clipboard_snapshot_once, ClipboardCaptureSnapshot,
};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tomoyo_protocol::{ActionKind, ClipboardSnapshot, OpenWebViewRequest, PluginEventKind, PluginEventPayload};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, KillTimer, SetTimer};

pub(super) const TIMER_CLIP_DEBOUNCE: usize = 1009;
const CLIP_DEBOUNCE_MS: u32 = 120;
const CLIP_BUSY_BACKOFF_MS: [u32; 4] = [120, 200, 350, 500];
static CLIP_BUSY_RETRIES: AtomicU8 = AtomicU8::new(0);

impl AppShell {
    pub(super) fn sync_clipboard_listener(&mut self) {
        if self.tray.is_none() {
            return;
        }
        let need = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardText)
            || self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardImage);
        if need && !self.clip_listener_active {
            let ok = unsafe { AddClipboardFormatListener(self.hwnd).is_ok() };
            self.clip_listener_active = ok;
            if !ok {
                tracing::warn!("AddClipboardFormatListener failed during sync");
            }
        } else if !need && self.clip_listener_active {
            unsafe {
                let _ = KillTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE);
                let _ = RemoveClipboardFormatListener(self.hwnd);
            }
            self.clip_listener_active = false;
        }
    }

    pub(super) fn resync_clipboard_listener_after_session_change(&mut self) {
        if self.tray.is_none() {
            return;
        }
        let need = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardText)
            || self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardImage);
        if !need {
            self.sync_clipboard_listener();
            return;
        }
        unsafe {
            let _ = RemoveClipboardFormatListener(self.hwnd);
            self.clip_listener_active = AddClipboardFormatListener(self.hwnd).is_ok();
        }
        if !self.clip_listener_active {
            tracing::warn!("Failed to re-register Win32 clipboard listener after session change");
        }
    }

    pub(super) fn on_clipboard_db_external_change(&mut self) {
        if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            self.dispatch_query();
            self.invalidate();
        }
    }

    /// Defers OS clipboard inspection by `CLIP_DEBOUNCE_MS` (reset on every burst notification)
    /// so multi-step writers like OneCommander / Explorer / Office finish before Tomoyo opens it.
    pub(super) fn on_clipboard_update(&mut self) {
        CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
        if self.suppress_clipboard_capture.load(Ordering::Acquire) {
            unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE); }
            return;
        }
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE);
            let _ = SetTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE, CLIP_DEBOUNCE_MS, None);
        }
    }

    pub(super) fn on_clipboard_debounce_timer(&mut self) {
        unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE); }
        let sub_text = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardText);
        let sub_img = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardImage);
        if (!sub_text && !sub_img)
            || self.suppress_clipboard_capture.load(Ordering::Acquire)
        {
            CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
            return;
        }

        let src_app = clipboard_source_app_name();
        let want_img = sub_img && !self.inter.suppress_next_clip_img;
        match read_clipboard_snapshot_once(sub_text, want_img) {
            ClipboardCaptureSnapshot::Busy => {
                let attempt = CLIP_BUSY_RETRIES.fetch_add(1, Ordering::Relaxed) as usize;
                if let Some(&delay_ms) = CLIP_BUSY_BACKOFF_MS.get(attempt) {
                    tracing::debug!(source_app = %src_app, attempt = attempt + 1, delay_ms, "Clipboard locked; rescheduling read");
                    unsafe { let _ = SetTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE, delay_ms, None); }
                } else {
                    CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
                    self.inter.suppress_next_clip_img = false;
                    tracing::warn!(source_app = %src_app, "OpenClipboard remained busy after 4 retries; skipped update");
                }
            }
            ClipboardCaptureSnapshot::Confidential | ClipboardCaptureSnapshot::Empty => {
                CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
                self.inter.suppress_next_clip_img = false;
            }
            ClipboardCaptureSnapshot::Files(files) => {
                CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
                tracing::debug!(source_app = %src_app, count = files.len(), "Captured debounced clipboard file list");
                self.inter.suppress_next_clip_img = false;
                self.last_clip_snapshot = None;
                super::plugin_hotkeys::dispatch_clipboard_event(
                    self,
                    PluginEventKind::ClipboardText,
                    serde_json::json!({ "kind": "files", "paths": files, "source_app": src_app }),
                );
            }
            ClipboardCaptureSnapshot::Text(txt) => {
                CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
                tracing::debug!(source_app = %src_app, chars = txt.chars().count(), "Captured debounced clipboard text");
                self.inter.suppress_next_clip_img = false;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                self.last_clip_snapshot = Some(ClipboardSnapshot {
                    text: txt.chars().take(2048).collect(),
                    captured_at_unix: now,
                });
                if sub_text {
                    super::plugin_hotkeys::dispatch_clipboard_event(
                        self,
                        PluginEventKind::ClipboardText,
                        serde_json::json!({ "kind": "text", "text": txt, "source_app": src_app }),
                    );
                }
            }
            ClipboardCaptureSnapshot::ImageDib(raw_dib) => {
                self.spawn_clipboard_image_worker(src_app, move || decode_and_cache_dib_bytes(&raw_dib));
            }
            ClipboardCaptureSnapshot::ImagePng(raw_png) => {
                self.spawn_clipboard_image_worker(src_app, move || cache_png_bytes(&raw_png));
            }
        }
    }

    fn spawn_clipboard_image_worker<F>(&mut self, src_app: String, decode: F)
    where
        F: FnOnce() -> Option<(String, u32, u32, String)> + Send + 'static,
    {
        CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
        self.inter.suppress_next_clip_img = false;
        self.last_clip_snapshot = None;
        let host = Arc::clone(&self.plugin_host);
        if let Err(e) = std::thread::Builder::new().name("tomoyo-clip-img".into()).spawn(move || {
            if let Some((path, w, h, digest)) = decode() {
                let payload = PluginEventPayload::new(
                    PluginEventKind::ClipboardImage,
                    serde_json::json!({ "path": path, "width": w, "height": h, "digest": digest, "source_app": src_app }),
                );
                let _ = host.dispatch_event(None, &payload);
            }
        }) {
            tracing::warn!(error = %e, "Failed to spawn clipboard image worker thread");
        }
    }

    pub(super) fn trigger_selected_action_by_id(&mut self, action_id: &str) -> bool {
        let Some(item) = self.results.get(self.selected) else {
            return false;
        };
        if let Some(idx) = item.actions.iter().position(|a| a.id == action_id) {
            self.execute_selected(idx);
            return true;
        }
        false
    }

    pub(super) fn open_selected_or_clipboard_workbench(&mut self) {
        let docked_pid = self.take_inline_dock_plugin_and_close();
        if self.trigger_selected_action_by_id("edit_workbench") {
            return;
        }
        if let Some(wv_act) = self
            .results
            .get(self.selected)
            .and_then(|it| it.actions.iter().find(|a| matches!(a.kind, ActionKind::OpenWebView { .. })))
            .map(|a| a.kind.clone())
        {
            let out = execute_action(&wv_act, "shortcut:ctrl_e", &self.plugin_host, self.theme.is_dark);
            if let Some(t) = out.toast { self.show_toast(&t); }
            if out.hide_window { self.hide_launcher(); }
            return;
        }
        for act_id in ["open_workbench", "open_tr", "open_quiet_md", "launch_qm"] {
            if self.trigger_selected_action_by_id(act_id) {
                return;
            }
        }
        let cand_pid = self
            .results
            .get(self.selected)
            .and_then(crate::renderer::resolve_item_plugin_id)
            .map(str::to_string)
            .or(docked_pid);
        if let Some(cand) = cand_pid {
            let canon = self
                .plugin_host
                .list_plugins()
                .into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(&cand))
                .map(|p| p.id)
                .unwrap_or(cand);
            if let Some(wv_act) = self.plugin_host.resolve_webview_open(&canon, &OpenWebViewRequest::default()) {
                let out = execute_action(&wv_act, "shortcut:ctrl_e", &self.plugin_host, self.theme.is_dark);
                if let Some(t) = out.toast { self.show_toast(&t); }
                if out.hide_window { self.hide_launcher(); }
                return;
            }
        }
        self.open_clipboard_plugin_ui_if_installed();
    }

    pub(super) fn open_clipboard_plugin_ui_if_installed(&mut self) {
        let req = OpenWebViewRequest::default();
        if let Some(wv_act) = self.plugin_host.resolve_webview_open(tomoyo_core::PLUGIN_CLIPBOARD, &req) {
            let out = execute_action(&wv_act, "shortcut:ctrl_e", &self.plugin_host, self.theme.is_dark);
            if let Some(t) = out.toast { self.show_toast(&t); }
            if out.hide_window { self.hide_launcher(); }
        }
    }
}
