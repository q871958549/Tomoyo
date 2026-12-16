//! Protocol v2 runtime helpers: effective plugin settings merge, declared hotkey resolution & event dispatch.

use crate::permissions::is_bundled_plugin_dir;
use crate::runtime::{ensure_live, LiveRuntime, RegisteredPlugin};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;
use tomoyo_core::{permission_key, PermissionStore, TomoyoConfig};
use tomoyo_protocol::{
    ActionKind, ExecuteResponse, IconSpec, Permission, PluginEventKind, PluginEventPayload,
    PluginHotkeyDecl, PluginManifest, PluginSettingField, ResultItem, METHOD_EVENT,
};

#[derive(Debug, Clone)]
pub struct PluginRuntimeInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub runtime_badge: String,
    pub category: String,
    pub display_mode: String,
    pub icon_path: Option<String>,
    pub author: String,
    pub license: String,
    pub homepage: Option<String>,
    pub keywords: Vec<String>,
    pub running: bool,
    pub pid: Option<u32>,
    pub working_set_bytes: Option<u64>,
    pub max_memory_mb: u32,
    pub idle_timeout_secs: u64,
    pub declared_permissions: Vec<String>,
    pub granted_permissions: Vec<String>,
    pub bundled_trusted: bool,
    pub declared_hotkeys: Vec<PluginHotkeyDecl>,
    pub declared_events: Vec<PluginEventKind>,
    pub settings_schema: Vec<PluginSettingField>,
    pub has_ui: bool,
    pub tray_actions_count: usize,
    pub file_actions_count: usize,
}

/// Decorates plugin result items with resolved plugin logo & default presentation mode.
pub(crate) fn decorate_plugin_items(plug: &RegisteredPlugin, items: &mut [ResultItem]) {
    let plug_icon = crate::discovery::resolve_plugin_icon_path(&plug.manifest, &plug.dir);
    let default_mode = plug.manifest.display_mode.as_str();
    for item in items.iter_mut() {
        if item.provider_id.is_empty() {
            item.provider_id = plug.manifest.id.clone();
        }
        if let Some(ip) = &plug_icon {
            if matches!(item.icon, IconSpec::Monogram(_)) {
                item.icon = IconSpec::ImageFile(ip.clone());
            }
            for act in &mut item.actions {
                if let ActionKind::OpenWebView {
                    icon_path,
                    display_mode,
                    ..
                } = &mut act.kind
                {
                    if icon_path.is_none() {
                        *icon_path = Some(ip.clone());
                    }
                    if display_mode.is_none() && default_mode != "auto" {
                        *display_mode = Some(default_mode.to_string());
                    }
                }
            }
        }
    }
}

/// Builds a serializable runtime snapshot of a discovered plugin including Protocol v2 metadata.
pub(crate) fn build_runtime_info(p: &RegisteredPlugin, perms: &PermissionStore) -> PluginRuntimeInfo {
    let bundled = is_bundled_plugin_dir(&p.dir);
    let granted: Vec<String> = perms
        .effective_granted(&p.manifest.id, &p.manifest.permissions, bundled)
        .into_iter()
        .map(|perm| permission_key(perm).to_string())
        .collect();
    let declared: Vec<String> = p
        .manifest
        .permissions
        .iter()
        .map(|perm| permission_key(*perm).to_string())
        .collect();
    PluginRuntimeInfo {
        id: p.manifest.id.clone(),
        name: p.manifest.name.clone(),
        version: p.manifest.version.clone(),
        description: p.manifest.description.clone(),
        runtime_badge: p.manifest.runtime.kind_badge().to_string(),
        category: p
            .manifest
            .category
            .clone()
            .unwrap_or_else(|| "productivity".into()),
        display_mode: p.manifest.display_mode.as_str().to_string(),
        icon_path: crate::discovery::resolve_plugin_icon_path(&p.manifest, &p.dir),
        author: p.manifest.author.clone(),
        license: p.manifest.license.clone(),
        homepage: p.manifest.homepage.clone(),
        keywords: p.manifest.triggers.keywords.clone(),
        running: p.live.is_some(),
        pid: p.live.as_ref().and_then(|l| l.pid()),
        working_set_bytes: p.live.as_ref().and_then(|l| l.memory_bytes()),
        max_memory_mb: p.manifest.resources.max_memory_mb,
        idle_timeout_secs: p.manifest.resources.idle_timeout_secs,
        declared_permissions: declared,
        granted_permissions: granted,
        bundled_trusted: bundled,
        declared_hotkeys: p.manifest.hotkeys.clone(),
        declared_events: p.manifest.events.clone(),
        settings_schema: p.manifest.settings.clone(),
        has_ui: p.manifest.has_ui(),
        tray_actions_count: p.manifest.tray_actions.len(),
        file_actions_count: p.manifest.file_actions.len(),
    }
}

/// Resolved active hotkey binding declared by an enabled Protocol v2/v3 plugin.
#[derive(Debug, Clone)]
pub struct ActivePluginHotkey {
    pub plugin_id: String,
    pub hotkey_id: String,
    pub label: String,
    pub spec: String,
    pub trigger_query: String,
    pub capture_selection: bool,
}

/// Merges manifest `[[settings]]` default values with user overrides in `config.toml`.
pub(crate) fn effective_plugin_settings(
    manifest: &PluginManifest,
    all_overrides: &BTreeMap<String, BTreeMap<String, Value>>,
) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for field in &manifest.settings {
        if !field.default.is_null() {
            out.insert(field.key.clone(), field.default.clone());
        }
    }
    let key_lower = manifest.id.to_ascii_lowercase();
    if let Some(ov) = all_overrides.get(&key_lower).or_else(|| all_overrides.get(&manifest.id)) {
        for (k, v) in ov {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// Collects up to 16 active global hotkeys declared by enabled Protocol v2 plugins.
pub(crate) fn collect_active_plugin_hotkeys(
    plugins: &HashMap<String, RegisteredPlugin>,
    disabled_ids: &HashSet<String>,
    cfg: &TomoyoConfig,
) -> Vec<ActivePluginHotkey> {
    let mut out = Vec::new();
    let mut sorted: Vec<&RegisteredPlugin> = plugins.values().collect();
    sorted.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    for plug in sorted {
        let pid_low = plug.manifest.id.to_ascii_lowercase();
        if disabled_ids.contains(&pid_low) {
            continue;
        }
        for decl in &plug.manifest.hotkeys {
            let slot_key = format!("{pid_low}:{}", decl.id.to_ascii_lowercase());
            let spec = cfg
                .plugin_hotkeys
                .get(&slot_key)
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|| decl.default_hotkey.trim().to_string());
            if spec.is_empty() {
                continue;
            }
            out.push(ActivePluginHotkey {
                plugin_id: plug.manifest.id.clone(),
                hotkey_id: decl.id.clone(),
                label: decl.label.clone(),
                spec,
                trigger_query: decl.trigger_query.clone(),
                capture_selection: decl.capture_selection,
            });
            if out.len() >= 16 {
                return out;
            }
        }
    }
    out
}

fn dispatch_event_timeout_ms(query_timeout_ms: u64) -> u64 {
    query_timeout_ms.clamp(2500, 4000)
}

/// Dispatches a Protocol v2/v3 `tomoyo/event` to enabled subscribed STDIO plugins that hold permissions.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_plugin_event(
    plugins: &mut HashMap<String, RegisteredPlugin>,
    disabled_ids: &HashSet<String>,
    perms: &mut PermissionStore,
    all_settings: &BTreeMap<String, BTreeMap<String, Value>>,
    target_plugin: Option<&str>,
    payload: &PluginEventPayload,
    interactive: bool,
) -> (Vec<ExecuteResponse>, bool) {
    let mut responses = Vec::new();
    let mut any_spawned = false;
    let needs_clip = matches!(
        payload.event,
        PluginEventKind::ClipboardText | PluginEventKind::ClipboardImage
    );

    for (id, plug) in plugins.iter_mut() {
        if let Some(target) = target_plugin
            && !id.eq_ignore_ascii_case(target) {
                continue;
            }
        if disabled_ids.contains(&id.to_ascii_lowercase()) {
            continue;
        }
        if !plug.manifest.events.contains(&payload.event) {
            continue;
        }
        if needs_clip {
            let bundled = is_bundled_plugin_dir(&plug.dir);
            let granted = perms.effective_granted(&plug.manifest.id, &plug.manifest.permissions, bundled);
            if !granted.contains(&Permission::Clipboard) {
                continue;
            }
        }
        match ensure_live(plug, perms, interactive) {
            Ok(spawned) => any_spawned |= spawned,
            Err(e) => {
                tracing::warn!(plugin_id = %id, event = ?payload.event, error = %e, "Failed to spawn plugin for event");
                continue;
            }
        }
        let mut plug_payload = payload.clone();
        if plug_payload.plugin_settings.is_empty() {
            plug_payload.plugin_settings = effective_plugin_settings(&plug.manifest, all_settings);
        }
        let Ok(params) = serde_json::to_value(&plug_payload) else { continue; };
        let timeout = Duration::from_millis(dispatch_event_timeout_ms(plug.manifest.resources.query_timeout_ms));
        let first_err = match plug.live.as_mut() {
            Some(LiveRuntime::Stdio(proc)) => match proc.call(METHOD_EVENT, params.clone(), timeout) {
                Ok(val) => {
                    if let Ok(resp) = serde_json::from_value::<ExecuteResponse>(val) {
                        responses.push(resp);
                    }
                    None
                }
                Err(e) => Some(e),
            },
            _ => None,
        };
        if let Some(err) = first_err {
            tracing::warn!(plugin_id = %id, event = ?payload.event, error = %err, "Plugin event RPC failed; resetting runtime and retrying once");
            plug.live = None;
            match ensure_live(plug, perms, interactive) {
                Ok(spawned) => {
                    any_spawned |= spawned;
                    if let Some(LiveRuntime::Stdio(proc)) = plug.live.as_mut() {
                        match proc.call(METHOD_EVENT, params, timeout) {
                            Ok(val) => {
                                if let Ok(resp) = serde_json::from_value::<ExecuteResponse>(val) {
                                    responses.push(resp);
                                }
                            }
                            Err(e2) => {
                                tracing::warn!(plugin_id = %id, event = ?payload.event, error = %e2, "Plugin event retry failed; clearing runtime handle");
                                plug.live = None;
                            }
                        }
                    }
                }
                Err(e2) => tracing::warn!(plugin_id = %id, event = ?payload.event, error = %e2, "Plugin event retry spawn failed"),
            }
        }
    }
    (responses, any_spawned)
}

#[cfg(test)]
mod tests {
    use super::dispatch_event_timeout_ms;

    #[test]
    fn event_timeout_clamps_to_safe_cold_start_floor() {
        assert_eq!(dispatch_event_timeout_ms(500), 2500);
        assert_eq!(dispatch_event_timeout_ms(2000), 2500);
        assert_eq!(dispatch_event_timeout_ms(3000), 3000);
        assert_eq!(dispatch_event_timeout_ms(9000), 4000);
    }
}
