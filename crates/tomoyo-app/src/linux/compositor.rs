//! Multi-compositor Wayland presentation (`KDE Plasma`, `GNOME`, `Hyprland`, `Sway`, `Niri`, `COSMIC`, `X11`).
//!
//! Pairs `xdg_activation_v1` token activation with compositor-native floating/focus/move
//! dispatches and logs exact hotkey/protocol capabilities (`GlobalShortcuts` portal vs `KGlobalAccel`,
//! `wlr_layer_shell_v1`, `xdg_activation_v1`).

use crate::linux::{
    tomoyo_linux_wl_activate_title, tomoyo_linux_wl_has_activation, tomoyo_linux_wl_has_layer_shell,
};
use std::ffi::CString;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxCompositor {
    KdeWayland,
    GnomeWayland,
    Hyprland,
    Sway,
    Niri,
    CosmicWayland,
    WaylandOther,
    X11,
}

impl LinuxCompositor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KdeWayland => "KDE Plasma Wayland",
            Self::GnomeWayland => "GNOME Wayland",
            Self::Hyprland => "Hyprland",
            Self::Sway => "Sway",
            Self::Niri => "Niri",
            Self::CosmicWayland => "COSMIC Wayland",
            Self::WaylandOther => "Wayland (wlroots/other)",
            Self::X11 => "X11",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyBackendKind {
    KGlobalAccel,
    GlobalShortcutsPortal,
    X11Fallback,
}

impl HotkeyBackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KGlobalAccel => "KGlobalAccel",
            Self::GlobalShortcutsPortal => "GlobalShortcuts-Portal",
            Self::X11Fallback => "X11/IPC-Fallback",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompositorCapabilities {
    pub compositor: LinuxCompositor,
    pub hotkey_backend: HotkeyBackendKind,
    pub kglobalaccel: bool,
    pub global_shortcuts_portal: bool,
    pub wlr_layer_shell_v1: bool,
    pub xdg_activation_v1: bool,
}

impl CompositorCapabilities {
    pub fn resolve(
        compositor: LinuxCompositor,
        xdg_activation_v1: bool,
        wlr_layer_shell_v1: bool,
        kglobalaccel: bool,
        global_shortcuts_portal: bool,
    ) -> Self {
        let hotkey_backend = if kglobalaccel {
            HotkeyBackendKind::KGlobalAccel
        } else if global_shortcuts_portal && compositor != LinuxCompositor::X11 {
            HotkeyBackendKind::GlobalShortcutsPortal
        } else {
            HotkeyBackendKind::X11Fallback
        };
        Self {
            compositor,
            hotkey_backend,
            kglobalaccel,
            global_shortcuts_portal,
            wlr_layer_shell_v1,
            xdg_activation_v1,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CompositorEnv<'a> {
    pub wayland_display: Option<&'a str>,
    pub hypr_sig: Option<&'a str>,
    pub sway_sock: Option<&'a str>,
    pub niri_sock: Option<&'a str>,
    pub cosmic_sock: Option<&'a str>,
    pub desktop: Option<&'a str>,
}

fn non_empty(v: Option<&str>) -> bool {
    v.is_some_and(|s| !s.trim().is_empty())
}

pub fn detect_compositor_with_env(env: CompositorEnv<'_>) -> LinuxCompositor {
    if !non_empty(env.wayland_display) {
        return LinuxCompositor::X11;
    }
    if non_empty(env.hypr_sig) {
        return LinuxCompositor::Hyprland;
    }
    if non_empty(env.sway_sock) {
        return LinuxCompositor::Sway;
    }
    if non_empty(env.niri_sock) {
        return LinuxCompositor::Niri;
    }
    if non_empty(env.cosmic_sock) {
        return LinuxCompositor::CosmicWayland;
    }
    let desk = env.desktop.unwrap_or_default().to_ascii_lowercase();
    if desk.contains("kde") || desk.contains("plasma") {
        LinuxCompositor::KdeWayland
    } else if desk.contains("cosmic") {
        LinuxCompositor::CosmicWayland
    } else if desk.contains("niri") {
        LinuxCompositor::Niri
    } else if desk.contains("gnome") || desk.contains("ubuntu") {
        LinuxCompositor::GnomeWayland
    } else if desk.contains("hyprland") {
        LinuxCompositor::Hyprland
    } else if desk.contains("sway") {
        LinuxCompositor::Sway
    } else {
        LinuxCompositor::WaylandOther
    }
}

pub fn detect_compositor() -> LinuxCompositor {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("XDG_SESSION_DESKTOP").ok());
    detect_compositor_with_env(CompositorEnv {
        wayland_display: std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        hypr_sig: std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
        sway_sock: std::env::var("SWAYSOCK").ok().as_deref(),
        niri_sock: std::env::var("NIRI_SOCKET").ok().as_deref(),
        cosmic_sock: std::env::var("COSMIC_SESSION_SOCK").ok().as_deref(),
        desktop: desktop.as_deref(),
    })
}

fn portal_desktop_installed_or_running() -> bool {
    std::path::Path::new("/usr/share/xdg-desktop-portal/portals").is_dir()
        || std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).any(|d| d.join("xdg-desktop-portal").is_file()))
            .unwrap_or(false)
}

fn sanitize_title_token(title: &str) -> String {
    title.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').collect()
}

pub fn build_hyprland_present_batch(title: &str, desired_pos: Option<(i32, i32)>, pin_sticky: bool) -> String {
    let sel = format!("title:^{}$", sanitize_title_token(title));
    let mut parts = vec![format!("dispatch setfloating {sel}"), format!("dispatch focuswindow {sel}")];
    if let Some((x, y)) = desired_pos {
        parts.push(format!("dispatch movewindowpixel exact {x} {y},{sel}"));
    } else if !pin_sticky {
        parts.push(format!("dispatch centerwindow {sel}"));
    }
    if pin_sticky {
        parts.push(format!("dispatch pin {sel}"));
    }
    parts.join("; ")
}

pub fn build_sway_present_cmd(title: &str, desired_pos: Option<(i32, i32)>, pin_sticky: bool) -> String {
    let safe = sanitize_title_token(title);
    let mut actions = vec!["floating enable".to_string(), "focus".to_string()];
    if let Some((x, y)) = desired_pos {
        actions.push(format!("move position {x} px {y} px"));
    } else if !pin_sticky {
        actions.push("move position center".to_string());
    }
    if pin_sticky {
        actions.push("sticky enable".to_string());
    }
    format!("[title=\"^{safe}$\"] {}", actions.join(", "))
}

pub(super) fn log_compositor_capabilities() {
    let comp = detect_compositor();
    let act = unsafe { tomoyo_linux_wl_has_activation() == 1 };
    let ls = unsafe { tomoyo_linux_wl_has_layer_shell() == 1 };
    let kga = crate::linux::portal_hotkeys::kga_service_available();
    let portal = comp != LinuxCompositor::X11 && portal_desktop_installed_or_running();
    let caps = CompositorCapabilities::resolve(comp, act, ls, kga, portal);
    tracing::info!(
        compositor = caps.compositor.as_str(),
        hotkey_backend = caps.hotkey_backend.as_str(),
        kglobalaccel = caps.kglobalaccel,
        global_shortcuts_portal = caps.global_shortcuts_portal,
        wlr_layer_shell_v1 = caps.wlr_layer_shell_v1,
        xdg_activation_v1 = caps.xdg_activation_v1,
        "Linux display/compositor capabilities probed"
    );
}

pub(super) fn present_wayland_window(title: &str, desired_pos: Option<(i32, i32)>, pin_sticky: bool) {
    let comp = detect_compositor();
    if matches!(comp, LinuxCompositor::KdeWayland | LinuxCompositor::X11) {
        return;
    }
    if let Ok(ct) = CString::new(title) {
        unsafe { tomoyo_linux_wl_activate_title(ct.as_ptr()); }
    }
    let title_owned = title.to_string();
    match comp {
        LinuxCompositor::Hyprland => {
            let batch = build_hyprland_present_batch(&title_owned, desired_pos, pin_sticky);
            let _ = std::thread::Builder::new().name("tomoyo-hypr-wm".into()).spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(24));
                let _ = Command::new("hyprctl").args(["--batch", &batch]).output();
            });
        }
        LinuxCompositor::Sway => {
            let cmd = build_sway_present_cmd(&title_owned, desired_pos, pin_sticky);
            let _ = std::thread::Builder::new().name("tomoyo-sway-wm".into()).spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(24));
                let _ = Command::new("swaymsg").arg(cmd).output();
            });
        }
        LinuxCompositor::Niri
        | LinuxCompositor::CosmicWayland
        | LinuxCompositor::GnomeWayland
        | LinuxCompositor::WaylandOther
        | LinuxCompositor::KdeWayland
        | LinuxCompositor::X11 => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_kde_gnome_hyprland_sway_niri_cosmic_and_x11() {
        let env = |wl, hypr, sway, niri, cosmic, desk| CompositorEnv {
            wayland_display: wl, hypr_sig: hypr, sway_sock: sway,
            niri_sock: niri, cosmic_sock: cosmic, desktop: desk,
        };
        assert_eq!(detect_compositor_with_env(env(None, None, None, None, None, Some("KDE"))), LinuxCompositor::X11);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), Some("sig"), None, None, None, None)), LinuxCompositor::Hyprland);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), None, Some("/tmp/sway.sock"), None, None, None)), LinuxCompositor::Sway);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), None, None, Some("/tmp/niri.sock"), None, None)), LinuxCompositor::Niri);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), None, None, None, None, Some("niri"))), LinuxCompositor::Niri);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), None, None, None, Some("/tmp/cosmic.sock"), Some("ubuntu:COSMIC"))), LinuxCompositor::CosmicWayland);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), None, None, None, None, Some("COSMIC"))), LinuxCompositor::CosmicWayland);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-1"), None, None, None, None, Some("ubuntu:GNOME"))), LinuxCompositor::GnomeWayland);
        assert_eq!(detect_compositor_with_env(env(Some("wayland-0"), None, None, None, None, Some("KDE"))), LinuxCompositor::KdeWayland);
    }

    #[test]
    fn resolves_compositor_hotkey_and_protocol_capabilities() {
        let kde = CompositorCapabilities::resolve(LinuxCompositor::KdeWayland, true, true, true, true);
        assert_eq!(kde.hotkey_backend, HotkeyBackendKind::KGlobalAccel);
        assert!(kde.xdg_activation_v1 && kde.wlr_layer_shell_v1);
        assert_eq!(CompositorCapabilities::resolve(LinuxCompositor::Niri, true, true, false, true).hotkey_backend, HotkeyBackendKind::GlobalShortcutsPortal);
        assert_eq!(CompositorCapabilities::resolve(LinuxCompositor::CosmicWayland, true, true, false, true).hotkey_backend, HotkeyBackendKind::GlobalShortcutsPortal);
        let gnome = CompositorCapabilities::resolve(LinuxCompositor::GnomeWayland, true, false, false, true);
        assert_eq!(gnome.hotkey_backend, HotkeyBackendKind::GlobalShortcutsPortal);
        assert!(!gnome.wlr_layer_shell_v1);
    }

    #[test]
    fn builds_safe_hyprland_and_sway_present_commands() {
        let hypr = build_hyprland_present_batch("Tomoyo", Some((300, 180)), false);
        assert!(hypr.contains("dispatch setfloating title:^Tomoyo$"));
        assert!(hypr.contains("movewindowpixel exact 300 180,title:^Tomoyo$"));
        let sway = build_sway_present_cmd("Tomoyo Super Panel", None, true);
        assert!(sway.contains("[title=\"^Tomoyo Super Panel$\"]"));
        assert!(sway.contains("floating enable, focus, sticky enable"));
    }
}
