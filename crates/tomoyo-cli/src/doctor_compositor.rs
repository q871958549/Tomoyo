//! Multi-compositor, XDG Desktop Portal, PipeWire, OCR & Mixed-DPI diagnostics (`tomoyo-cli doctor`).

#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiagLevel {
    Ok,
    Warn,
    Info,
}

#[cfg(target_os = "linux")]
impl DiagLevel {
    pub(crate) fn tag(self) -> &'static str {
        match self {
            Self::Ok => "[OK]  ",
            Self::Warn => "[WARN]",
            Self::Info => "[INFO]",
        }
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiagLine {
    pub level: DiagLevel,
    pub message: String,
    pub remediation: Option<String>,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SessionKind {
    Wayland,
    X11,
    Headless,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DetectedCompositor {
    KdePlasma,
    Gnome,
    Hyprland,
    Sway,
    Niri,
    Cosmic,
    Weston,
    WaylandGeneric,
    X11Desktop,
    Headless,
}

#[cfg(any(target_os = "linux", test))]
impl DetectedCompositor {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::KdePlasma => "KDE Plasma",
            Self::Gnome => "GNOME",
            Self::Hyprland => "Hyprland",
            Self::Sway => "Sway",
            Self::Niri => "Niri",
            Self::Cosmic => "COSMIC",
            Self::Weston => "Weston",
            Self::WaylandGeneric => "Wayland (wlroots/generic)",
            Self::X11Desktop => "X11 Window Manager",
            Self::Headless => "Headless / CI",
        }
    }

    pub(crate) fn portal_pkg_hint(self) -> &'static str {
        match self {
            Self::KdePlasma => "xdg-desktop-portal-kde",
            Self::Gnome => "xdg-desktop-portal-gnome",
            Self::Hyprland => "xdg-desktop-portal-hyprland",
            Self::Cosmic => "xdg-desktop-portal-cosmic",
            Self::Sway | Self::Niri | Self::Weston | Self::WaylandGeneric => "xdg-desktop-portal-wlr or xdg-desktop-portal-gtk",
            Self::X11Desktop | Self::Headless => "xdg-desktop-portal-gtk",
        }
    }
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Default, Clone)]
pub(crate) struct PortalProbe {
    pub bus_available: bool,
    pub portal_daemon_owned: bool,
    pub kglobalaccel_owned: bool,
    pub screenshot_ver: Option<String>,
    pub screencast_ver: Option<String>,
    pub global_shortcuts_ver: Option<String>,
}

#[cfg(any(target_os = "linux", test))]
#[derive(Debug, Default, Clone)]
pub(crate) struct DesktopHealthInput {
    pub wayland_display: Option<String>,
    pub wayland_socket_ok: bool,
    pub x11_display: Option<String>,
    pub xdg_session_type: Option<String>,
    pub xdg_current_desktop: Option<String>,
    pub hypr_sig: Option<String>,
    pub sway_sock: Option<String>,
    pub niri_sock: Option<String>,
    pub cosmic_sock: Option<String>,
    pub portals: PortalProbe,
    pub pipewire_socket: Option<String>,
    pub tesseract_langs: Option<Vec<String>>,
    pub onnxruntime_path: Option<String>,
    pub ppocr_models_ready: bool,
    pub gdk_scale: Option<String>,
    pub gdk_dpi_scale: Option<String>,
    pub qt_scale_factor: Option<String>,
    pub helper_bins: Vec<String>,
}

#[cfg(any(target_os = "linux", test))]
fn has_val(v: &Option<String>) -> bool {
    v.as_deref().is_some_and(|s| !s.trim().is_empty())
}

#[cfg(any(target_os = "linux", test))]
fn fmt_ver(v: &Option<String>) -> &str {
    v.as_deref().unwrap_or("inactive")
}

#[cfg(any(target_os = "linux", test))]
fn diag(level: DiagLevel, message: impl Into<String>, remediation: Option<String>) -> DiagLine {
    DiagLine { level, message: message.into(), remediation }
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn classify_session_and_compositor(inp: &DesktopHealthInput) -> (SessionKind, DetectedCompositor) {
    let is_wl = has_val(&inp.wayland_display)
        || inp.xdg_session_type.as_deref().is_some_and(|s| s.trim().eq_ignore_ascii_case("wayland") && inp.wayland_socket_ok);
    let is_x11 = !is_wl
        && (has_val(&inp.x11_display) || inp.xdg_session_type.as_deref().is_some_and(|s| s.trim().eq_ignore_ascii_case("x11")));
    if !is_wl && !is_x11 { return (SessionKind::Headless, DetectedCompositor::Headless); }
    if is_x11 { return (SessionKind::X11, DetectedCompositor::X11Desktop); }
    let desk = inp.xdg_current_desktop.as_deref().unwrap_or_default().to_ascii_lowercase();
    let comp = if has_val(&inp.hypr_sig) || desk.contains("hyprland") { DetectedCompositor::Hyprland }
        else if has_val(&inp.sway_sock) || desk.contains("sway") { DetectedCompositor::Sway }
        else if has_val(&inp.niri_sock) || desk.contains("niri") { DetectedCompositor::Niri }
        else if has_val(&inp.cosmic_sock) || desk.contains("cosmic") { DetectedCompositor::Cosmic }
        else if desk.contains("kde") || desk.contains("plasma") { DetectedCompositor::KdePlasma }
        else if desk.contains("gnome") || desk.contains("ubuntu") { DetectedCompositor::Gnome }
        else if desk.contains("weston") || inp.wayland_display.as_deref().is_some_and(|w| w.contains("tomoyo-wl") || w.contains("weston")) { DetectedCompositor::Weston }
        else { DetectedCompositor::WaylandGeneric };
    (SessionKind::Wayland, comp)
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn evaluate_scale_env(
    session: SessionKind,
    gdk_scale: Option<&str>,
    gdk_dpi_scale: Option<&str>,
    qt_scale: Option<&str>,
) -> DiagLine {
    let gs = gdk_scale.map(str::trim).filter(|s| !s.is_empty());
    let gds = gdk_dpi_scale.map(str::trim).filter(|s| !s.is_empty());
    let qts = qt_scale.map(str::trim).filter(|s| !s.is_empty());
    if gs.is_none() && gds.is_none() && qts.is_none() {
        return diag(DiagLevel::Ok, "Mixed-DPI scale env: native per-monitor auto-scale (GDK_SCALE / GDK_DPI_SCALE / QT_SCALE_FACTOR unset)", None);
    }
    let summary = format!("GDK_SCALE={} · GDK_DPI_SCALE={} · QT_SCALE_FACTOR={}", gs.unwrap_or("-"), gds.unwrap_or("-"), qts.unwrap_or("-"));
    let warn = |msg: String, fix: &str| diag(DiagLevel::Warn, msg, Some(fix.into()));
    if let Some(raw) = gs {
        match raw.parse::<f64>() {
            Ok(v) if v > 0.0 && (v - v.round()).abs() > 1e-6 => {
                return warn(format!("Mixed-DPI scale env ({summary}): fractional GDK_SCALE is truncated by GTK3"), "Unset GDK_SCALE on Wayland, or pair integer GDK_SCALE=2 with GDK_DPI_SCALE=0.75 on X11");
            }
            Ok(v) if v > 0.0 => {}
            _ => return warn(format!("Mixed-DPI scale env ({summary}): invalid GDK_SCALE value"), "Unset GDK_SCALE or set a positive integer (1 or 2)"),
        }
    }
    for (name, opt) in [("GDK_DPI_SCALE", gds), ("QT_SCALE_FACTOR", qts)] {
        if let Some(raw) = opt && !raw.parse::<f64>().is_ok_and(|v| v.is_finite() && v > 0.0) {
            return warn(format!("Mixed-DPI scale env ({summary}): invalid {name} value"), &format!("Unset {name} or assign a positive numeric factor"));
        }
    }
    if session == SessionKind::Wayland && (gs.is_some_and(|v| v != "1") || qts.is_some_and(|v| v != "1")) {
        return warn(format!("Mixed-DPI scale env ({summary}): global scale override active on Wayland"), "Unset GDK_SCALE and QT_SCALE_FACTOR on Wayland to avoid double-scaling across mixed-DPI monitors");
    }
    if let (Some(g1), Some(g2)) = (gs.and_then(|s| s.parse::<f64>().ok()), gds.and_then(|s| s.parse::<f64>().ok()))
        && g1 > 1.0 && g2 > 1.05
    {
        return warn(format!("Mixed-DPI scale env ({summary}): GDK_SCALE and GDK_DPI_SCALE both > 1 multiply to {:.2}x", g1 * g2), "For 1.5x on X11 use GDK_SCALE=2 with GDK_DPI_SCALE=0.75 (or unset GDK_DPI_SCALE)");
    }
    diag(DiagLevel::Ok, format!("Mixed-DPI scale env: {summary}"), None)
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn evaluate_desktop_health(inp: &DesktopHealthInput) -> Vec<DiagLine> {
    let (session, comp) = classify_session_and_compositor(inp);
    let mut out = Vec::with_capacity(6);
    match session {
        SessionKind::Headless => out.push(diag(DiagLevel::Info, "Session: Headless / CI (no WAYLAND_DISPLAY or DISPLAY; graphical display checks skipped)", None)),
        SessionKind::X11 => out.push(diag(DiagLevel::Ok, format!("Session: X11 (DISPLAY={}) · Compositor: {}", inp.x11_display.as_deref().unwrap_or(":0"), inp.xdg_current_desktop.as_deref().filter(|s| !s.is_empty()).unwrap_or("X11")), None)),
        SessionKind::Wayland => {
            let wl_name = inp.wayland_display.as_deref().unwrap_or("wayland-0");
            let xwl = if has_val(&inp.x11_display) { "XWayland=active" } else { "pure-Wayland" };
            if inp.wayland_socket_ok {
                out.push(diag(DiagLevel::Ok, format!("Session: Wayland (WAYLAND_DISPLAY={wl_name}, {xwl}) · Compositor: {}", comp.label()), None));
            } else {
                out.push(diag(DiagLevel::Warn, format!("Session: WAYLAND_DISPLAY={wl_name} set ({}) but socket missing in XDG_RUNTIME_DIR", comp.label()), Some("Verify XDG_RUNTIME_DIR permissions (0700) and active Wayland compositor socket".into())));
            }
        }
    }

    if session == SessionKind::Wayland {
        let p = &inp.portals;
        let isolated = !p.portal_daemon_owned && (comp == DetectedCompositor::Weston || inp.wayland_display.as_deref().is_some_and(|w| w.starts_with("tomoyo-wl")));
        if isolated {
            out.push(diag(DiagLevel::Info, format!("XDG Desktop Portals: isolated headless Wayland session (bus={})", p.bus_available), None));
        } else if p.screenshot_ver.is_some() && p.screencast_ver.is_some() && (p.kglobalaccel_owned || p.global_shortcuts_ver.is_some()) {
            let hk = if p.kglobalaccel_owned { format!("KGlobalAccel + GlobalShortcuts({})", fmt_ver(&p.global_shortcuts_ver)) } else { format!("GlobalShortcuts({})", fmt_ver(&p.global_shortcuts_ver)) };
            out.push(diag(DiagLevel::Ok, format!("Wayland Portals: Screenshot={} · ScreenCast={} · Hotkeys={hk}", fmt_ver(&p.screenshot_ver), fmt_ver(&p.screencast_ver)), None));
        } else {
            let bus_note = if p.bus_available { "" } else { " (D-Bus session inactive)" };
            out.push(diag(DiagLevel::Warn, format!("Wayland Portals incomplete{bus_note}: Screenshot={} · ScreenCast={} · GlobalShortcuts={} · KGlobalAccel={}", fmt_ver(&p.screenshot_ver), fmt_ver(&p.screencast_ver), fmt_ver(&p.global_shortcuts_ver), if p.kglobalaccel_owned { "ready" } else { "inactive" }), Some(format!("Install `xdg-desktop-portal` + `{}` and run `systemctl --user restart xdg-desktop-portal`", comp.portal_pkg_hint()))));
        }
        if let Some(pw) = &inp.pipewire_socket {
            out.push(diag(DiagLevel::Ok, format!("PipeWire runtime socket: {pw}"), None));
        } else if isolated {
            out.push(diag(DiagLevel::Info, "PipeWire runtime socket: skipped in isolated headless Wayland session", None));
        } else {
            out.push(diag(DiagLevel::Warn, "PipeWire runtime socket not found in XDG_RUNTIME_DIR (needed for Wayland ScreenCast scroll/record)", Some("Enable PipeWire user socket: `systemctl --user enable --now pipewire.socket`".into())));
        }
    }

    let langs_lbl = |l: &[String]| if l.is_empty() { "0 language packs".into() } else { l.join(",") };
    match (&inp.onnxruntime_path, &inp.tesseract_langs) {
        (Some(ort), Some(langs)) => out.push(diag(DiagLevel::Ok, format!("OCR engines: PP-OCRv4 ({ort}, models={}) + Tesseract ({})", if inp.ppocr_models_ready { "ready" } else { "on-demand" }, langs_lbl(langs)), None)),
        (Some(ort), None) => out.push(diag(DiagLevel::Ok, format!("OCR engines: PP-OCRv4 ({ort}, models={}) · Tesseract not installed", if inp.ppocr_models_ready { "ready" } else { "run `ocr setup`" }), None)),
        (None, Some(langs)) => out.push(diag(if langs.is_empty() { DiagLevel::Warn } else { DiagLevel::Ok }, format!("OCR engines: Tesseract ({}) · libonnxruntime.so optional (PP-OCRv4)", langs_lbl(langs)), langs.is_empty().then(|| "Install `tesseract-ocr-eng` / `tesseract-data-chi_sim` or run `ocr setup` inside Tomoyo".into()))),
        (None, None) => out.push(diag(DiagLevel::Warn, "OCR engines: neither `tesseract` nor `libonnxruntime.so` detected", Some("Run `ocr setup` in Tomoyo to download offline PP-OCRv4, or install `tesseract-ocr`".into()))),
    }

    out.push(evaluate_scale_env(session, inp.gdk_scale.as_deref(), inp.gdk_dpi_scale.as_deref(), inp.qt_scale_factor.as_deref()));
    if session != SessionKind::Headless {
        out.push(diag(DiagLevel::Info, format!("Compositor CLI helpers: {}", if inp.helper_bins.is_empty() { "builtin GTK/GDK/Portal only".into() } else { inp.helper_bins.join(", ") }), None));
    }
    out
}

fn find_in_path(bin: &str) -> bool {
    let exe = if cfg!(windows) && !bin.ends_with(".exe") { format!("{bin}.exe") } else { bin.to_string() };
    std::env::var_os("PATH").map(|p| std::env::split_paths(&p).any(|d| d.join(&exe).is_file())).unwrap_or(false)
}

fn probe_tesseract_langs() -> Option<Vec<String>> {
    if !find_in_path("tesseract") { return None; }
    let Ok(out) = std::process::Command::new("tesseract").arg("--list-langs").output() else { return Some(Vec::new()); };
    Some(String::from_utf8_lossy(&out.stdout).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("List of available") && *l != "osd").take(6).map(ToString::to_string).collect())
}

fn probe_onnxruntime() -> (Option<String>, bool) {
    let dir = tomoyo_core::data_dir().join("models").join("ocr");
    let ready = dir.join("ch_PP-OCRv4_det_mobile.onnx").is_file() && dir.join("ch_PP-OCRv4_rec_mobile.onnx").is_file();
    let candidates: Vec<PathBuf> = if cfg!(windows) {
        vec![dir.join("onnxruntime.dll")]
    } else {
        ["/usr/lib/libonnxruntime.so", "/usr/lib64/libonnxruntime.so", "/usr/lib/x86_64-linux-gnu/libonnxruntime.so", "/usr/lib/aarch64-linux-gnu/libonnxruntime.so", "/usr/local/lib/libonnxruntime.so"]
            .into_iter().map(PathBuf::from).chain(std::iter::once(dir.join("libonnxruntime.so"))).collect()
    };
    (candidates.into_iter().find(|p| p.is_file()).map(|p| p.display().to_string()), ready)
}

#[cfg(target_os = "linux")]
fn gdbus_call(dest: &str, path: &str, method: &str, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("gdbus");
    cmd.args(["call", "--session", "--timeout", "1", "--dest", dest, "--object-path", path, "--method", method]).args(args);
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn gdbus_portal_version(iface: &str) -> Option<String> {
    let raw = gdbus_call("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.DBus.Properties.Get", &[iface, "version"])?;
    raw.split_whitespace().rev().find_map(|tok| {
        let d = tok.trim_matches(|c: char| !c.is_ascii_digit());
        (!d.is_empty()).then(|| format!("v{d}"))
    })
}

pub(crate) fn probe_desktop_environment(warnings: &mut usize) {
    println!("\n--- Desktop, Wayland Portal & Mixed-DPI Health ---");
    let (onnxruntime_path, ppocr_models_ready) = probe_onnxruntime();
    let tesseract_langs = probe_tesseract_langs();

    #[cfg(not(target_os = "linux"))]
    {
        match (&onnxruntime_path, &tesseract_langs) {
            (Some(ort), _) => println!("  [OK]   OCR runtime: {ort} (PP-OCRv4 models_ready={ppocr_models_ready})"),
            (None, Some(langs)) => println!("  [OK]   OCR runtime: tesseract ({})", langs.join(",")),
            (None, None) => println!("  [INFO] Offline PP-OCRv4 runtime not downloaded yet (run `ocr setup` inside Tomoyo)"),
        }
        let _ = warnings;
    }

    #[cfg(target_os = "linux")]
    {
        let rt_dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|s| !s.trim().is_empty());
        let wl_disp = std::env::var("WAYLAND_DISPLAY").ok().filter(|s| !s.trim().is_empty());
        let wayland_socket_ok = match (&wl_disp, &rt_dir) {
            (Some(w), _) if Path::new(w).is_absolute() => std::fs::metadata(w).is_ok(),
            (Some(w), Some(rt)) => std::fs::metadata(Path::new(rt).join(w)).is_ok(),
            _ => false,
        };
        let bus_available = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty())
            || rt_dir.as_deref().is_some_and(|rt| std::fs::metadata(Path::new(rt).join("bus")).is_ok());
        let mut portals = PortalProbe { bus_available, ..Default::default() };
        if bus_available && find_in_path("gdbus") {
            let owns = |n: &str| gdbus_call("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus.NameHasOwner", &[n]).is_some_and(|s| s.contains("true"));
            portals.kglobalaccel_owned = owns("org.kde.kglobalaccel");
            portals.portal_daemon_owned = owns("org.freedesktop.portal.Desktop");
            if portals.portal_daemon_owned {
                portals.screenshot_ver = gdbus_portal_version("org.freedesktop.portal.Screenshot");
                portals.screencast_ver = gdbus_portal_version("org.freedesktop.portal.ScreenCast");
                portals.global_shortcuts_ver = gdbus_portal_version("org.freedesktop.portal.GlobalShortcuts");
            }
        }
        let pipewire_socket = std::env::var("PIPEWIRE_REMOTE").ok().filter(|s| !s.trim().is_empty())
            .map(|rem| if Path::new(&rem).is_absolute() { PathBuf::from(rem) } else { PathBuf::from(rt_dir.as_deref().unwrap_or("/tmp")).join(rem) })
            .filter(|p| std::fs::metadata(p).is_ok())
            .or_else(|| Some(Path::new(rt_dir.as_deref()?).join("pipewire-0")).filter(|p| std::fs::metadata(p).is_ok()))
            .map(|p| p.display().to_string());
        let helper_bins: Vec<String> = ["wl-copy", "wl-paste", "hyprctl", "swaymsg", "niri", "kdotool", "wtype", "ydotool", "xclip"].into_iter().filter(|b| find_in_path(b)).map(ToString::to_string).collect();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok().filter(|s| !s.trim().is_empty()).or_else(|| std::env::var("XDG_SESSION_DESKTOP").ok());
        let inp = DesktopHealthInput {
            wayland_display: wl_disp, wayland_socket_ok,
            x11_display: std::env::var("DISPLAY").ok().filter(|s| !s.trim().is_empty()),
            xdg_session_type: std::env::var("XDG_SESSION_TYPE").ok(),
            xdg_current_desktop: desktop,
            hypr_sig: std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok(),
            sway_sock: std::env::var("SWAYSOCK").ok(),
            niri_sock: std::env::var("NIRI_SOCKET").ok(),
            cosmic_sock: std::env::var("COSMIC_SESSION_SOCK").ok(),
            portals, pipewire_socket, tesseract_langs, onnxruntime_path, ppocr_models_ready,
            gdk_scale: std::env::var("GDK_SCALE").ok(),
            gdk_dpi_scale: std::env::var("GDK_DPI_SCALE").ok(),
            qt_scale_factor: std::env::var("QT_SCALE_FACTOR").ok(),
            helper_bins,
        };
        for line in evaluate_desktop_health(&inp) {
            if line.level == DiagLevel::Warn { *warnings += 1; }
            println!("  {} {}", line.level.tag(), line.message);
            if let Some(fix) = line.remediation { println!("         -> Fix: {fix}"); }
        }
        let ydotool_sock = std::env::var_os("YDOTOOL_SOCKET").is_some_and(|p| std::fs::metadata(p).is_ok())
            || rt_dir.as_deref().is_some_and(|rt| std::fs::metadata(Path::new(rt).join(".ydotool_socket")).is_ok())
            || std::fs::metadata("/tmp/.ydotool_socket").is_ok();
        let evdev_readable = std::fs::read_dir("/dev/input").ok().into_iter().flatten().flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("event") && std::fs::File::open(e.path()).is_ok());
        let matrix = super::doctor_wayland_matrix::evaluate_wayland_matrix(
            inp.wayland_display.is_some(), inp.xdg_current_desktop.as_deref(),
            inp.hypr_sig.as_deref().is_some_and(|s| !s.trim().is_empty()), inp.sway_sock.as_deref().is_some_and(|s| !s.trim().is_empty()),
            &inp.helper_bins, ydotool_sock, evdev_readable,
        );
        for (ok, msg) in matrix { println!("  {} {msg}", if ok { "[OK]  " } else { "[INFO]" }); }
    }
}
