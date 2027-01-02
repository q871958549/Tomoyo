//! Environment, plugin integrity & multi-registry mirror diagnostics (`tomoyo-cli doctor`).

#[path = "doctor_compositor.rs"]
pub(crate) mod doctor_compositor;
#[path = "doctor_wayland_matrix.rs"]
pub(crate) mod doctor_wayland_matrix;

use std::path::Path;
use std::time::Instant;
use tomoyo_core::{TomoyoConfig, CURRENT_VERSION};
use tomoyo_plugin_host::{default_plugin_dirs, PluginHost};

pub(crate) fn cmd_doctor(args: &[String]) -> i32 {
    run_doctor(args)
}

pub(crate) fn run_doctor(args: &[String]) -> i32 {
    println!("=== Tomoyo Ecosystem Doctor (v{CURRENT_VERSION}) ===");
    let repair_assets = args.iter().any(|a| a == "--repair-assets");
    let mut warnings = 0usize;
    let mut failures = 0usize;

    let cfg_path = TomoyoConfig::config_path();
    let cfg = TomoyoConfig::load_or_create();
    println!("[OK]   Config: {} (theme={}, lang={})", cfg_path.display(), cfg.theme, cfg.language);

    let dirs = default_plugin_dirs();
    let existing_dirs: Vec<String> = dirs
        .iter()
        .filter(|d| d.is_dir())
        .map(|d| d.display().to_string())
        .collect();
    println!("[OK]   Plugin dirs ({}): {}", existing_dirs.len(), existing_dirs.join(" | "));

    let host = PluginHost::new(dirs);
    let plugins = host.list_plugins();
    println!("\n--- Installed Plugins ({}) ---", plugins.len());
    for p in &plugins {
        let has_icon = p.icon_path.as_deref().is_some_and(|ip| Path::new(ip).is_file());
        let perm_note = if p.declared_permissions.is_empty() {
            "0 perms".to_string()
        } else {
            format!("{}/{} perms granted", p.granted_permissions.len(), p.declared_permissions.len())
        };
        if !has_icon {
            warnings += 1;
            println!("  [WARN] {:<28} v{} [{}] ({perm_note}) · missing dedicated icon", p.id, p.version, p.runtime_badge);
        } else {
            println!("  [OK]   {:<28} v{} [{}] ({perm_note})", p.id, p.version, p.runtime_badge);
        }
    }
    host.shutdown_all();

    let sources: Vec<String> = if cfg.plugin_registries.is_empty() {
        vec!["registry/index.json".into()]
    } else {
        cfg.plugin_registries.clone()
    };
    println!("\n--- Registry Mirrors ({}) ---", sources.len());
    for src in &sources {
        let started = Instant::now();
        if src.starts_with("http://") || src.starts_with("https://") {
            match tomoyo_core::http::http_head_redirect(src, 4000) {
                Ok(r) if r.status_code < 400 => {
                    println!("  [OK]   {src} -> HTTP {} ({} ms)", r.status_code, started.elapsed().as_millis());
                }
                Ok(r) => {
                    warnings += 1;
                    println!("  [WARN] {src} -> HTTP {} ({} ms)", r.status_code, started.elapsed().as_millis());
                }
                Err(e) => {
                    warnings += 1;
                    println!("  [WARN] {src} -> unreachable ({e})");
                }
            }
        } else {
            let ok = Path::new(src).is_file()
                || tomoyo_core::data_dir().join(src).is_file()
                || std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(src))).is_some_and(|p| p.is_file());
            if ok {
                println!("  [OK]   {src} (local index ready, {} ms)", started.elapsed().as_millis());
            } else {
                failures += 1;
                println!("  [FAIL] {src} (local index file not found)");
            }
        }
    }

    doctor_compositor::probe_desktop_environment(&mut warnings);
    crate::doctor_assets::probe_plaintext_asset_schemas(&mut warnings, repair_assets);
    probe_local_governance(&mut warnings);

    println!("\nSummary: {} plugin(s), {} warning(s), {} failure(s).", plugins.len(), warnings, failures);
    if failures > 0 { 1 } else { 0 }
}

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|ent| {
            let p = ent.path();
            if p.is_dir() {
                dir_bytes(&p)
            } else {
                ent.metadata().map(|m| m.len()).unwrap_or(0)
            }
        })
        .sum()
}

fn probe_local_governance(warnings: &mut usize) {
    println!("\n--- Local Governance & Storage Hygiene ---");
    let data = tomoyo_core::data_dir();
    let img_mb = dir_bytes(&data.join("clipboard-images")) as f64 / (1024.0 * 1024.0);
    let logs_kb = dir_bytes(&data.join("logs")) as f64 / 1024.0;
    if img_mb > 64.0 {
        *warnings += 1;
        println!("  [WARN] clipboard-images: {img_mb:.2} MB (exceeds 64 MB budget)");
    } else {
        println!("  [OK]   clipboard-images: {img_mb:.2} MB (<= 64 MB budget) · logs: {logs_kb:.1} KB");
    }
    if Path::new(".githooks").is_dir() {
        let out = std::process::Command::new("git")
            .args(["config", "--get", "core.hooksPath"])
            .output();
        match out {
            Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == ".githooks" => {
                println!("  [OK]   Git anti-bloat hooks active (core.hooksPath=.githooks)");
            }
            _ => {
                *warnings += 1;
                println!("  [WARN] Git hooks inactive — run `node scripts/setup-governance.mjs --install-timer`");
            }
        }
        if let Ok(eol) = std::process::Command::new("git").args(["ls-files", "--eol"]).output()
            && eol.status.success()
        {
            let drift = String::from_utf8_lossy(&eol.stdout)
                .lines()
                .filter(|l| l.contains("attr/text eol=lf"))
                .filter(|l| l.contains("i/crlf") || l.contains("i/mixed") || l.contains("w/crlf") || l.contains("w/mixed"))
                .count();
            if drift > 0 {
                *warnings += 1;
                println!("  [WARN] {drift} eol=lf file(s) have CRLF/mixed EOL drift — run `node scripts/setup-governance.mjs --fix-eol`");
            } else {
                println!("  [OK]   Cross-OS EOL hygiene clean (0 CRLF/mixed drift on eol=lf files)");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::doctor_compositor::*;

    #[test]
    fn diagnoses_compositors_portals_ocr_headless_ci_and_mixed_dpi_scale_env() {
        // 1. Headless CI passes deterministically with zero warnings on session/portals/pipewire.
        let headless = DesktopHealthInput {
            tesseract_langs: Some(vec!["eng".into()]),
            ..Default::default()
        };
        let lines = evaluate_desktop_health(&headless);
        assert!(lines.iter().all(|l| l.level != DiagLevel::Warn));
        assert!(lines[0].message.contains("Headless / CI"));

        // 2. Niri & COSMIC Wayland classification + missing portal/PipeWire remediation.
        let niri_inp = DesktopHealthInput {
            wayland_display: Some("wayland-1".into()),
            wayland_socket_ok: true,
            niri_sock: Some("/run/user/1000/niri.sock".into()),
            gdk_scale: Some("2".into()),
            ..Default::default()
        };
        assert_eq!(
            classify_session_and_compositor(&niri_inp),
            (SessionKind::Wayland, DetectedCompositor::Niri)
        );
        let niri_lines = evaluate_desktop_health(&niri_inp);
        assert!(niri_lines.iter().any(|l| {
            l.level == DiagLevel::Warn
                && l.message.contains("Portals incomplete")
                && l.remediation.as_deref().is_some_and(|r| r.contains("xdg-desktop-portal"))
        }));
        assert!(niri_lines.iter().any(|l| l.level == DiagLevel::Warn && l.message.contains("PipeWire")));
        assert!(niri_lines.iter().any(|l| l.level == DiagLevel::Warn && l.message.contains("neither `tesseract`")));
        assert!(niri_lines.iter().any(|l| {
            l.level == DiagLevel::Warn
                && l.message.contains("global scale override active on Wayland")
                && l.remediation.as_deref().is_some_and(|r| r.contains("Unset GDK_SCALE"))
        }));

        // 3. COSMIC healthy session with portals, PipeWire, and PP-OCRv4 + Tesseract.
        let cosmic_ok = DesktopHealthInput {
            wayland_display: Some("wayland-0".into()),
            wayland_socket_ok: true,
            cosmic_sock: Some("/run/user/1000/cosmic.sock".into()),
            portals: PortalProbe {
                bus_available: true,
                portal_daemon_owned: true,
                kglobalaccel_owned: false,
                screenshot_ver: Some("v2".into()),
                screencast_ver: Some("v5".into()),
                global_shortcuts_ver: Some("v1".into()),
            },
            pipewire_socket: Some("/run/user/1000/pipewire-0".into()),
            onnxruntime_path: Some("/usr/lib/libonnxruntime.so".into()),
            ppocr_models_ready: true,
            tesseract_langs: Some(vec!["eng".into(), "chi_sim".into()]),
            ..Default::default()
        };
        assert_eq!(
            classify_session_and_compositor(&cosmic_ok),
            (SessionKind::Wayland, DetectedCompositor::Cosmic)
        );
        let cosmic_lines = evaluate_desktop_health(&cosmic_ok);
        assert!(cosmic_lines.iter().all(|l| l.level != DiagLevel::Warn));
        assert!(cosmic_lines[0].message.contains("COSMIC"));

        // 4. Fractional GDK_SCALE & valid X11 mixed-DPI pairing.
        assert_eq!(evaluate_scale_env(SessionKind::X11, Some("1.5"), None, None).level, DiagLevel::Warn);
        assert_eq!(evaluate_scale_env(SessionKind::X11, Some("2"), Some("1.5"), None).level, DiagLevel::Warn);
        assert_eq!(evaluate_scale_env(SessionKind::X11, Some("2"), Some("0.75"), None).level, DiagLevel::Ok);
    }
}
