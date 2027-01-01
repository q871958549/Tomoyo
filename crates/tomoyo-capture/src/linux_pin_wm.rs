//! Multi-compositor floating, sticky & geometry rules for Linux Pin-to-Desktop windows.

use std::process::Command;
use tomoyo_core::{build_hyprland_pin_batch, build_sway_pin_cmd};

pub fn build_pin_wm_command(
    hypr_sig: Option<&str>,
    sway_sock: Option<&str>,
    rect: Option<(i32, i32, i32, i32)>,
) -> Option<(&'static str, Vec<String>)> {
    if hypr_sig.is_some_and(|s| !s.trim().is_empty()) {
        return Some((
            "hyprctl",
            vec!["--batch".into(), build_hyprland_pin_batch("Tomoyo Pin", rect)],
        ));
    }
    if sway_sock.is_some_and(|s| !s.trim().is_empty()) {
        return Some(("swaymsg", vec![build_sway_pin_cmd("Tomoyo Pin", rect)]));
    }
    None
}

pub fn apply_pin_compositor_rules(rect: Option<(i32, i32, i32, i32)>) {
    let hypr = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();
    let sway = std::env::var("SWAYSOCK").ok();
    let Some((bin, args)) = build_pin_wm_command(hypr.as_deref(), sway.as_deref(), rect) else {
        return;
    };
    let _ = std::thread::Builder::new().name("tomoyo-pin-wm".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        let _ = Command::new(bin).args(&args).output();
    });
}

#[cfg(target_os = "linux")]
pub(crate) fn resolve_auto_pin_pos(sx: i32, sy: i32, size: (i32, i32), mon: (i32, i32, i32, i32)) -> (i32, i32) {
    let ((lw, lh), (mx, my, mw, mh)) = (size, mon);
    if sx <= -30_000 || sy <= -30_000 {
        let count = std::fs::read_dir(tomoyo_core::data_dir().join("pins"))
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().and_then(|x| x.to_str()) == Some("pid"))
            .count() as i32;
        let off = (count % 10) * 28;
        let bx = mx + ((mw - lw).max(0) / 2) + off;
        let by = my + ((mh - lh).max(0) / 2) + off;
        let min_x = mx + 16;
        let max_x = (mx + mw - lw - 16).max(min_x);
        let min_y = my + 16;
        let max_y = (my + mh - lh - 16).max(min_y);
        return (bx.clamp(min_x, max_x), by.clamp(min_y, max_y));
    }
    crate::linux_pin::clamp_pin_pos(sx, sy, size, mon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_hyprland_and_sway_pin_rules() {
        let (hbin, hargs) = build_pin_wm_command(Some("sig"), None, Some((40, 50, 300, 200))).unwrap();
        assert_eq!(hbin, "hyprctl");
        assert!(hargs[1].contains("setfloating") && hargs[1].contains("pin") && hargs[1].contains("movewindowpixel exact 40 50"));

        let (sbin, sargs) = build_pin_wm_command(None, Some("/tmp/sway.sock"), Some((40, 50, 300, 200))).unwrap();
        assert_eq!(sbin, "swaymsg");
        assert!(sargs[0].contains("floating enable") && sargs[0].contains("sticky enable") && sargs[0].contains("resize set 300 px 200 px"));

        assert!(build_pin_wm_command(None, None, None).is_none());
    }
}
