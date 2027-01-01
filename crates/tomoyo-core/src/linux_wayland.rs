//! Shared cross-OS Wayland compositor window-rule builders (Hyprland / Sway).
//!
//! Keeps launcher presentation, Super Panel pinning, and desktop Pin-to-Desktop
//! geometry/sticky rules sanitized and 100% unit-testable across Linux, Windows, and macOS.

/// Strips shell/IPC/regex metacharacters from a window title before embedding it in a selector.
pub fn sanitize_wayland_title_token(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .collect()
}

/// Builds a sanitized `hyprctl --batch` command string to float, focus, position, and optionally pin a window.
pub fn build_hyprland_present_batch(
    title: &str,
    desired_pos: Option<(i32, i32)>,
    pin_sticky: bool,
) -> String {
    let sel = format!("title:^{}$", sanitize_wayland_title_token(title));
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

/// Builds a sanitized `swaymsg` criteria/command string to float, focus, position, and optionally stick a window.
pub fn build_sway_present_cmd(
    title: &str,
    desired_pos: Option<(i32, i32)>,
    pin_sticky: bool,
) -> String {
    let safe = sanitize_wayland_title_token(title);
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

/// Builds a sanitized `hyprctl --batch` command to float, stick, and optionally place/resize a Pin window.
pub fn build_hyprland_pin_batch(title: &str, rect: Option<(i32, i32, i32, i32)>) -> String {
    let sel = format!("title:^{}$", sanitize_wayland_title_token(title));
    let mut parts = vec![
        format!("dispatch setfloating {sel}"),
        format!("dispatch pin {sel}"),
    ];
    if let Some((x, y, w, h)) = rect {
        if w > 0 && h > 0 {
            parts.push(format!("dispatch resizewindowpixel exact {w} {h},{sel}"));
        }
        parts.push(format!("dispatch movewindowpixel exact {x} {y},{sel}"));
    }
    parts.join("; ")
}

/// Builds a sanitized `swaymsg` command to float, stick, strip borders, and optionally place/resize a Pin window.
pub fn build_sway_pin_cmd(title: &str, rect: Option<(i32, i32, i32, i32)>) -> String {
    let safe = sanitize_wayland_title_token(title);
    let mut actions = vec![
        "floating enable".to_string(),
        "sticky enable".to_string(),
        "border none".to_string(),
    ];
    if let Some((x, y, w, h)) = rect {
        if w > 0 && h > 0 {
            actions.push(format!("resize set {w} px {h} px"));
        }
        actions.push(format!("move position {x} px {y} px"));
    }
    format!("[title=\"^{safe}$\"] {}", actions.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_wayland_title_selectors() {
        assert_eq!(
            sanitize_wayland_title_token("Tomoyo; exec \"rm\" (Pin)^$"),
            "Tomoyo exec rm Pin"
        );
    }

    #[test]
    fn builds_present_and_pin_rules_for_hyprland_and_sway() {
        let hypr = build_hyprland_present_batch("Tomoyo", Some((300, 180)), false);
        assert!(hypr.contains("dispatch setfloating title:^Tomoyo$"));
        assert!(hypr.contains("movewindowpixel exact 300 180,title:^Tomoyo$"));

        let sway = build_sway_present_cmd("Tomoyo Super Panel", None, true);
        assert!(sway.contains("[title=\"^Tomoyo Super Panel$\"]"));
        assert!(sway.contains("floating enable, focus, sticky enable"));

        let hypr_pin = build_hyprland_pin_batch("Tomoyo Pin", Some((120, 80, 400, 260)));
        assert!(hypr_pin.contains("dispatch setfloating title:^Tomoyo Pin$"));
        assert!(hypr_pin.contains("dispatch pin title:^Tomoyo Pin$"));
        assert!(hypr_pin.contains("dispatch resizewindowpixel exact 400 260,title:^Tomoyo Pin$"));
        assert!(hypr_pin.contains("dispatch movewindowpixel exact 120 80,title:^Tomoyo Pin$"));

        let sway_pin = build_sway_pin_cmd("Tomoyo Pin", None);
        assert_eq!(
            sway_pin,
            "[title=\"^Tomoyo Pin$\"] floating enable, sticky enable, border none"
        );
        let sway_pin_rect = build_sway_pin_cmd("Tomoyo Pin", Some((50, 60, 320, 180)));
        assert!(sway_pin_rect.contains("resize set 320 px 180 px, move position 50 px 60 px"));
    }
}
