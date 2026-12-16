//! Protocol v3 runtime helpers: Hybrid WebView↔Plugin RPC, secret injection,
//! dynamic system-tray actions, file-extension actions & direct WebView launch resolution.

use crate::host::{HostState, PluginHost};
use crate::permissions::is_bundled_plugin_dir;
use crate::process::ProcessError;
use crate::runtime::{ensure_live, ensure_live_stdio, LiveRuntime, RegisteredPlugin};
use crate::v2_support::effective_plugin_settings;
pub use crate::v3_actions::ActivePluginTrayAction;
pub(crate) use crate::v3_actions::{
    collect_active_tray_actions, collect_file_actions_for, load_declared_plugin_secrets,
    resolve_plugin_webview_open,
};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tomoyo_core::PermissionStore;
use tomoyo_protocol::{
    ActionKind, ExecuteRequest, OpenWebViewRequest, Permission, PluginCallRequest, RuntimeConfig,
    METHOD_CALL,
};

fn call_timeout_ms(base_ms: u64, method: &str) -> u64 {
    if method.starts_with("merge")
        || matches!(
            method,
            "inspect_images" | "render_preview" | "execute_merge" | "pick_images" | "install_ppocr_models"
        )
    {
        base_ms.max(30_000)
    } else {
        base_ms.max(4_000)
    }
}

/// Dispatches a Protocol v3 Hybrid `tomoyo/call` RPC from a plugin's WebView to its own backend.
#[allow(clippy::too_many_arguments)]
pub(crate) fn call_plugin_rpc_live(
    plug: &mut RegisteredPlugin,
    perms: &mut PermissionStore,
    all_settings: &BTreeMap<String, BTreeMap<String, Value>>,
    method: &str,
    params: Value,
    interactive: bool,
) -> Result<(Value, bool), ProcessError> {
    let spawned = ensure_live(plug, perms, interactive)?;
    let plugin_settings = effective_plugin_settings(&plug.manifest, all_settings);
    let plugin_secrets = load_declared_plugin_secrets(&plug.manifest);
    let timeout = Duration::from_millis(call_timeout_ms(plug.manifest.resources.query_timeout_ms, method));

    let res = match plug.live.as_mut() {
        Some(LiveRuntime::Stdio(proc)) => {
            let call_req = PluginCallRequest {
                method: method.to_string(),
                params,
                plugin_settings,
                plugin_secrets,
            };
            let body = serde_json::to_value(&call_req)?;
            proc.call(METHOD_CALL, body, timeout)
        }
        Some(LiveRuntime::Wasm(wasm)) => {
            let exec_req = ExecuteRequest {
                action_id: format!("call:{method}"),
                item_id: format!("rpc:{method}"),
                payload: params,
                plugin_settings,
                plugin_secrets,
            };
            wasm.execute(&exec_req)
                .map_err(|e| ProcessError::Spawn(e.to_string()))
                .and_then(|r| serde_json::to_value(r).map_err(Into::into))
        }
        None => Err(ProcessError::Spawn(format!(
            "plugin `{}` has no STDIO/WASM backend runtime for callPlugin",
            plug.manifest.id
        ))),
    };
    match res {
        Ok(val) => Ok((val, spawned)),
        Err(err) => {
            plug.live = None;
            Err(err)
        }
    }
}

impl PluginHost {
    /// Lists up to 16 active system-tray actions declared by enabled Protocol v3 plugins.
    pub fn active_tray_actions(&self) -> Vec<ActivePluginTrayAction> {
        let (lock, _) = &*self.state;
        let st = lock.lock().unwrap();
        collect_active_tray_actions(&st.plugins, &st.disabled_ids)
    }

    /// Checks whether an enabled plugin currently holds `perm` (respecting user revocations).
    pub fn plugin_has_permission(&self, plugin_id: &str, perm: Permission) -> bool {
        let (lock, _) = &*self.state;
        let st = lock.lock().unwrap();
        if st.disabled_ids.contains(&plugin_id.to_ascii_lowercase()) {
            return false;
        }
        let Some(plug) = st.plugins.get(plugin_id) else {
            return false;
        };
        if !plug.manifest.has_permission(perm) {
            return false;
        }
        let bundled = is_bundled_plugin_dir(&plug.dir);
        st.perms
            .effective_granted(&plug.manifest.id, &plug.manifest.permissions, bundled)
            .contains(&perm)
    }

    /// Resolves a plugin's `OpenWebViewRequest` into a concrete `ActionKind::OpenWebView`.
    pub fn resolve_webview_open(
        &self,
        plugin_id: &str,
        req: &OpenWebViewRequest,
    ) -> Option<ActionKind> {
        let (lock, _) = &*self.state;
        let st = lock.lock().unwrap();
        let plug = st.plugins.get(plugin_id)?;
        resolve_plugin_webview_open(plug, req)
    }

    /// Invokes a Protocol v3 Hybrid `tomoyo/call` RPC on `plugin_id`'s isolated STDIO/WASM backend.
    pub fn call_plugin(
        &self,
        plugin_id: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, ProcessError> {
        let interactive = self.interactive_prompts.load(Ordering::Acquire);
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap();
        if st.disabled_ids.contains(&plugin_id.to_ascii_lowercase()) {
            return Err(ProcessError::Spawn(format!("plugin `{plugin_id}` is disabled")));
        }
        let HostState { plugins, perms, plugin_settings, .. } = &mut *st;
        let Some(plug) = plugins.get_mut(plugin_id) else {
            return Err(ProcessError::Spawn(format!("plugin `{plugin_id}` not found")));
        };
        let (val, spawned) =
            call_plugin_rpc_live(plug, perms, plugin_settings, method, params, interactive)?;
        if spawned {
            cvar.notify_one();
        }
        Ok(val)
    }

    /// Lightweight STDIO-only Hybrid RPC path that never links `wasmi`, keeping ephemeral
    /// WebView hosts compact (`< 5.5 MB`) while still supporting full bidirectional `callPlugin`.
    pub fn call_plugin_stdio(
        &self,
        plugin_id: &str,
        method: &str,
        params: Value,
    ) -> Result<Value, ProcessError> {
        let interactive = self.interactive_prompts.load(Ordering::Acquire);
        let (lock, cvar) = &*self.state;
        let mut st = lock.lock().unwrap();
        if st.disabled_ids.contains(&plugin_id.to_ascii_lowercase()) {
            return Err(ProcessError::Spawn(format!("plugin `{plugin_id}` is disabled")));
        }
        let HostState { plugins, perms, plugin_settings, .. } = &mut *st;
        let Some(plug) = plugins.get_mut(plugin_id) else {
            return Err(ProcessError::Spawn(format!("plugin `{plugin_id}` not found")));
        };
        if !matches!(plug.manifest.runtime, RuntimeConfig::StdioJsonrpc { .. }) {
            return Err(ProcessError::Spawn(format!(
                "plugin `{plugin_id}` requires STDIO backend runtime for WebView callPlugin"
            )));
        }
        let spawned = ensure_live_stdio(plug, perms, interactive)?;
        let plugin_settings = effective_plugin_settings(&plug.manifest, plugin_settings);
        let plugin_secrets = load_declared_plugin_secrets(&plug.manifest);
        let timeout = Duration::from_millis(call_timeout_ms(plug.manifest.resources.query_timeout_ms, method));
        let res = match plug.live.as_mut() {
            Some(LiveRuntime::Stdio(proc)) => {
                let body = serde_json::to_value(PluginCallRequest {
                    method: method.to_string(),
                    params,
                    plugin_settings,
                    plugin_secrets,
                })?;
                proc.call(METHOD_CALL, body, timeout)
            }
            _ => Err(ProcessError::Spawn("STDIO backend failed to start".into())),
        };
        if spawned {
            cvar.notify_one();
        }
        match res {
            Ok(val) => Ok(val),
            Err(err) => {
                plug.live = None;
                Err(err)
            }
        }
    }
}
