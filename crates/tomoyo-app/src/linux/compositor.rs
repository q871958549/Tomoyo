//! Multi-compositor Wayland presentation (`Hyprland`, `Sway`, `GNOME`, `KDE Plasma`, `X11`).
//!
//! Pairs `xdg_activation_v1` token activation with compositor-native floating/focus/move
//! dispatches when KWin scripting is absent.

use crate::linux::{
    tomoyo_linux_wl_activate_title, tomoyo_linux_wl_has_activation, tomoyo_linux_wl_has_layer_shell,
};
use std::ffi::CString;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxCompositor {
    KdeWayland,
    Hyprland,
    Sway,
    GnomeWayland,
    WaylandOther,
    X11,
}

impl LinuxCompositor {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::KdeWayland => "KDE Plasma Wayland",
            Self::Hyprland => "Hyprland",
            Self::Sway => "Sway",
            Self::GnomeWayland => "GNOME Wayland",
            Self::WaylandOther => "Wayland (wlroots/other)",
            Self::X11 => "X11",
        }
    }
}

pub fn detect_compositor_from_env(
    wayland_display: Option<&str>,
    hypr_sig: Option<&str>,
    sway_sock: Option<&str>,
    desktop: Option<&str>,
) -> LinuxCompositor {
    let has_wl = wayland_display.is_some_and(|s| !s.trim().is_empty());
    if !has_wl {
        return LinuxCompositor::X11;
    }
    if hypr_sig.is_some_and(|s| !s.trim().is_empty()) {
        return LinuxCompositor::Hyprland;
    }
    if sway_sock.is_some_and(|s| !s.trim().is_empty()) {
        return LinuxCompositor::Sway;
    }
    let desk = desktop.unwrap_or_default().to_ascii_lowercase();
    if desk.contains("kde") || desk.contains("plasma") {
        LinuxCompositor::KdeWayland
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
    detect_compositor_from_env(
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok().as_deref(),
        std::env::var("SWAYSOCK").ok().as_deref(),
        std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref(),
    )
}

fn sanitize_title_token(title: &str) -> String {
    title.chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-' || *c == '_').collect()
}

pub fn build_hyprland_present_batch(
    title: &str,
    desired_pos: Option<(i32, i32)>,
    pin_sticky: bool,
) -> String {
    let safe = sanitize_title_token(title);
    let sel = format!("title:^{safe}$");
    let mut parts = vec![
        format!("dispatch setfloating {sel}"),
        format!("dispatch focuswindow {sel}"),
    ];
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

pub fn build_sway_present_cmd(
    title: &str,
    desired_pos: Option<(i32, i32)>,
    pin_sticky: bool,
) -> String {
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
    tracing::info!(
        compositor = comp.as_str(),
        xdg_activation_v1 = act,
        wlr_layer_shell_v1 = ls,
        "Linux display/compositor capabilities probed"
    );
}

pub(super) fn present_wayland_window(
    title: &str,
    desired_pos: Option<(i32, i32)>,
    pin_sticky: bool,
) {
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
        LinuxCompositor::GnomeWayland | LinuxCompositor::WaylandOther
        | LinuxCompositor::KdeWayland | LinuxCompositor::X11 => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_all_supported_linux_compositors() {
        assert_eq!(detect_compositor_from_env(None, None, None, Some("KDE")), LinuxCompositor::X11);
        assert_eq!(detect_compositor_from_env(Some("wayland-1"), Some("abc"), None, Some("Hyprland")), LinuxCompositor::Hyprland);
        assert_eq!(detect_compositor_from_env(Some("wayland-1"), None, Some("/tmp/sway.sock"), Some("sway")), LinuxCompositor::Sway);
        assert_eq!(detect_compositor_from_env(Some("wayland-1"), None, None, Some("ubuntu:GNOME")), LinuxCompositor::GnomeWayland);
        assert_eq!(detect_compositor_from_env(Some("wayland-0"), None, None, Some("KDE")), LinuxCompositor::KdeWayland);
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
