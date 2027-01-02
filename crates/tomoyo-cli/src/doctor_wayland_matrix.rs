//! Wayland compositor window-rule & input-assist readiness matrix for `tomoyo-cli doctor`.
//!
//! Emits only `[OK]` and `[INFO]` diagnostics so headless CI compositors (e.g. Weston)
//! report zero false warnings while giving desktop users actionable capability hints.

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn evaluate_wayland_matrix(
    wayland_active: bool,
    desktop: Option<&str>,
    hypr: bool,
    sway: bool,
    helper_bins: &[String],
    ydotool_sock: bool,
    evdev_readable: bool,
) -> Vec<(bool, String)> {
    let has = |name: &str| helper_bins.iter().any(|b| b == name);
    let desk = desktop.unwrap_or("").to_ascii_lowercase();
    let mut out = Vec::new();

    if !wayland_active {
        out.push((true, "Window/Pin rules: X11 native geometry & EWMH (_NET_WM_STATE_ABOVE)".into()));
        out.push((
            has("xclip"),
            if has("xclip") {
                "Input-assist clipboard/inject: xclip + XTest ready".into()
            } else {
                "Input-assist clipboard/inject: xclip not found (install xclip for snippet expansion)".into()
            },
        ));
        return out;
    }

    let wm_line = if hypr {
        (
            has("hyprctl"),
            if has("hyprctl") {
                "Wayland window/pin rules: hyprctl --batch floating + pin + geometry ready".into()
            } else {
                "Wayland window/pin rules: Hyprland detected; install hyprctl for exact Pin geometry".into()
            },
        )
    } else if sway {
        (
            has("swaymsg"),
            if has("swaymsg") {
                "Wayland window/pin rules: swaymsg floating + sticky + border none ready".into()
            } else {
                "Wayland window/pin rules: Sway detected; install swaymsg for sticky Pin rules".into()
            },
        )
    } else if desk.contains("kde") || desk.contains("plasma") {
        (
            true,
            "Wayland window/pin rules: KDE KWin JS bridge (keepAbove/skipTaskbar for Tomoyo & Pin)".into(),
        )
    } else {
        let label = desktop.filter(|s| !s.trim().is_empty()).unwrap_or("Wayland");
        (
            false,
            format!("Wayland window/pin rules: {label} uses xdg_activation_v1 / floating hints"),
        )
    };
    out.push(wm_line);

    let clip_ok = has("wl-copy") && has("wl-paste");
    let inject_line = if has("wtype") {
        (true, "Input-assist Wayland inject: wtype native virtual-keyboard ready".into())
    } else if has("ydotool") && ydotool_sock {
        (true, "Input-assist Wayland inject: ydotool daemon socket ready".into())
    } else if has("ydotool") {
        (
            false,
            "Input-assist Wayland inject: ydotool installed but socket offline (falls back to XWayland XTest)".into(),
        )
    } else {
        (
            false,
            "Input-assist Wayland inject: XWayland XTest fallback (install wtype or ydotool for pure Wayland)".into(),
        )
    };
    out.push((
        clip_ok,
        if clip_ok {
            "Input-assist Wayland clipboard: wl-copy + wl-paste ready".into()
        } else {
            "Input-assist Wayland clipboard: wl-clipboard missing (falls back to xclip)".into()
        },
    ));
    out.push(inject_line);
    let pure_wl = evdev_readable && (has("wtype") || (has("ydotool") && ydotool_sock));
    out.push((
        pure_wl,
        if pure_wl {
            "Pure-Wayland X11-free input-assist: /dev/input/event* + native inject ready".into()
        } else if evdev_readable {
            "Pure-Wayland X11-free input-assist: evdev readable (install wtype or start ydotool for X11-free expand)".into()
        } else {
            "Pure-Wayland X11-free input-assist: /dev/input/event* not readable (add user to input group or use XWayland)".into()
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_expected_wayland_backends_without_warnings() {
        let kde = evaluate_wayland_matrix(
            true,
            Some("KDE"),
            false,
            false,
            &["wl-copy".into(), "wl-paste".into(), "wtype".into()],
            false,
            true,
        );
        assert_eq!(kde.len(), 4);
        assert!(kde.iter().all(|(ok, _)| *ok));
        assert!(kde[0].1.contains("KWin JS bridge"));
        assert!(kde[2].1.contains("wtype"));
        assert!(kde[3].1.contains("X11-free"));

        let weston = evaluate_wayland_matrix(true, Some("Weston"), false, false, &[], false, false);
        assert_eq!(weston.len(), 4);
        assert!(weston[0].1.contains("xdg_activation_v1"));
        assert!(weston[2].1.contains("XWayland XTest"));
    }
}
