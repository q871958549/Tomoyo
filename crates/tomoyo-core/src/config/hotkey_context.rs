//! Shared dual-state Remote/Local hotkey context state machine & remote-window classifier.

use crate::Lang;
use std::time::{Duration, Instant};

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
    last_entry_hint: Option<Instant>,
}

impl Default for HotkeyContextState {
    fn default() -> Self {
        Self::new()
    }
}

impl HotkeyContextState {
    pub fn new() -> Self {
        Self { ctx: HotkeyContext::Local, last_entry_hint: None }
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
                HotkeyContext::LocalOverride { app: cur, kind, reason: prev } if cur == &app && *prev == reason => {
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
        // Focus notifications may still be queued. Never toggle a stale session.
        self.sync_foreground_state(fg_target);
        self.ctx = match self.ctx.clone() {
            HotkeyContext::Remote { app, reason } => HotkeyContext::LocalOverride {
                app,
                reason,
                kind: LocalOverrideKind::HostKey,
            },
            HotkeyContext::LocalOverride { app, reason, .. } => {
                HotkeyContext::Remote { app, reason }
            }
            HotkeyContext::Local => HotkeyContext::Local,
        };
        prev != self.should_yield()
    }

    /// The region action is already resolved locally. Return the shortcut slots
    /// before dispatch so a failed/cancelled capture cannot leave them claimed.
    /// Further focus changes (including reconnect) always win over this intent.
    pub fn consume_local_capture(&mut self) -> bool {
        if !self.allows_pointer_restore() || !self.is_local_override() { return false; }
        self.on_remote_canvas_intent(true)
    }

    pub fn tray_context_line(&self, lang: Lang, paused: bool, key: &str, registered: bool) -> String {
        if paused { return lang.pick("快捷键已停用", "Shortcuts paused").into(); }
        let mut line = self.tray_status_suffix(lang)
            .unwrap_or_else(|| lang.pick("快捷键在本机", "Local shortcuts").into());
        if !key.trim().is_empty() {
            line.push_str(lang.pick(" · 切换 ", " · Switch "));
            line.push_str(key.trim());
            if !registered { line.push_str(lang.pick("（未生效）", " (unavailable)")); }
        }
        line
    }

    /// Only entry into a remote session and explicit switches need feedback.
    /// Suppress focus churn when a temporary window or the capture helper closes.
    pub fn show_context_hint(&mut self, manual: bool, now: Instant) -> bool {
        if !self.allows_pointer_restore() { return false; }
        if !manual && (!self.should_yield() || self.last_entry_hint.is_some_and(|t| {
            now.saturating_duration_since(t) < Duration::from_secs(12)
        })) { return false; }
        self.last_entry_hint = Some(now);
        true
    }

    /// Short tray tooltip status suffix reflecting remote/override state.
    pub fn tray_status_suffix(&self, lang: Lang) -> Option<String> {
        match &self.ctx {
            HotkeyContext::Local => None,
            HotkeyContext::Remote { reason: "excluded_app", .. } => {
                Some(lang.pick("本机已让出快捷键", "Local shortcuts yielded").into())
            }
            HotkeyContext::Remote { .. } => Some(lang.pick("全屏避让中", "Fullscreen mode").into()),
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
    fn capture_does_not_pin_host_keys_on_failure_cancel_or_reconnect() {
        let mut sm = HotkeyContextState::new();
        let rd = Some(("rustdesk".into(), "excluded_app"));
        assert!(!sm.consume_local_capture());
        sm.on_foreground_activated(rd.clone());
        // The tray can request a local shot directly, with no override.
        assert!(!sm.consume_local_capture());
        assert!(sm.should_yield());
        for via_taskbar in [false, true] {
            if via_taskbar { sm.on_local_pointer_intent(); } else { sm.on_host_key_pressed(rd.clone()); }
            assert!(sm.consume_local_capture());
            // No callback required from a failed child process.
            assert!(sm.should_yield());
            assert!(!sm.consume_local_capture());
            sm.on_foreground_activated(None); // screenshot overlay
            assert!(!sm.should_yield());
            sm.on_foreground_activated(rd.clone()); // cancellation or return
            assert!(sm.should_yield());
        }
        sm.on_foreground_activated(None); // user switched to a local window
        assert!(!sm.consume_local_capture());
        assert!(!sm.should_yield());
        sm.on_host_key_pressed(rd.clone());
        sm.on_host_key_pressed(None); // stale event after disconnect
        assert_eq!(sm.context(), &HotkeyContext::Local);
        assert!(sm.on_foreground_activated(rd));
    }

    #[test]
    fn switch_feedback_uses_actual_binding_and_ignores_focus_churn_and_games() {
        let mut sm = HotkeyContextState::new();
        let rd = Some(("rustdesk".into(), "excluded_app"));
        let now = Instant::now();
        assert!(!sm.show_context_hint(true, now));
        sm.on_foreground_activated(rd.clone());
        assert!(sm.show_context_hint(false, now));
        assert!(!sm.show_context_hint(false, now + Duration::from_secs(1)));
        let line = sm.tray_context_line(Lang::Zh, false, "Pause", true);
        assert_eq!(line, "本机已让出快捷键 · 切换 Pause");
        assert!(sm.tray_context_line(Lang::En, false, "Pause", false).contains("unavailable"));
        assert!(!sm.tray_context_line(Lang::Zh, true, "Pause", true).contains("Pause"));
        sm.on_host_key_pressed(rd);
        assert!(sm.show_context_hint(true, now + Duration::from_secs(1)));
        assert_eq!(sm.tray_context_line(Lang::Zh, false, "", false), "本机临时接管");
        for reason in ["fullscreen", "fullscreen_quns", "borderless_fullscreen"] {
            let game = Some(("game".into(), reason));
            sm.on_foreground_activated(game.clone());
            assert!(!sm.show_context_hint(false, now));
            sm.on_host_key_pressed(game);
            assert!(!sm.show_context_hint(true, now));
            assert!(!sm.consume_local_capture());
        }
    }

    #[test]
    fn transitions_between_remote_pointer_override_and_host_key() {
        let mut sm = HotkeyContextState::new();
        assert!(!sm.should_yield());
        assert_eq!(sm.tray_status_suffix(Lang::Zh), None);

        let rd = Some(("rustdesk".to_string(), "excluded_app"));
        assert!(sm.on_foreground_activated(rd.clone()));
        assert!(sm.should_yield());
        assert_eq!(sm.tray_status_suffix(Lang::Zh).as_deref(), Some("本机已让出快捷键"));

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
