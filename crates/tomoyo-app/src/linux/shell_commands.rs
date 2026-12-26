//! Linux action execution, internal commands, clipboard sync, workflows & IPC hot-reload.

use crate::actions::{
    clipboard_source_app_name, execute_action, kill_process_by_pid, paste_into_previous_window_async,
    read_clipboard_text, read_primary_selection_text, send_ctrl_c_cleanly, set_clipboard_text,
    shell_open, spawn_settings_window_at, ActionOutcome,
};
use crate::linux::tomoyo_linux_ui_quit;
use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_state::{with_current_core, AppCore};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;
use tomoyo_core::{
    download_and_verify_release_asset_with_progress, is_autostart_enabled, is_safe_http_url,
    launch_verified_update_installer, set_autostart_enabled, TomoyoConfig, UpdateStatus,
    PLUGIN_CLIPBOARD,
};
use tomoyo_plugin_host::ActivePluginHotkey;
use tomoyo_protocol::{
    ActionKind, ExecuteResponse, InternalCommandKind, OpenWebViewRequest, Permission,
    PluginEventKind, PluginEventPayload,
};

impl AppCore {
    pub(super) fn execute_selected(&mut self, action_idx: usize) {
        let Some(item) = self.results.get(self.selected).cloned() else { return; };
        let Some(act) = item.actions.get(action_idx).or_else(|| item.actions.first()) else { return; };
        self.router.record_execution_for_query(&self.current_query, &item.id);
        if let ActionKind::PluginExecute { action_id, .. } = &act.kind {
            if self.plugin_exec_in_flight {
                self.show_toast(self.lang.pick("⏳ 正在处理上一项插件操作，请稍候…", "⏳ Another plugin task is running…"));
                return;
            }
            self.plugin_exec_in_flight = true;
            self.action_menu_open = false;
            let msg = if action_id.starts_with("merge_") {
                self.lang.pick("⏳ 正在拼接图片并定位成品…", "⏳ Stitching images…")
            } else {
                self.lang.pick("⏳ 正在执行插件操作…", "⏳ Running plugin action…")
            };
            self.show_toast(msg);
            let (kind_owned, id_owned, is_dark) = (act.kind.clone(), item.id.clone(), self.theme.is_dark);
            let host = Arc::clone(&self.plugin_host);
            if std::thread::Builder::new().name("tomoyo-plugin-exec".into()).spawn(move || {
                let outcome = execute_action(&kind_owned, &id_owned, &host, is_dark);
                schedule_on_ui(move || with_current_core(|st| {
                    st.plugin_exec_in_flight = false;
                    st.apply_action_outcome(outcome);
                }));
            }).is_ok() {
                return;
            }
            self.plugin_exec_in_flight = false;
        }
        let outcome = execute_action(&act.kind, &item.id, &self.plugin_host, self.theme.is_dark);
        self.apply_action_outcome(outcome);
    }

    fn apply_action_outcome(&mut self, outcome: ActionOutcome) {
        if let Some(cmd) = outcome.internal { self.handle_internal_command(cmd); return; }
        if let Some(q) = outcome.fill_query { self.set_query_text(&q); return; }
        if let Some(t) = outcome.toast { self.show_toast(&t); }
        if outcome.refresh_query { self.dispatch_query(); }
        if outcome.hide_window { self.hide_launcher(); }
        if outcome.paste_after_hide { paste_into_previous_window_async(0); }
    }

    fn handle_internal_command(&mut self, cmd: InternalCommandKind) {
        match cmd {
            InternalCommandKind::TriggerHibernateGc => { let c = self.run_hibernate(); self.show_toast(&format!("已完成第 {c} 次内存整理")); }
            InternalCommandKind::ReloadAll => self.reload_config_and_all(true),
            InternalCommandKind::QuitApp => { self.shutdown_clean(); unsafe { tomoyo_linux_ui_quit(); } }
            InternalCommandKind::RefreshQuery => self.dispatch_query(),
            InternalCommandKind::OpenConfigFile => { let _ = shell_open(&TomoyoConfig::config_path().to_string_lossy(), None, None); self.hide_launcher(); }
            InternalCommandKind::OpenSettingsWindow => self.open_settings_center_at(None),
            InternalCommandKind::OpenSettingsRoute { route } => {
                self.open_settings_center_at(Some(&route));
            }
            InternalCommandKind::ResetWindowGeometry => self.reset_window_geometry(),
            InternalCommandKind::SetTheme { theme } => self.apply_theme(&theme, true),
            InternalCommandKind::SetLanguage { lang } => self.apply_language(&lang, true),
            InternalCommandKind::SetFontFamily { family, label } => self.apply_font_family(&family, &label),
            InternalCommandKind::CheckForUpdates => self.trigger_update_check_async(),
            InternalCommandKind::InstallUpdate => self.trigger_update_install_async(),
            InternalCommandKind::ClearAttachedContext => { self.attached = None; self.dispatch_query(); }
            InternalCommandKind::DismissOnboarding => {
                if let Ok(mut c) = self.config.write() { c.onboarding_dismissed = true; let _ = c.save(); }
                self.show_toast(self.lang.pick("✓ 已跳过新手引导（输入 ? 可随时查看速查）", "✓ Onboarding guide dismissed"));
                self.dispatch_query();
            }
            InternalCommandKind::CopyImageAsBase64 { path } => {
                match crate::actions::copy_image_as_base64_uri(&path) {
                    Ok(n) => { self.hide_launcher(); self.show_toast(&format!("已复制 Base64 Data URI ({n} B)")); }
                    Err(e) => self.show_toast(&e),
                }
            }
            InternalCommandKind::KillProcess { pid, name } => match kill_process_by_pid(pid) {
                Ok(()) => { self.show_toast(&format!("已结束进程 {name} (PID {pid})")); self.dispatch_query(); }
                Err(e) => self.show_toast(&e),
            },
            InternalCommandKind::ToggleAutostart => { let next = !is_autostart_enabled(); let _ = set_autostart_enabled(next); self.dispatch_query(); }
            InternalCommandKind::ToggleStartupItem { source, name, enable } => {
                match tomoyo_providers::system::set_startup_item_enabled(&source, &name, enable) {
                    Ok(()) => self.show_toast(&format!("{}: {name}", if enable { "已启用开机启动项" } else { "已禁用开机启动项" })),
                    Err(e) => self.show_toast(&e),
                }
                self.dispatch_query();
            }
            InternalCommandKind::TogglePreviewPane => { self.preview_enabled = !self.preview_enabled; self.resize_to_fit(); }
            InternalCommandKind::ExtractZipHere { path } => { match crate::actions::extract_zip_into_sibling_dir(&path) { Ok(d) => self.show_toast(&format!("已解压至 {d}")), Err(e) => self.show_toast(&e) } }
            InternalCommandKind::CopyFileContents { path } => { match crate::actions::copy_file_contents_bounded(&path) { Ok(n) => self.show_toast(&format!("已复制文件文本 ({n} B)")), Err(e) => self.show_toast(&e) } }
            InternalCommandKind::ComputeFileSha256 { path } => { match crate::actions::compute_file_sha256_bounded(&path) { Ok(h) => { let _ = set_clipboard_text(&h); self.show_toast(&format!("SHA-256 已复制: {h}")); } Err(e) => self.show_toast(&e) } }
            InternalCommandKind::RunFlow { flow_id, input } => self.execute_workflow(&flow_id, &input),
        }
    }

    pub(super) fn trigger_selected_action_by_id(&mut self, action_id: &str) -> bool {
        let Some(idx) = self.results.get(self.selected).and_then(|it| it.actions.iter().position(|a| a.id == action_id)) else {
            return false;
        };
        self.execute_selected(idx);
        true
    }

    pub(super) fn open_selected_or_clipboard_workbench(&mut self) {
        if self.trigger_selected_action_by_id("edit_workbench") { return; }
        if let Some(wv_act) = self.results.get(self.selected)
            .and_then(|it| it.actions.iter().find(|a| matches!(a.kind, ActionKind::OpenWebView { .. })))
            .map(|a| a.kind.clone())
        {
            let out = execute_action(&wv_act, "shortcut:ctrl_e", &self.plugin_host, self.theme.is_dark);
            self.apply_action_outcome(out);
            return;
        }
        if ["open_workbench", "open_tr", "open_quiet_md", "launch_qm"]
            .into_iter()
            .any(|id| self.trigger_selected_action_by_id(id))
        {
            return;
        }
        if let Some(cand) = self.results.get(self.selected).and_then(crate::renderer::resolve_item_plugin_id).map(str::to_string) {
            let canon = self.plugin_host.list_plugins().into_iter()
                .find(|p| p.id.eq_ignore_ascii_case(&cand)).map(|p| p.id).unwrap_or(cand);
            if let Some(wv) = self.plugin_host.resolve_webview_open(&canon, &OpenWebViewRequest::default()) {
                let out = execute_action(&wv, "shortcut:ctrl_e", &self.plugin_host, self.theme.is_dark);
                self.apply_action_outcome(out);
                return;
            }
        }
        self.open_clipboard_plugin_ui_if_installed();
    }

    pub(super) fn open_clipboard_plugin_ui_if_installed(&mut self) {
        let req = OpenWebViewRequest::default();
        if let Some(wv) = self.plugin_host.resolve_webview_open(PLUGIN_CLIPBOARD, &req) {
            let out = execute_action(&wv, "hotkey:clip_ui", &self.plugin_host, self.theme.is_dark);
            self.apply_action_outcome(out);
        } else {
            self.set_query_text("cb ");
        }
    }

    pub(super) fn open_settings_center(&mut self) {
        self.open_settings_center_at(None);
    }

    pub(super) fn open_settings_center_at(&mut self, route: Option<&str>) {
        if let Err(e) = spawn_settings_window_at(std::process::id() as isize, &self.theme_name, route) {
            self.show_toast(&format!("设置中心启动失败: {e}"));
        } else { self.hide_launcher(); }
    }

    pub(super) fn apply_plugin_exec_response(&mut self, plugin_id: &str, r: ExecuteResponse) {
        if let Some(txt) = r.copy_text.as_deref() {
            let _ = set_clipboard_text(txt);
        }
        if let Some(url) = r.open_url.as_deref() && is_safe_http_url(url) {
            let _ = shell_open(url, None, None);
        }
        if let Some(wv_req) = &r.open_webview
            && let Some(wv_act) = self.plugin_host.resolve_webview_open(plugin_id, wv_req)
        {
            let out = execute_action(&wv_act, plugin_id, &self.plugin_host, self.theme.is_dark);
            if let Some(t) = out.toast { self.show_toast(&t); }
            if out.hide_window { self.hide_launcher(); }
            return;
        }
        if let Some(q) = r.fill_query { self.show_launcher_with_query(Some(&q)); }
        if let Some(t) = r.toast { self.show_toast(&t); }
    }

    pub(super) fn handle_plugin_hotkey(&mut self, hk: ActivePluginHotkey) {
        if !hk.trigger_query.trim().is_empty() { self.show_launcher_with_query(Some(&hk.trigger_query)); return; }
        if hk.capture_selection {
            if !self.plugin_host.plugin_has_permission(&hk.plugin_id, Permission::SelectionRead) {
                self.show_toast(&format!("插件 {} 未获授「划词读取 (SelectionRead)」权限", hk.plugin_id));
                return;
            }
            let sup = Arc::clone(&self.suppress_clipboard);
            let host = Arc::clone(&self.plugin_host);
            let _ = std::thread::Builder::new().name("tomoyo-sel-plug".into()).spawn(move || {
                let selected = read_primary_selection_text().unwrap_or_else(|| {
                    let app = clipboard_source_app_name();
                    if ["konsole", "alacritty", "kitty", "wezterm", "foot", "ghostty", "gnome-terminal", "xterm", "tilix", "terminator"].iter().any(|t| app.contains(t)) {
                        return String::new();
                    }
                    sup.store(true, Ordering::Release);
                    let prev = read_clipboard_text();
                    send_ctrl_c_cleanly();
                    std::thread::sleep(Duration::from_millis(120));
                    let cap = read_clipboard_text().unwrap_or_default();
                    if let Some(old) = prev.as_deref().filter(|o| *o != cap) { let _ = set_clipboard_text(old); }
                    sup.store(false, Ordering::Release);
                    cap.trim().to_string()
                });
                let payload = PluginEventPayload::new(
                    PluginEventKind::HotkeyTriggered,
                    serde_json::json!({ "hotkey_id": hk.hotkey_id, "spec": hk.spec, "selected_text": selected }),
                );
                if let Some(r) = host.dispatch_event(Some(&hk.plugin_id), &payload).into_iter().next() {
                    let pid = hk.plugin_id.clone();
                    schedule_on_ui(move || with_current_core(|st| st.apply_plugin_exec_response(&pid, r)));
                }
            });
            return;
        }
        let payload = PluginEventPayload::new(
            PluginEventKind::HotkeyTriggered,
            serde_json::json!({ "hotkey_id": hk.hotkey_id, "spec": hk.spec }),
        );
        if let Some(r) = self.plugin_host.dispatch_event(Some(&hk.plugin_id), &payload).into_iter().next() {
            self.apply_plugin_exec_response(&hk.plugin_id, r);
        }
    }

    pub(super) fn toggle_hotkeys_paused(&mut self) {
        let cfg = self.config.read().map(|c| c.clone()).unwrap_or_default();
        let paused = self.hotkeys.set_paused(!self.hotkeys.is_paused(), &cfg, &self.plugin_host);
        self.refresh_tray_title();
        self.rebuild_tray_menu();
        let msg = if paused {
            self.lang.pick("已停用全部全局快捷键（托盘右键可随时恢复）", "All global hotkeys paused")
        } else {
            self.lang.pick("已恢复全部全局快捷键", "All global hotkeys resumed")
        };
        if self.is_visible() { self.show_toast(msg); }
    }

    pub(super) fn handle_tray_update_click(&mut self) {
        if let Some(rel) = self.updater.available_release() && rel.download_url.is_some() {
            self.trigger_update_install_async();
            return;
        }
        self.show_launcher_with_query(Some(":update"));
        self.trigger_update_check_async();
    }

    fn trigger_update_check_async(&mut self) {
        let repo = self.config.read().map(|c| c.update.repo.clone()).unwrap_or_else(|_| "q871958549/Tomoyo".into());
        let updater = Arc::clone(&self.updater);
        self.show_toast("正在检查更新...");
        let _ = std::thread::Builder::new().name("tomoyo-upd-chk".into()).spawn(move || {
            let _ = updater.check_now_sync(&repo);
            schedule_on_ui(|| with_current_core(|st| st.on_update_ready()));
        });
    }

    fn trigger_update_install_async(&mut self) {
        let Some(rel) = self.updater.available_release() else { self.trigger_update_check_async(); return; };
        self.show_toast(&format!("准备下载 v{} 更新包并校验 SHA-256...", rel.version));
        let _ = std::thread::Builder::new().name("tomoyo-upd-dl".into()).spawn(move || {
            let res = download_and_verify_release_asset_with_progress(&rel, |_| {}).and_then(|p| launch_verified_update_installer(&p));
            schedule_on_ui(move || with_current_core(|st| match res {
                Ok(true) => {
                    st.shutdown_clean();
                    unsafe { tomoyo_linux_ui_quit(); }
                }
                Ok(false) => st.show_toast("✓ 更新包校验通过，已在文件管理器定位"),
                Err(e) => st.show_toast(&format!("⚠ 更新失败: {e}")),
            }));
        });
    }

    pub(super) fn on_update_ready(&mut self) {
        self.rebuild_tray_menu();
        if let UpdateStatus::Available { release, .. } = self.updater.snapshot() {
            let auto_inst = self.config.read().map(|c| c.update.auto_install).unwrap_or(false);
            if auto_inst && release.download_url.is_some() {
                self.trigger_update_install_async();
                return;
            }
            self.show_toast(&format!("发现新版本 v{}！输入 :update 升级", release.version));
        }
        self.invalidate();
    }

    pub(super) fn handle_ipc_line(&mut self, line: &str) {
        match line {
            "show" => self.show_launcher_with_query(None),
            "super_panel" => self.open_super_panel(),
            "reload:0" => self.reload_config_and_all(false),
            "reload:1" => self.reload_config_and_all(true),
            "reload:2" => { if self.is_visible() { self.dispatch_query(); } }
            "reload:3" => self.hotkeys.unregister_all(),
            "reload:4" => {
                let cfg = self.config.read().map(|c| c.clone()).unwrap_or_default();
                self.hotkeys.register_all(&cfg, &self.plugin_host);
                self.sync_auto_yield_hotkeys();
            }
            "reload:5" => {
                tracing::info!("Updater requested graceful shutdown; exiting Tomoyo cleanly");
                self.shutdown_clean();
                unsafe { tomoyo_linux_ui_quit(); }
            }
            "reload:8" => {
                tomoyo_core::sync_user_installed_fonts();
                unsafe { crate::linux::tomoyo_pango_refresh_fontmap(); }
                self.reload_config_and_all(false);
                self.show_toast("字体已热安装并同步主窗口");
            }
            "capture:region" | "capture:ocr" | "capture:record" => {
                let mode = line.strip_prefix("capture:").unwrap_or("region");
                let act = ActionKind::PluginExecute {
                    plugin_id: tomoyo_core::PLUGIN_CAPTURE.into(),
                    action_id: format!("run_{mode}"),
                    payload: serde_json::json!({ "mode": mode, "from_launcher": false }),
                };
                let _ = execute_action(&act, "ipc:capture", &self.plugin_host, self.theme.is_dark);
            }
            _ => {
                if let Some(png_path) = line.strip_prefix("clip_img:") {
                    // Deletion acknowledges success to the capture helper.
                    // On failure the sender cleans up and tries a fallback.
                    if crate::actions::set_clipboard_image_from_png(png_path) {
                        let _ = std::fs::remove_file(png_path);
                        self.on_clipboard_update();
                    }
                } else if let Some(file_path) = line.strip_prefix("clip_file:") {
                    crate::actions::set_clipboard_file_uri(file_path);
                    self.on_clipboard_update();
                } else if let Some(raw_json) = line.strip_prefix("clip_txt:")
                    && let Ok(txt) = serde_json::from_str::<String>(raw_json)
                {
                    let _ = set_clipboard_text(&txt);
                    self.on_clipboard_update();
                }
            }
        }
    }

    pub(super) fn sync_auto_yield_hotkeys(&mut self) {
        self.sync_hotkey_context_from_fg();
    }

    fn reload_config_and_all(&mut self, force_providers: bool) {
        let fresh = TomoyoConfig::load_or_create();
        self.lang = fresh.lang();
        self.preview_enabled = fresh.auto_preview;
        self.show_filter_bar = fresh.show_filter_bar;
        self.typography = fresh.typography.clone();
        self.sync_window_geom_from_config(&fresh);
        self.apply_theme(&fresh.theme, false);
        let cfg_clone = fresh.clone();
        if let Ok(mut w) = self.config.write() { *w = fresh; }
        if force_providers { self.router.reload_all(); }
        self.sync_clipboard_watcher();
        crate::linux::hotkey_avoid::sync_hotkey_avoidance(
            cfg_clone.suspend_hotkeys_in_fullscreen,
            &cfg_clone.hotkey_excluded_apps,
            &cfg_clone.super_panel.excluded_apps,
        );
        self.hotkeys.register_all(&cfg_clone, &self.plugin_host);
        self.sync_auto_yield_hotkeys();
        self.refresh_tray_title();
        self.rebuild_tray_menu();
        if self.is_visible() { self.resize_to_fit(); self.dispatch_query(); }
    }
}
