//! Linux clipboard watcher sync & multi-step declarative workflow pipeline runner.

use crate::actions::{
    clipboard_has_rich_attachment, clipboard_source_app_name, execute_action, is_clipboard_confidential,
    paste_into_previous_window_async, read_clipboard_files, read_clipboard_image_png, read_clipboard_text,
    set_clipboard_text, shell_open,
};
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;
use tomoyo_core::{
    is_safe_http_url, load_or_init_flows, run_flow_llm_transform, run_flow_pipeline,
    run_flow_pipeline_with_llm,
};
use tomoyo_protocol::{ActionKind, ClipboardSnapshot, OpenWebViewRequest, PluginEventKind, PluginEventPayload};

impl AppCore {
    pub(super) fn on_clipboard_update(&mut self) {
        if self.suppress_clipboard.load(Ordering::Acquire) || is_clipboard_confidential() {
            return;
        }
        if clipboard_has_rich_attachment() {
            self.last_clip_snapshot = None;
            self.last_rich_clip_at = Some(Instant::now());
        }
        let sub_text = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardText);
        let sub_img = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardImage);
        let src = if sub_text || sub_img { clipboard_source_app_name() } else { String::new() };
        if let Some(files) = read_clipboard_files() {
            self.last_clip_snapshot = None;
            self.last_rich_clip_at = Some(Instant::now());
            if sub_text {
                self.dispatch_clipboard_event(
                    PluginEventKind::ClipboardText,
                    serde_json::json!({ "kind": "files", "paths": files, "source_app": src }),
                );
            }
        } else if let Some(txt) = read_clipboard_text() {
            self.last_rich_clip_at = None;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            self.last_clip_snapshot = Some(ClipboardSnapshot {
                text: txt.chars().take(2048).collect(),
                captured_at_unix: now,
            });
            if sub_text {
                self.dispatch_clipboard_event(
                    PluginEventKind::ClipboardText,
                    serde_json::json!({ "kind": "text", "text": txt, "source_app": src }),
                );
            }
        } else if let Some((path, w, h, digest)) = read_clipboard_image_png() {
            self.last_clip_snapshot = None;
            self.last_rich_clip_at = Some(Instant::now());
            if sub_img {
                self.dispatch_clipboard_event(
                    PluginEventKind::ClipboardImage,
                    serde_json::json!({
                        "path": path, "width": w, "height": h, "digest": digest, "source_app": src
                    }),
                );
            }
        }
    }

    fn dispatch_clipboard_event(&self, kind: PluginEventKind, data: serde_json::Value) {
        let host = Arc::clone(&self.plugin_host);
        let payload = PluginEventPayload::new(kind, data);
        let _ = std::thread::Builder::new().name("tomoyo-clip-ev".into()).spawn(move || {
            let _ = host.dispatch_event(None, &payload);
        });
    }

    pub(super) fn execute_workflow(&mut self, flow_id: &str, input: &str) {
        let Some(flow) = load_or_init_flows().into_iter().find(|f| f.id.eq_ignore_ascii_case(flow_id)) else {
            self.show_toast(&format!("未找到工作流：{flow_id}"));
            return;
        };
        let clip = read_clipboard_text().unwrap_or_default();
        if flow.has_llm_step() {
            let tr = self.config.read().map(|c| c.translate.clone()).unwrap_or_default();
            let inp = input.to_string();
            self.show_toast(&format!("正在执行「{}」（本地/AI 处理中）…", flow.name));
            let _ = std::thread::Builder::new().name("tomoyo-flow-llm".into()).spawn(move || {
                let res = run_flow_pipeline_with_llm(&flow, &inp, &clip, |p, t| run_flow_llm_transform(&tr, p, t));
                schedule_on_ui(move || with_current_core(|st| match res {
                    Ok(plan) => st.apply_flow_plan(plan),
                    Err(e) => st.show_toast(&format!("⚠ {e}")),
                }));
            });
        } else {
            self.apply_flow_plan(run_flow_pipeline(&flow, input, &clip));
        }
    }

    fn apply_flow_plan(&mut self, plan: tomoyo_core::FlowRunPlan) {
        if let Some((title, body)) = plan.save_note_title_body.as_ref()
            && let Err(e) = tomoyo_core::write_flow_note(title, body)
        {
            self.show_toast(&e);
            return;
        }
        if let Some(t) = plan.copy_text.as_deref() { let _ = set_clipboard_text(t); }
        if let Some(u) = plan.open_url.as_deref() && is_safe_http_url(u) { let _ = shell_open(u, None, None); }
        if let Some(p) = plan.open_path.as_deref() && std::path::Path::new(p).exists() { let _ = shell_open(p, None, None); }
        if let Some(preset) = plan.window_layout.as_deref() {
            let act = ActionKind::PluginExecute {
                plugin_id: "dev.tomoyo.winlayout".into(),
                action_id: format!("apply:{preset}"),
                payload: serde_json::json!({ "preset": preset, "gap": 0, "pct": 72 }),
            };
            let out = execute_action(&act, "flow:window_layout", &self.plugin_host, self.theme.is_dark);
            if let Some(msg) = out.toast { self.show_toast(&msg); }
        }
        if let Some(m) = plan.capture_mode.as_deref() {
            let act = ActionKind::PluginExecute {
                plugin_id: tomoyo_core::PLUGIN_CAPTURE.into(),
                action_id: format!("run_{m}"),
                payload: serde_json::json!({ "mode": m, "from_launcher": true }),
            };
            let out = execute_action(&act, "flow:capture", &self.plugin_host, self.theme.is_dark);
            if let Some(msg) = out.toast { self.show_toast(&msg); }
            if out.hide_window { self.hide_launcher(); }
            return;
        }
        if let Some(t) = plan.launch_translate.as_deref() {
            let req = OpenWebViewRequest { initial_query: t.to_string(), ..Default::default() };
            if let Some(act) = self.plugin_host.resolve_webview_open(tomoyo_core::PLUGIN_TRANSLATE, &req) {
                let out = execute_action(&act, "flow:translate", &self.plugin_host, self.theme.is_dark);
                if let Some(msg) = out.toast { self.show_toast(&msg); }
                if out.hide_window { self.hide_launcher(); }
            } else {
                self.show_toast("请先在设置中心→插件市场安装「多源对照翻译」插件");
            }
            return;
        }
        if let Some(f) = plan.fill_query.as_deref() { self.show_launcher_with_query(Some(f)); return; }
        if let Some(t) = plan.toast { self.show_toast(&t); }
        if plan.hide_window { self.hide_launcher(); }
        if plan.paste_after_hide { paste_into_previous_window_async(0); }
    }
}
