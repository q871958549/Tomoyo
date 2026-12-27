//! Shared dual-state Remote/Local hotkey context state machine & remote-window classifier.

use crate::Lang;

/// Reason the user is temporarily overriding remote-desktop hotkey yielding back to the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LocalOverrideKind {
    /// User clicked the taskbar, desktop, titlebar, or hovered into the taskbar/dock zone.
    PointerOutside,
    /// User explicitly pressed the non-yieldable Host Key (e.g. `Ctrl+Alt+Space` / `Pause`).
    HostKey,
}

/// Logical ownership state for Tomoyo global hotkeys relative to remote-desktop / fullscreen apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyContext {
    /// Normal local desktop foreground window: all global hotkeys active on the host.
    Local,
    /// Genuine remote-desktop canvas or fullscreen window: normal hotkeys yielded.
    Remote { app: String, reason: &'static str },
    /// Remote/fullscreen window stays active, but host hotkeys are temporarily active locally.
    LocalOverride { app: String, reason: &'static str, kind: LocalOverrideKind },
}

/// Pure, cross-platform state machine coordinating Remote <-> Local hotkey transitions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyContextState {
    ctx: HotkeyContext,
}

impl Default for HotkeyContextState {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyContextState {
    pub fn new() -> Self {
        Self { ctx: HotkeyContext::Local }
    }

    pub fn context(&self) -> &HotkeyContext {
        &self.ctx
    }

    pub fn should_yield(&self) -> bool {
        matches!(self.ctx, HotkeyContext::Remote { .. })
    }

    pub fn is_remote(&self) -> bool {
        matches!(self.ctx, HotkeyContext::Remote { .. })
    }

    pub fn is_local_override(&self) -> bool {
        matches!(self.ctx, HotkeyContext::LocalOverride { .. })
    }

    pub fn is_pointer_override(&self) -> bool {
        matches!(
            self.ctx,
            HotkeyContext::LocalOverride { kind: LocalOverrideKind::PointerOutside, .. }
        )
    }

    /// Called when the OS explicitly activates a foreground window.
    /// Clears any prior `LocalOverride` so returning from a screenshot/launcher re-arms cleanly.
    /// Returns `true` if `should_yield()` changed.
    pub fn on_foreground_activated(&mut self, target: Option<(String, &'static str)>) -> bool {
        let prev = self.should_yield();
        self.ctx = match target {
            Some((app, reason)) => HotkeyContext::Remote { app, reason },
            None => HotkeyContext::Local,
        };
        prev != self.should_yield()
    }

    /// Reconciles state with current foreground window during config reload or resume without
    /// dropping an active `LocalOverride` for the same remote app.
    pub fn sync_foreground_state(&mut self, target: Option<(String, &'static str)>) -> bool {
        let prev = self.should_yield();
        self.ctx = match target {
            None => HotkeyContext::Local,
            Some((app, reason)) => match &self.ctx {
                HotkeyContext::LocalOverride { app: cur, kind, .. } if cur == &app => {
                    HotkeyContext::LocalOverride { app, reason, kind: *kind }
                }
                _ => HotkeyContext::Remote { app, reason },
            },
        };
        prev != self.should_yield()
    }

    /// Pointer/taskbar auto-restore is strictly scoped to remote-desktop (`excluded_app`) sessions,
    /// never fullscreen games or videos where edge-panning overlaps hidden OS panels.
    pub fn allows_pointer_restore(&self) -> bool {
        matches!(
            &self.ctx,
            HotkeyContext::Remote { reason, .. } | HotkeyContext::LocalOverride { reason, .. }
                if *reason == "excluded_app"
        )
    }

    /// User clicked taskbar/desktop/titlebar or dwelled in the taskbar zone.
    pub fn on_local_pointer_intent(&mut self) -> bool {
        let prev = self.should_yield();
        if let HotkeyContext::Remote { app, reason } = self.ctx.clone()
            && reason == "excluded_app"
        {
            self.ctx = HotkeyContext::LocalOverride {
                app,
                reason,
                kind: LocalOverrideKind::PointerOutside,
            };
        }
        prev != self.should_yield()
    }

    /// User returned to the remote canvas.
    /// Set `allow_override_host_key = true` for explicit clicks (Windows); `false` for hover dwell
    /// (Linux) so an explicit fullscreen Host Key toggle never auto-reverts under a stationary cursor.
    pub fn on_remote_canvas_intent(&mut self, allow_override_host_key: bool) -> bool {
        let prev = self.should_yield();
        if let HotkeyContext::LocalOverride { app, reason, kind } = self.ctx.clone()
            && (kind == LocalOverrideKind::PointerOutside || allow_override_host_key)
        {
            self.ctx = HotkeyContext::Remote { app, reason };
        }
        prev != self.should_yield()
    }

    /// User pressed the non-yieldable Host Key (`hotkey_local_toggle`).
    pub fn on_host_key_pressed(&mut self, fg_target: Option<(String, &'static str)>) -> bool {
        let prev = self.should_yield();
        self.ctx = match self.ctx.clone() {
            HotkeyContext::Remote { app, reason } => HotkeyContext::LocalOverride {
                app,
                reason,
                kind: LocalOverrideKind::HostKey,
            },
            HotkeyContext::LocalOverride { app, reason, .. } => {
                HotkeyContext::Remote { app, reason }
            }
            HotkeyContext::Local => match fg_target {
                Some((app, reason)) => HotkeyContext::LocalOverride {
                    app,
                    reason,
                    kind: LocalOverrideKind::HostKey,
                },
                None => HotkeyContext::Local,
            },
        };
        prev != self.should_yield()
    }

    /// Short tray tooltip status suffix reflecting remote/override state.
    pub fn tray_status_suffix(&self, lang: Lang) -> Option<String> {
        match &self.ctx {
            HotkeyContext::Local => None,
            HotkeyContext::Remote { app, .. } => Some(match lang {
                Lang::Zh => format!("已透传至 {app}"),
                Lang::En => format!("Yielded to {app}"),
            }),
            HotkeyContext::LocalOverride { .. } => Some(match lang {
                Lang::Zh => "本机临时接管".into(),
                Lang::En => "Local Override".into(),
            }),
        }
    }
}

/// Distinguishes genuine remote-desktop session windows from non-session utility windows
/// (such as RustDesk's home/lobby, Settings, or small controlled-side connection manager).
pub fn classify_excluded_window(app_token: &str, title: &str, width: i32, height: i32) -> bool {
    let app = app_token.trim().to_ascii_lowercase();
    if app == "rustdesk" || app.contains("rustdesk") {
        if width > 0 && height > 0 && (width < 540 || height < 340) {
            return false;
        }
        let t = title.trim().to_ascii_lowercase();
        if !t.is_empty()
            && matches!(
                t.as_str(),
                "rustdesk" | "rustdesk settings" | "rustdesk - settings" | "rustdesk - 设置"
            )
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_rustdesk_lobby_cm_and_session_windows() {
        assert!(!classify_excluded_window("rustdesk", "RustDesk", 800, 600));
        assert!(!classify_excluded_window("Rustdesk", "RustDesk Settings", 900, 650));
        assert!(!classify_excluded_window("rustdesk", "RustDesk - 设置", 900, 650));
        assert!(!classify_excluded_window("rustdesk", "WorkPC - RustDesk", 360, 450));
        assert!(!classify_excluded_window("rustdesk", "", 160, 28));
        assert!(classify_excluded_window("rustdesk", "WorkPC - RustDesk", 1920, 1080));
        assert!(classify_excluded_window("rustdesk", "123456789 - RustDesk", 1280, 720));
        assert!(classify_excluded_window("rustdesk", "", 1920, 1080));
        assert!(classify_excluded_window("remmina", "Remmina", 800, 600));
    }

    #[test]
    fn transitions_between_remote_pointer_override_and_host_key() {
        let mut sm = HotkeyContextState::new();
        assert!(!sm.should_yield());
        assert_eq!(sm.tray_status_suffix(Lang::Zh), None);

        let rd = Some(("rustdesk".to_string(), "excluded_app"));
        assert!(sm.on_foreground_activated(rd.clone()));
        assert!(sm.should_yield());
        assert_eq!(sm.tray_status_suffix(Lang::Zh).as_deref(), Some("已透传至 rustdesk"));

        // Taskbar/outside pointer intent enters PointerOutside override.
        assert!(sm.on_local_pointer_intent());
        assert!(!sm.should_yield());
        assert!(sm.is_pointer_override());
        assert_eq!(sm.tray_status_suffix(Lang::Zh).as_deref(), Some("本机临时接管"));

        // Config reload sync keeps active LocalOverride for same remote app.
        assert!(!sm.sync_foreground_state(rd.clone()));
        assert!(sm.is_pointer_override());

        // Returning to canvas via dwell reverts PointerOutside override.
        assert!(sm.on_remote_canvas_intent(false));
        assert!(sm.is_remote());

        // Host Key toggles Remote -> HostKey override; dwell MUST NOT revert HostKey.
        assert!(sm.on_host_key_pressed(rd.clone()));
        assert!(sm.is_local_override());
        assert!(!sm.on_remote_canvas_intent(false));
        assert!(sm.is_local_override());

        // Explicit click inside remote canvas (Windows) DOES revert HostKey override.
        assert!(sm.on_remote_canvas_intent(true));
        assert!(sm.is_remote());

        // Host Key toggles back, and foreground reactivation clears override cleanly.
        assert!(sm.on_host_key_pressed(rd.clone()));
        assert!(sm.is_local_override());
        assert!(sm.on_foreground_activated(rd));
        assert!(sm.is_remote());

        // Leaving remote desktop returns to Local.
        assert!(sm.on_foreground_activated(None));
        assert_eq!(sm.context(), &HotkeyContext::Local);
    }

    #[test]
    fn fullscreen_games_never_restore_on_pointer_intent_but_allow_host_key() {
        let mut sm = HotkeyContextState::new();
        for reason in ["fullscreen", "fullscreen_quns", "borderless_fullscreen"] {
            let game = Some(("dota2".to_string(), reason));
            assert!(sm.on_foreground_activated(game.clone()));
            assert!(!sm.allows_pointer_restore());
            assert!(!sm.on_local_pointer_intent());
            assert!(sm.should_yield());

            // Explicit Host Key still toggles temporary local override on demand.
            assert!(sm.on_host_key_pressed(game.clone()));
            assert!(sm.is_local_override());
            assert!(!sm.allows_pointer_restore());
            assert!(!sm.on_remote_canvas_intent(false));
            assert!(sm.is_local_override());
            assert!(sm.on_foreground_activated(game));
            assert!(sm.should_yield());
            assert!(sm.on_foreground_activated(None));
        }

        // Windowed remote-desktop apps keep taskbar/outside pointer restore active.
        assert!(sm.on_foreground_activated(Some(("rustdesk".to_string(), "excluded_app"))));
        assert!(sm.allows_pointer_restore());
        assert!(sm.on_local_pointer_intent());
        assert!(!sm.should_yield());
        assert!(sm.is_pointer_override());
    }
}
