//! Extracted WebView host command handlers for Store, Permissions, and Diagnostics.

use crate::bridge::{notify_parent_reload, HostAction};
use crate::bridge_os::{set_clipboard_text, shell_open};
use crate::store::{install_plugin_from_source, uninstall_user_plugin};

pub(crate) fn run_install_plugin_json(
    plugin_id: String,
    source: String,
    sha256: String,
    notify_hwnd: Option<isize>,
) -> String {
    let evt = match install_plugin_from_source(&plugin_id, &source, &sha256) {
        Ok((resolved_id, dest)) => {
            crate::store_index::invalidate_catalog_cache();
            if let Some(target) = notify_hwnd {
                notify_parent_reload(target, true);
            }
            let cfg = tomoyo_core::TomoyoConfig::load_or_create();
            let plugins = crate::store_detail::collect_installed_plugins_json(&cfg.plugin_registries);
            serde_json::json!({
                "event": "store_action_result",
                "ok": true,
                "action": "install",
                "plugin_id": resolved_id,
                "requested_id": plugin_id,
                "plugins": plugins,
                "message": format!("校验通过，已安装并热重载到 {dest}")
            })
        }
        Err(e) => serde_json::json!({
            "event": "store_action_result",
            "ok": false,
            "action": "install",
            "plugin_id": plugin_id,
            "message": e
        }),
    };
    evt.to_string()
}

pub(crate) fn handle_uninstall_plugin(plugin_id: String, notify_hwnd: Option<isize>) -> HostAction {
    let res = uninstall_user_plugin(&plugin_id);
    let mut plugins_opt = None;
    if res.is_ok() {
        crate::store_index::invalidate_catalog_cache();
        if let Some(target) = notify_hwnd {
            notify_parent_reload(target, true);
        }
        let cfg = tomoyo_core::TomoyoConfig::load_or_create();
        plugins_opt = Some(crate::store_detail::collect_installed_plugins_json(&cfg.plugin_registries));
    }
    let evt = match res {
        Ok(()) => serde_json::json!({
            "event": "store_action_result",
            "ok": true,
            "action": "uninstall",
            "plugin_id": plugin_id,
            "plugins": plugins_opt,
            "message": "已卸载并热重载主窗口插件列表"
        }),
        Err(e) => serde_json::json!({
            "event": "store_action_result",
            "ok": false,
            "action": "uninstall",
            "plugin_id": plugin_id,
            "message": e
        }),
    };
    HostAction { reply_json: Some(evt.to_string()), ..Default::default() }
}

pub(crate) fn handle_set_plugin_permission(
    plugin_id: String,
    permission: String,
    allowed: bool,
    notify_hwnd: Option<isize>,
) -> HostAction {
    let mut msg = "权限参数无效".to_string();
    let mut ok = false;
    if let Some(perm) = tomoyo_core::permission_from_key(&permission) {
        let mut pstore = tomoyo_core::PermissionStore::load_default();
        pstore.set_permission(&plugin_id, perm, allowed);
        if let Err(e) = pstore.save_default() {
            msg = format!("保存权限失败: {e}");
        } else {
            if let Some(target) = notify_hwnd {
                notify_parent_reload(target, true);
            }
            ok = true;
            msg = if allowed {
                format!("已授予 {plugin_id} 权限 `{permission}`")
            } else {
                format!("已撤销 {plugin_id} 权限 `{permission}`")
            };
        }
    }
    let evt = serde_json::json!({
        "event": "perm_action_result",
        "ok": ok,
        "message": msg,
    });
    HostAction { reply_json: Some(evt.to_string()), ..Default::default() }
}

pub(crate) fn handle_read_logs(source: String, errors_only: bool) -> HostAction {
    build_logs_action(&source, errors_only, false)
}

pub(crate) fn handle_clear_logs(source: String, errors_only: bool) -> HostAction {
    let archived = tomoyo_core::archive_diagnostic_issues().is_ok();
    build_logs_action(&source, errors_only, archived)
}

fn build_logs_action(source: &str, errors_only: bool, cleared: bool) -> HostAction {
    let safe_file = match source {
        "webview.log" => "webview.log",
        "update.log" => "update.log",
        "inno_setup.log" => "inno_setup.log",
        "last_crash.txt" => "last_crash.txt",
        _ => "tomoyo.log",
    };
    let content = tomoyo_core::read_log_tail(safe_file, 260, errors_only);
    let (warnings, errors, has_crash_report) = tomoyo_core::count_recent_log_issues();
    let evt = serde_json::json!({
        "event": "logs_loaded",
        "source": safe_file,
        "errors_only": errors_only,
        "cleared": cleared,
        "content": content,
        "issues": {
            "warnings": warnings,
            "errors": errors,
            "has_crash_report": has_crash_report,
        },
        "logs_dir": tomoyo_core::logs_dir().to_string_lossy(),
    });
    HostAction { reply_json: Some(evt.to_string()), ..Default::default() }
}

pub(crate) fn handle_copy_diag_bundle() -> HostAction {
    let bundle = tomoyo_core::build_diagnostic_bundle();
    set_clipboard_text(&bundle);
    let evt = serde_json::json!({
        "event": "diag_bundle_copied",
        "ok": true,
        "bytes": bundle.len(),
    });
    HostAction { reply_json: Some(evt.to_string()), ..Default::default() }
}

pub(crate) fn handle_open_logs_dir() -> HostAction {
    let dir = tomoyo_core::logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    shell_open(&dir.to_string_lossy());
    HostAction::default()
}

pub(crate) fn handle_terminate_conflict(pid: u32, process_name: String) -> HostAction {
    #[cfg(windows)]
    let res = crate::hotkey_doctor::terminate_conflict_process(pid, &process_name);
    #[cfg(target_os = "linux")]
    let res = crate::linux_hotkeys::terminate_conflict_process(pid, &process_name);
    #[cfg(not(any(windows, target_os = "linux")))]
    let res: Result<String, String> = Err(format!("Unsupported platform ({pid} {process_name})"));
    let (ok, msg) = match res {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    };
    let reply = serde_json::json!({
        "event": "conflict_process_terminated",
        "ok": ok, "pid": pid, "process_name": process_name, "message": msg
    })
    .to_string();
    HostAction { reply_json: Some(reply), async_audit_hotkeys: ok, ..Default::default() }
}

pub(crate) fn handle_reveal_path(path: String) -> HostAction {
    #[cfg(windows)]
    crate::hotkey_doctor::reveal_file_in_explorer(&path);
    #[cfg(target_os = "linux")]
    if !tomoyo_core::linux_sys::dbus_reveal_file(&path) {
        let fallback = std::path::Path::new(&path)
            .parent()
            .and_then(|p| p.to_str())
            .unwrap_or(&path);
        shell_open(fallback);
    }
    let _ = path;
    HostAction::default()
}

pub(crate) fn handle_scripts_mutation(
    res: Result<String, String>,
    notify_hwnd: Option<isize>,
) -> HostAction {
    let (reply, ok) = crate::scripts_ops::scripts_updated_reply(&crate::scripts_ops::scripts_dir(), res);
    if ok && (notify_hwnd.is_some() || cfg!(target_os = "linux")) {
        notify_parent_reload(notify_hwnd.unwrap_or(0), true);
    }
    HostAction { reply_json: Some(reply), ..Default::default() }
}
