//! KGlobalAccel shortcut slot registration, teardown & health helpers.

use crate::linux::hotkeys::{HotkeyAction, HotkeyManager};
use crate::linux::portal_hotkeys::spec_to_qt_key;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use tomoyo_core::{load_or_init_flows, save_hotkey_health, HotkeyHealthReport, HotkeySlotStatus, TomoyoConfig};
use tomoyo_plugin_host::PluginHost;

unsafe extern "C" {
    fn tomoyo_kga_register(
        hk: *mut c_void,
        act_id: *const c_char,
        friendly: *const c_char,
        qt_key: c_int,
        allow_override: c_int,
        owner_out: *mut c_char,
        olen: usize,
    ) -> c_int;
    fn tomoyo_kga_destroy(hk: *mut c_void);
}

impl HotkeyManager {
    pub(super) fn sync_kga_slots(&mut self, cfg: &TomoyoConfig, plugin_host: &PluginHost, health: &mut HotkeyHealthReport) {
        let ov = c_int::from(cfg.override_conflict_hotkeys);
        let mut active_spec = cfg.hotkey.trim().to_string();
        health.main = self.try_slot("main", "唤出/隐藏 Tomoyo", &cfg.hotkey, ov, HotkeyAction::ToggleMain);
        if !health.main.ok {
            for fb in ["Ctrl+Space", "Ctrl+Shift+Space", "F2"] {
                let st = self.try_slot("main", "唤出/隐藏 Tomoyo", fb, ov, HotkeyAction::ToggleMain);
                if st.ok {
                    active_spec = fb.to_string();
                    health.main = st;
                    health.main.spec = cfg.hotkey.trim().to_string();
                    break;
                }
            }
        }
        self.active_label = active_spec;
        self.conflict_msg = (!health.main.ok).then(|| health.main.reason.clone()).filter(|s| !s.is_empty());

        health.clipboard = HotkeySlotStatus { disabled: true, ..Default::default() };
        health.translate = HotkeySlotStatus { disabled: true, ..Default::default() };
        health.capture = HotkeySlotStatus { disabled: true, ..Default::default() };
        health.pin = HotkeySlotStatus { disabled: true, ..Default::default() };
        health.ocr = HotkeySlotStatus { disabled: true, ..Default::default() };
        health.record = HotkeySlotStatus { disabled: true, ..Default::default() };

        let mut summary = vec![format!("main={}({})", self.active_label, if health.main.ok { "ok" } else { "fail" })];
        health.super_panel = if cfg.super_panel.enabled && !cfg.super_panel.hotkey.trim().is_empty() {
            let sp = cfg.super_panel.hotkey.trim();
            let st = self.try_slot("super_panel", "Tomoyo 超级面板", sp, ov, HotkeyAction::SuperPanel);
            summary.push(format!("super_panel={sp}({})", if st.ok { "ok" } else { "fail" }));
            if !st.ok && !st.reason.is_empty() {
                tracing::warn!(slot = "super_panel", hotkey = %sp, reason = %st.reason, "Super panel global hotkey failed");
            }
            st
        } else {
            HotkeySlotStatus { disabled: true, ..Default::default() }
        };
        health.local_toggle = if !cfg.hotkey_local_toggle.trim().is_empty() {
            let ht = cfg.hotkey_local_toggle.trim();
            let st = self.try_slot(
                crate::linux::hotkeys::HOST_TOGGLE_SLOT_ID,
                "切换本机/远控热键",
                ht,
                ov,
                HotkeyAction::ToggleLocalContext,
            );
            summary.push(format!("host_toggle={ht}({})", if st.ok { "ok" } else { "fail" }));
            if !st.ok && !st.reason.is_empty() {
                tracing::warn!(slot = "host_toggle", hotkey = %ht, reason = %st.reason, "Host toggle hotkey failed");
            }
            st
        } else {
            HotkeySlotStatus { disabled: true, ..Default::default() }
        };
        for (i, hk) in plugin_host.active_plugin_hotkeys(cfg).into_iter().take(16).enumerate() {
            let id = format!("plugin_{i}");
            let label = format!("{} ({})", hk.plugin_id, hk.hotkey_id);
            let slot_key = format!("{}:{}", hk.plugin_id.to_ascii_lowercase(), hk.hotkey_id.to_ascii_lowercase());
            let spec = hk.spec.clone();
            let st = self.try_slot(&id, &label, &spec, ov, HotkeyAction::Plugin(hk));
            summary.push(format!("{label}={spec}({})", if st.ok { "ok" } else { "fail" }));
            if !st.ok && !st.reason.is_empty() {
                tracing::warn!(slot = %id, hotkey = %spec, reason = %st.reason, "Plugin global hotkey failed");
            }
            health.plugins.insert(slot_key, st);
        }
        for (i, fl) in load_or_init_flows()
            .into_iter()
            .filter(|f| f.enabled && !f.hotkey.trim().is_empty())
            .take(16)
            .enumerate()
        {
            let id = format!("flow_{i}");
            let label = format!("工作流: {}", fl.name);
            let st = self.try_slot(&id, &label, &fl.hotkey, ov, HotkeyAction::Flow(fl.id));
            summary.push(format!("{id}={}({})", fl.hotkey, if st.ok { "ok" } else { "fail" }));
        }
        tracing::info!("Linux KGlobalAccel shortcuts synced: {}", summary.join(", "));
        save_hotkey_health(health);
    }

    pub(super) fn register_host_toggle_only(&mut self, cfg: &TomoyoConfig) {
        let ht = cfg.hotkey_local_toggle.trim();
        if self.kga.is_null() || ht.is_empty() {
            return;
        }
        let ov = c_int::from(cfg.override_conflict_hotkeys);
        let st = self.try_slot(
            crate::linux::hotkeys::HOST_TOGGLE_SLOT_ID,
            "切换本机/远控热键",
            ht,
            ov,
            HotkeyAction::ToggleLocalContext,
        );
        if st.ok {
            self.owns_kga_slots = true;
        } else if !st.reason.is_empty() {
            tracing::warn!(slot = "host_toggle", hotkey = %ht, reason = %st.reason, "Host toggle hotkey failed");
        }
    }

    fn try_slot(
        &mut self,
        id: &str,
        friendly: &str,
        spec: &str,
        allow_override: c_int,
        act: HotkeyAction,
    ) -> HotkeySlotStatus {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return HotkeySlotStatus { disabled: true, ..Default::default() };
        }
        let Some(qt) = spec_to_qt_key(trimmed) else {
            return HotkeySlotStatus {
                spec: trimmed.into(),
                ok: false,
                reason: format!("暂不支持的热键格式: {trimmed}"),
                ..Default::default()
            };
        };
        if self.kga.is_null() {
            return HotkeySlotStatus {
                spec: trimmed.into(),
                ok: false,
                reason: "当前会话未提供 KDE KGlobalAccel 服务".into(),
                ..Default::default()
            };
        }
        let cid = CString::new(id).unwrap();
        let cfr = CString::new(friendly).unwrap();
        let mut owner = [0 as c_char; 160];
        let rc = unsafe {
            tomoyo_kga_register(self.kga, cid.as_ptr(), cfr.as_ptr(), qt, allow_override, owner.as_mut_ptr(), owner.len())
        };
        if rc == 1 || rc == 2 {
            self.registered_ids.push(id.into());
            if let Ok(mut list) = self.slots.lock() {
                list.push((id.into(), act));
            }
            let own_str = unsafe { CStr::from_ptr(owner.as_ptr()) }.to_string_lossy().into_owned();
            let reason = if rc == 2 && !own_str.is_empty() {
                format!("已高优接管原 `{own_str}` 快捷键")
            } else {
                String::new()
            };
            HotkeySlotStatus {
                spec: trimmed.into(),
                active: trimmed.into(),
                ok: true,
                overridden: rc == 2,
                reason,
                ..Default::default()
            }
        } else {
            let own_str = unsafe { CStr::from_ptr(owner.as_ptr()) }.to_string_lossy().into_owned();
            let reason = if !own_str.is_empty() {
                format!("热键 `{trimmed}` 已被系统快捷键 `{own_str}` 占用")
            } else {
                format!("KDE KGlobalAccel 注册 `{trimmed}` 失败")
            };
            HotkeySlotStatus { spec: trimmed.into(), ok: false, reason, ..Default::default() }
        }
    }

    pub(super) fn configure_or_open_system_shortcuts(&self) -> &'static str {
        if self.portal.as_ref().is_some_and(|p| p.configure_shortcuts()) {
            return "portal";
        }
        let desk = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_ascii_lowercase();
        let (bin, args): (&str, &[&str]) = if desk.contains("kde") || desk.contains("plasma") {
            ("systemsettings", &["kcm_keys"])
        } else if desk.contains("gnome") || desk.contains("ubuntu") {
            ("gnome-control-center", &["keyboard"])
        } else if desk.contains("cosmic") {
            ("cosmic-settings", &["shortcuts"])
        } else {
            return "unsupported";
        };
        if std::process::Command::new(bin).args(args).spawn().is_ok() {
            "system_settings"
        } else {
            "unsupported"
        }
    }
}

pub(super) fn make_portal_main_status(main_spec: &str, bound: bool) -> HotkeySlotStatus {
    HotkeySlotStatus {
        spec: main_spec.into(),
        active: if bound { main_spec.into() } else { String::new() },
        ok: bound,
        reason: if bound {
            "已通过 XDG Wayland GlobalShortcuts Portal 绑定".into()
        } else {
            "XDG GlobalShortcuts Portal 绑定失败".into()
        },
        ..Default::default()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.unregister_all();
        self.portal = None;
        if !self.kga.is_null() {
            unsafe { tomoyo_kga_destroy(self.kga); }
            self.kga = std::ptr::null_mut();
        }
    }
}
