//! Native Windows execution adapter for declarative `flows.toml` pipelines
//! (supports instant pure-Rust flows + non-blocking BYOM/BYOK `llm_transform` flows).

use super::{AppShell, WM_APP_FLOW_DONE};
use crate::actions::{
    paste_into_previous_window_async, read_clipboard_text, shell_open,
};
use std::ffi::c_void;
use std::sync::Arc;
use tomoyo_core::{
    is_safe_http_url, load_or_init_flows, run_flow_llm_transform, run_flow_pipeline,
    run_flow_pipeline_with_llm, write_flow_note, FlowRunPlan,
};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, PostMessageW};

impl AppShell {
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
            let flows = load_or_init_flows();
            let Some(f) = flows.into_iter().find(|f| f.id.eq_ignore_ascii_case(flow_id)) else {
                self.show_toast(&format!("未找到工作流：{flow_id}"));
                return;
            };
            f
        };
        let revision = crate::actions::flow_copy::revision();
        let clip_text = read_clipboard_text().unwrap_or_default();

        if flow.needs_background_worker() {
            let tr_cfg = self.config.read().map(|c| c.translate.clone()).unwrap_or_default();
            let input_owned = input.to_string();
            let slot = Arc::clone(&self.pending_flow_result);
            let hwnd_raw = self.hwnd.0 as usize;
            let label = if flow.has_llm_step() { "本地/AI 处理中" } else { "脚本执行中" };
            self.show_toast(&format!("正在执行「{}」（{label}）…", flow.name));
            let _ = std::thread::Builder::new()
                .name("tomoyo-flow-llm".into())
                .spawn(move || {
                    let res = run_flow_pipeline_with_llm(&flow, &input_owned, &clip_text, |prompt, txt| {
                        run_flow_llm_transform(&tr_cfg, prompt, txt)
                    });
                    if let Ok(mut g) = slot.lock() {
                        *g = Some(res.map(|mut plan| { plan.copy_revision = Some(revision); plan }));
                    }
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut c_void)),
                            WM_APP_FLOW_DONE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                });
            return;
        }

        let plan = run_flow_pipeline(&flow, input, &clip_text);
        self.apply_flow_plan(plan);
    }

    pub(super) fn on_async_flow_done(&mut self) {
        let result = self.pending_flow_result.lock().ok().and_then(|mut g| g.take());
        match result {
            Some(Ok(plan)) => self.apply_flow_plan(plan),
            Some(Err(err)) => {
                tracing::warn!("Async LLM workflow failed: {err}");
                self.show_toast(&format!("⚠ {err}"));
            }
            None => {}
        }
    }

    fn apply_flow_plan(&mut self, plan: FlowRunPlan) {
        if let Some((title, body)) = plan.save_note_title_body.as_ref()
            && let Err(e) = write_flow_note(title, body) {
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
        if let Some(url) = plan.open_url.as_deref()
            && is_safe_http_url(url) {
                let _ = shell_open(url, None, None);
            }
        if let Some(path) = plan.open_path.as_deref()
            && std::path::Path::new(path).exists() {
                let _ = shell_open(path, None, None);
            }
        if let Some(preset) = plan.window_layout.as_deref() {
            let act = tomoyo_protocol::ActionKind::PluginExecute {
                plugin_id: "dev.tomoyo.winlayout".into(),
                action_id: format!("apply:{preset}"),
                payload: serde_json::json!({ "preset": preset, "gap": 0, "pct": 72 }),
            };
            let out = crate::actions::execute_action(
                &act,
                "flow:window_layout",
                &self.plugin_host,
                self.theme.is_dark,
            );
            if let Some(t) = out.toast {
                self.show_toast(&t);
            }
        }
        if let Some(mode) = plan.capture_mode.as_deref() {
            let act = tomoyo_protocol::ActionKind::PluginExecute {
                plugin_id: tomoyo_core::PLUGIN_CAPTURE.into(),
                action_id: format!("run_{mode}"),
                payload: serde_json::json!({ "mode": mode, "from_launcher": true }),
            };
            let out = crate::actions::execute_action(
                &act,
                "flow:capture",
                &self.plugin_host,
                self.theme.is_dark,
            );
            if let Some(t) = out.toast {
                self.show_toast(&t);
            }
            if out.hide_window {
                self.hide_launcher();
            }
            return;
        }
        if let Some(tr_text) = plan.launch_translate.as_deref() {
            let req = tomoyo_protocol::OpenWebViewRequest {
                initial_query: tr_text.to_string(),
                ..Default::default()
            };
            if let Some(wv_act) =
                self.plugin_host.resolve_webview_open(tomoyo_core::PLUGIN_TRANSLATE, &req)
            {
                let out = crate::actions::execute_action(
                    &wv_act,
                    "flow:translate",
                    &self.plugin_host,
                    self.theme.is_dark,
                );
                if let Some(t) = out.toast {
                    self.show_toast(&t);
                }
                if out.hide_window {
                    self.hide_launcher();
                }
            } else {
                self.show_toast("请先在设置中心→插件市场安装「多源对照翻译」插件");
            }
            return;
        }
        if let Some(fill) = plan.fill_query.as_deref() {
            self.action_menu_open = false;
            if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
                self.set_query_text(fill);
            } else {
                self.show_launcher_with_query(Some(fill));
            }
            if let Some(toast) = plan.toast.as_deref() {
                self.show_toast(toast);
            }
            return;
        }

        if let Some(toast) = plan.toast.as_deref() {
            self.show_toast(toast);
        }
        if plan.hide_window {
            let prev = self.inter.prev_foreground_hwnd;
            if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
                self.hide_launcher();
            }
            if plan.paste_after_hide {
                paste_into_previous_window_async(prev);
            }
        } else {
            self.action_menu_open = false;
            self.invalidate();
        }
    }
}
