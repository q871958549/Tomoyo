//! Linux global hotkey orchestration via KDE `org.kde.kglobalaccel` D-Bus + health tracking.

use crate::linux::ipc::schedule_on_ui;
pub(super) use crate::linux::hotkeys_sync::make_portal_main_status;
use crate::linux::portal_hotkeys::{
    apply_portal_trigger_updates, kga_service_available, parse_portal_trigger_pairs,
    PortalHotkeyHandle,
};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::{Arc, Mutex};
use tomoyo_core::{save_hotkey_health, HotkeyHealthReport, HotkeySlotStatus, TomoyoConfig};
use tomoyo_plugin_host::{ActivePluginHotkey, PluginHost};

unsafe extern "C" {
    fn tomoyo_kga_connect(cb: unsafe extern "C" fn(*mut c_void, *const c_char), ctx: *mut c_void) -> *mut c_void;
    fn tomoyo_kga_unregister(hk: *mut c_void, act_id: *const c_char);
    fn tomoyo_kga_purge_all(hk: *mut c_void);
    fn tomoyo_kga_unblock_global(hk: *mut c_void);
}

pub(super) const HOST_TOGGLE_SLOT_ID: &str = "host_toggle";

#[derive(Clone)]
pub enum HotkeyAction {
    ToggleMain,
    SuperPanel,
    ToggleLocalContext,
    Plugin(ActivePluginHotkey),
    Flow(String),
}

type FireHandler = Arc<Mutex<Option<Box<dyn Fn(HotkeyAction) + Send + Sync>>>>;
type HotkeyCtx = (Arc<Mutex<Vec<(String, HotkeyAction)>>>, FireHandler, Arc<Mutex<HotkeyHealthReport>>);

pub struct HotkeyManager {
    pub(super) kga: *mut c_void,
    pub(super) portal: Option<PortalHotkeyHandle>,
    pub(super) registered_ids: Vec<String>,
    pub(super) slots: Arc<Mutex<Vec<(String, HotkeyAction)>>>,
    on_fire: FireHandler,
    pub(super) last_health: Arc<Mutex<HotkeyHealthReport>>,
    paused: bool,
    auto_yielded: bool,
    pub(super) owns_kga_slots: bool,
    pub active_label: String,
    pub conflict_msg: Option<String>,
}

unsafe extern "C" fn on_kga_fired(ctx: *mut c_void, act_ptr: *const c_char) {
    if ctx.is_null() || act_ptr.is_null() {
        return;
    }
    let act_id = unsafe { CStr::from_ptr(act_ptr) }.to_string_lossy().into_owned();
    let state = unsafe { &*(ctx as *const HotkeyCtx) };
    let action_opt = state
        .0
        .lock()
        .ok()
        .and_then(|list| list.iter().find(|(id, _)| id == &act_id).map(|(_, a)| a.clone()));
    if let Some(action) = action_opt {
        tracing::debug!(action = %act_id, "KDE KGlobalAccel shortcut fired");
        let cb_arc = Arc::clone(&state.1);
        schedule_on_ui(move || {
            if let Ok(g) = cb_arc.lock()
                && let Some(cb) = g.as_ref()
            {
                cb(action);
            }
        });
    } else {
        tracing::warn!(action = %act_id, "Ignored unmatched KDE KGlobalAccel action");
    }
}

unsafe extern "C" fn on_portal_changed(ctx: *mut c_void, pairs_ptr: *const c_char) {
    if ctx.is_null() || pairs_ptr.is_null() {
        return;
    }
    let raw = unsafe { CStr::from_ptr(pairs_ptr) }.to_string_lossy().into_owned();
    let pairs = parse_portal_trigger_pairs(&raw);
    if pairs.is_empty() {
        return;
    }
    let state = unsafe { &*(ctx as *const HotkeyCtx) };
    if let Ok(mut health) = state.2.lock()
        && let Some(actual) = apply_portal_trigger_updates(&pairs, &mut health)
    {
        tracing::info!(main_trigger = %actual, "Wayland GlobalShortcuts Portal readback updated");
        save_hotkey_health(&health);
    }
}

impl HotkeyManager {
    pub fn new() -> Self {
        let slots = Arc::new(Mutex::new(Vec::new()));
        let on_fire: FireHandler = Arc::new(Mutex::new(None));
        let last_health = Arc::new(Mutex::new(HotkeyHealthReport::default()));
        let box_ctx = Box::new((Arc::clone(&slots), Arc::clone(&on_fire), Arc::clone(&last_health)));
        let ctx_ptr = Box::into_raw(box_ctx);
        let (kga, portal) = if kga_service_available() {
            (unsafe { tomoyo_kga_connect(on_kga_fired, ctx_ptr.cast()) }, None)
        } else {
            (
                std::ptr::null_mut(),
                PortalHotkeyHandle::connect(on_kga_fired, on_portal_changed, ctx_ptr.cast()),
            )
        };
        Self {
            kga,
            portal,
            registered_ids: Vec::new(),
            slots,
            on_fire,
            last_health,
            paused: false,
            auto_yielded: false,
            owns_kga_slots: false,
            active_label: "Alt+Space".into(),
            conflict_msg: None,
        }
    }

    /// Creates an inert manager for headless `--self-test` / non-tray shells without touching D-Bus.
    pub fn new_inactive() -> Self {
        Self {
            kga: std::ptr::null_mut(),
            portal: None,
            registered_ids: Vec::new(),
            slots: Arc::new(Mutex::new(Vec::new())),
            on_fire: Arc::new(Mutex::new(None)),
            last_health: Arc::new(Mutex::new(HotkeyHealthReport::default())),
            paused: false,
            auto_yielded: false,
            owns_kga_slots: false,
            active_label: "Alt+Space".into(),
            conflict_msg: None,
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_auto_yielded(&self) -> bool {
        self.auto_yielded
    }

    pub fn set_auto_yielded(&mut self, want_yield: bool, cfg: &TomoyoConfig, plugin_host: &PluginHost) {
        if self.paused { self.auto_yielded = false; return; }
        if want_yield == self.auto_yielded { return; }
        self.auto_yielded = want_yield;
        if want_yield {
            if !self.kga.is_null() && self.owns_kga_slots {
                let mut kept = Vec::new();
                for id in self.registered_ids.drain(..) {
                    if id == HOST_TOGGLE_SLOT_ID {
                        kept.push(id);
                    } else if let Ok(cs) = CString::new(id) {
                        unsafe { tomoyo_kga_unregister(self.kga, cs.as_ptr()); }
                    }
                }
                self.registered_ids = kept;
                self.owns_kga_slots = !self.registered_ids.is_empty();
            }
            if let Ok(mut s) = self.slots.lock() {
                s.retain(|(id, _)| id == HOST_TOGGLE_SLOT_ID);
            }
            if !self.kga.is_null()
                && !cfg.hotkey_local_toggle.trim().is_empty()
                && !self.registered_ids.iter().any(|id| id == HOST_TOGGLE_SLOT_ID)
            {
                self.register_host_toggle_only(cfg);
            }
            tracing::info!("Auto-yielded Linux global hotkeys (kept Host Key active)");
        } else {
            self.register_all(cfg, plugin_host);
            tracing::info!("Restored Linux global hotkeys after leaving excluded/fullscreen window");
        }
    }

    pub fn set_paused(&mut self, paused: bool, cfg: &TomoyoConfig, plugin_host: &PluginHost) -> bool {
        self.paused = paused;
        self.auto_yielded = false;
        if paused {
            self.unregister_all();
            self.active_label = cfg.lang().pick("快捷键已停用", "Hotkeys Paused").into();
            self.conflict_msg = None;
            save_hotkey_health(&HotkeyHealthReport {
                main: HotkeySlotStatus {
                    spec: cfg.hotkey.trim().into(),
                    disabled: true,
                    reason: cfg.lang().pick("已通过托盘一键停用全局快捷键", "Paused via system tray").into(),
                    ..Default::default()
                },
                clipboard: HotkeySlotStatus { disabled: true, ..Default::default() },
                translate: HotkeySlotStatus { disabled: true, ..Default::default() },
                capture: HotkeySlotStatus { disabled: true, ..Default::default() },
                pin: HotkeySlotStatus { disabled: true, ..Default::default() },
                ocr: HotkeySlotStatus { disabled: true, ..Default::default() },
                record: HotkeySlotStatus { disabled: true, ..Default::default() },
                super_panel: HotkeySlotStatus { disabled: true, ..Default::default() },
                local_toggle: HotkeySlotStatus { disabled: true, ..Default::default() },
                plugins: Default::default(),
                updated_at_unix: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            });
            tracing::info!("Linux global hotkeys paused via tray toggle");
        } else {
            self.auto_yielded = crate::linux::hotkey_avoid::should_avoid_hotkey(false);
            // Resume also needs the non-yieldable switch while on a remote desktop.
            self.register_all(cfg, plugin_host);
            tracing::info!("Linux global hotkeys resumed via tray toggle");
        }
        self.paused
    }

    pub fn set_handler<F: Fn(HotkeyAction) + Send + Sync + 'static>(&self, f: F) {
        if let Ok(mut g) = self.on_fire.lock() {
            *g = Some(Box::new(f));
        }
    }

    pub fn unregister_all(&mut self) {
        if !self.kga.is_null() && self.owns_kga_slots {
            for id in self.registered_ids.drain(..) {
                if let Ok(cs) = CString::new(id) {
                    unsafe { tomoyo_kga_unregister(self.kga, cs.as_ptr()); }
                }
            }
            unsafe { tomoyo_kga_purge_all(self.kga); }
        } else {
            self.registered_ids.clear();
        }
        self.owns_kga_slots = false;
        if let Ok(mut s) = self.slots.lock() {
            s.clear();
        }
    }

    pub fn register_all(&mut self, cfg: &TomoyoConfig, plugin_host: &PluginHost) {
        if self.paused || self.auto_yielded {
            self.unregister_all();
            if self.paused {
                self.active_label = cfg.lang().pick("快捷键已停用", "Hotkeys Paused").into();
                self.conflict_msg = None;
            } else if !self.kga.is_null() && !cfg.hotkey_local_toggle.trim().is_empty() {
                self.register_host_toggle_only(cfg);
            }
            return;
        }
        if !self.kga.is_null() {
            for id in self.registered_ids.drain(..) {
                if let Ok(cs) = CString::new(id) {
                    unsafe { tomoyo_kga_unregister(self.kga, cs.as_ptr()); }
                }
            }
            // Clear stale slots left by any previous instance before claiming KGlobalAccel ownership.
            unsafe {
                tomoyo_kga_purge_all(self.kga);
                tomoyo_kga_unblock_global(self.kga);
            }
            self.owns_kga_slots = true;
        } else {
            self.registered_ids.clear();
        }
        if let Ok(mut s) = self.slots.lock() {
            s.clear();
        }
        let mut health = HotkeyHealthReport {
            updated_at_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            ..Default::default()
        };

        if self.kga.is_null() && let Some(portal) = self.portal.take() {
            let (label, conflict) = portal.sync_portal_slots(cfg, plugin_host, &mut health, &mut self.registered_ids, &self.slots);
            self.portal = Some(portal);
            self.active_label = label;
            self.conflict_msg = conflict;
            if let Ok(mut lh) = self.last_health.lock() { *lh = health.clone(); }
            save_hotkey_health(&health);
            return;
        }

        self.sync_kga_slots(cfg, plugin_host, &mut health);
    }
}

#[cfg(test)]
mod tests {
    use super::HotkeyManager;

    #[test]
    fn inactive_hotkey_manager_never_claims_kga_or_purges_on_drop() {
        let mut mgr = HotkeyManager::new_inactive();
        assert!(mgr.kga.is_null());
        assert!(mgr.portal.is_none());
        assert!(!mgr.owns_kga_slots);
        mgr.unregister_all();
        assert!(!mgr.owns_kga_slots);
        drop(mgr);
    }
}
