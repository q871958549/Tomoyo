//! Linux clipboard watcher sync & multi-step declarative workflow pipeline runner.

use crate::actions::{
    clipboard_has_rich_attachment, clipboard_source_app_name, execute_action, is_clipboard_confidential,
    paste_into_previous_window_async, read_clipboard_files, read_clipboard_image_png, read_clipboard_text,
    shell_open,
};
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tomoyo_core::{
    is_safe_http_url, load_or_init_flows, run_flow_llm_transform, run_flow_pipeline,
    run_flow_pipeline_with_llm,
};
use tomoyo_protocol::{ActionKind, ClipboardSnapshot, OpenWebViewRequest, PluginEventKind, PluginEventPayload};

static LAST_LINUX_CLIP_DEDUP: Mutex<Option<(u64, Instant)>> = Mutex::new(None);

fn is_clip_image_ext(path: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "bmp" | "webp" | "gif")
    })
}

fn should_dedup_clip(tag: u8, bytes: &[u8]) -> bool {
    let mut h = 0xcbf29ce484222325u64 ^ (tag as u64);
    for &b in bytes.iter().take(4096) {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^= bytes.len() as u64;
    if let Ok(mut guard) = LAST_LINUX_CLIP_DEDUP.lock() {
        if let Some((prev_h, prev_at)) = *guard
            && prev_h == h
            && prev_at.elapsed() < Duration::from_millis(150)
        {
            return true;
        }
        *guard = Some((h, Instant::now()));
    }
    false
}

impl AppCore {
    pub(super) fn on_clipboard_update(&mut self) {
        if self.suppress_clipboard.load(Ordering::Acquire) || is_clipboard_confidential() {
            return;
        }
        let sub_text = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardText);
        let sub_img = self.plugin_host.has_event_subscriber(PluginEventKind::ClipboardImage);
        let has_rich = clipboard_has_rich_attachment();
        if has_rich {
            self.last_clip_snapshot = None;
            self.last_rich_clip_at = Some(Instant::now());
        }
        let src = if sub_text || sub_img { clipboard_source_app_name() } else { String::new() };
        if sub_text
            && let Some(files) = read_clipboard_files()
        {
            if sub_img
                && has_rich
                && files.len() == 1
                && is_clip_image_ext(&files[0])
                && let Some((path, w, h, digest)) = read_clipboard_image_png()
            {
                self.dispatch_clip_image_if_new(path, w, h, digest, src);
                return;
            }
            self.last_clip_snapshot = None;
            self.last_rich_clip_at = Some(Instant::now());
            let joined = files.join("\n");
            if !should_dedup_clip(b'F', joined.as_bytes()) {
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
            if sub_text && !should_dedup_clip(b'T', txt.as_bytes()) {
                self.dispatch_clipboard_event(
                    PluginEventKind::ClipboardText,
                    serde_json::json!({ "kind": "text", "text": txt, "source_app": src }),
                );
            }
        } else if sub_img && let Some((path, w, h, digest)) = read_clipboard_image_png() {
            self.dispatch_clip_image_if_new(path, w, h, digest, src);
        }
    }

    fn dispatch_clip_image_if_new(&mut self, path: String, w: u32, h: u32, digest: String, src: String) {
        self.last_clip_snapshot = None;
        self.last_rich_clip_at = Some(Instant::now());
        if !should_dedup_clip(b'I', digest.as_bytes()) {
            self.dispatch_clipboard_event(
                PluginEventKind::ClipboardImage,
                serde_json::json!({ "path": path, "width": w, "height": h, "digest": digest, "source_app": src }),
            );
        }
    }

    fn dispatch_clipboard_event(&self, kind: PluginEventKind, data: serde_json::Value) {
        let host = Arc::clone(&self.plugin_host);
        let payload = PluginEventPayload::new(kind, data);
        if let Err(e) = std::thread::Builder::new().name("tomoyo-clip-ev".into()).spawn(move || {
            let _ = host.dispatch_event(None, &payload);
        }) {
            tracing::warn!(error = %e, "Failed to spawn Linux clipboard event thread");
        }
    }

    pub(super) fn execute_workflow(&mut self, flow_id: &str, input: &str) {
        let flow = if let Some(target) = flow_id.strip_prefix("__mcp__:") {
            tomoyo_core::WorkflowDef {
                id: "__mcp__".into(), name: target.chars().take(36).collect(),
                keyword: "mcp".into(), hotkey: String::new(), description: String::new(),
                enabled: true, pin_to_super_panel: false,
                steps: vec![
                    tomoyo_core::FlowStep { kind: tomoyo_core::FlowStepKind::McpCall, value: target.into() },
                    tomoyo_core::FlowStep { kind: tomoyo_core::FlowStepKind::CopyText, value: String::new() },
                    tomoyo_core::FlowStep { kind: tomoyo_core::FlowStepKind::Toast, value: "✓ MCP 工具结果已复制到剪贴板".into() },
                ],
            }
        } else {
            let Some(f) = load_or_init_flows().into_iter().find(|f| f.id.eq_ignore_ascii_case(flow_id)) else {
                self.show_toast(&format!("未找到工作流：{flow_id}"));
                return;
            };
            f
        };
        let revision = crate::actions::flow_copy::revision();
        let clip = read_clipboard_text().unwrap_or_default();
        if flow.needs_background_worker() {
            let tr = self.config.read().map(|c| c.translate.clone()).unwrap_or_default();
            let inp = input.to_string();
            let label = if flow.has_llm_step() { "本地/AI 处理中" } else { "脚本执行中" };
            self.show_toast(&format!("正在执行「{}」（{label}）…", flow.name));
            let _ = std::thread::Builder::new().name("tomoyo-flow-llm".into()).spawn(move || {
                let res = run_flow_pipeline_with_llm(&flow, &inp, &clip, |p, t| run_flow_llm_transform(&tr, p, t));
                schedule_on_ui(move || with_current_core(|st| match res {
                    Ok(mut plan) => { plan.copy_revision = Some(revision); st.apply_flow_plan(plan); }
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
        if let Some(text) = plan.copy_text.as_deref() {
            match crate::actions::flow_copy::commit(text, plan.copy_revision) {
                Some(true) => {}
                Some(false) => { self.show_toast("剪贴板写入失败，已停止后续操作"); return; }
                None => return,
            }
        }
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
