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
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use tomoyo_protocol::{ActionKind, ClipboardSnapshot, OpenWebViewRequest, PluginEventKind, PluginEventPayload};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, KillTimer, PostMessageW, SetTimer, WM_APP};

pub(super) const TIMER_CLIP_DEBOUNCE: usize = 1009;
pub(super) const WM_APP_RDP_CLIP_READY: u32 = WM_APP + 56;
const CLIP_DEBOUNCE_MS: u32 = 120;
const RDP_DEBOUNCE_MS: u32 = 320;
const CLIP_BUSY_BACKOFF_MS: [u32; 5] = [120, 200, 350, 550, 800];
const RDP_BUSY_BACKOFF_MS: [u32; 6] = [250, 450, 750, 1100, 1500, 2000];
static CLIP_BUSY_RETRIES: AtomicU8 = AtomicU8::new(0);
static RDP_CLIP_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static RDP_CLIP_SLOT: Mutex<Option<(String, ClipboardCaptureSnapshot)>> = Mutex::new(None);

fn is_remote_clipboard_owner(app: &str) -> bool {
    matches!(
        app.trim().to_ascii_lowercase().as_str(),
        "rdpclip.exe" | "mstsc.exe" | "wfica32.exe" | "vmware-remotemks.exe"
    )
}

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
        let delay = if is_remote_clipboard_owner(&clipboard_source_app_name()) {
            RDP_DEBOUNCE_MS
        } else {
            CLIP_DEBOUNCE_MS
        };
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE);
            let _ = SetTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE, delay, None);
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
        if is_remote_clipboard_owner(&src_app) {
            if RDP_CLIP_IN_FLIGHT.swap(true, Ordering::AcqRel) {
                unsafe { let _ = SetTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE, RDP_DEBOUNCE_MS, None); }
                return;
            }
            let hwnd_raw = self.hwnd.0 as usize;
            let src_clone = src_app.clone();
            if let Err(e) = std::thread::Builder::new().name("tomoyo-rdp-clip".into()).spawn(move || {
                let snap = read_clipboard_snapshot_once(sub_text, want_img);
                if let Ok(mut slot) = RDP_CLIP_SLOT.lock() {
                    *slot = Some((src_clone, snap));
                }
                RDP_CLIP_IN_FLIGHT.store(false, Ordering::Release);
                unsafe {
                    let _ = PostMessageW(Some(windows::Win32::Foundation::HWND(hwnd_raw as *mut c_void)), WM_APP_RDP_CLIP_READY, WPARAM(0), LPARAM(0));
                }
            }) {
                RDP_CLIP_IN_FLIGHT.store(false, Ordering::Release);
                tracing::warn!(error = %e, "Failed to spawn RDP clipboard reader");
            }
            return;
        }
        let snap = read_clipboard_snapshot_once(sub_text, want_img);
        self.apply_clipboard_snapshot(src_app, sub_text, snap);
    }

    pub(super) fn on_rdp_clipboard_ready(&mut self) {
        let taken = RDP_CLIP_SLOT.lock().ok().and_then(|mut s| s.take());
        let Some((src_app, snap)) = taken else { return; };
        let sub_text = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardText);
        if self.suppress_clipboard_capture.load(Ordering::Acquire) {
            CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
            return;
        }
        self.apply_clipboard_snapshot(src_app, sub_text, snap);
    }

    fn apply_clipboard_snapshot(&mut self, src_app: String, sub_text: bool, snap: ClipboardCaptureSnapshot) {
        match snap {
            ClipboardCaptureSnapshot::Busy => {
                let schedule: &[u32] = if is_remote_clipboard_owner(&src_app) { &RDP_BUSY_BACKOFF_MS } else { &CLIP_BUSY_BACKOFF_MS };
                let attempt = CLIP_BUSY_RETRIES.fetch_add(1, Ordering::Relaxed) as usize;
                if let Some(&delay_ms) = schedule.get(attempt) {
                    tracing::debug!(source_app = %src_app, attempt = attempt + 1, delay_ms, "Clipboard locked; rescheduling read");
                    unsafe { let _ = SetTimer(Some(self.hwnd), TIMER_CLIP_DEBOUNCE, delay_ms, None); }
                } else {
                    CLIP_BUSY_RETRIES.store(0, Ordering::Relaxed);
                    self.inter.suppress_next_clip_img = false;
                    tracing::warn!(source_app = %src_app, retries = schedule.len(), "OpenClipboard remained busy; skipped update");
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
