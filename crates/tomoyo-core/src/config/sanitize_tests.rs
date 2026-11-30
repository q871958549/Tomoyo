use super::*;

#[test]
fn sanitizes_adversarial_and_out_of_range_config_inputs() {
    let mut cfg = TomoyoConfig::default();
    cfg.apps.extra_scan_depth = 12_000;
    cfg.apps.extra_dirs = vec![
        r"C:\".into(),
        r"C:\Windows\System32".into(),
        r"\\evil\share".into(),
        r"E:\Tools\..\Windows".into(),
        r"E:\Tools\".into(),
        r"e:\tools".into(),
    ];
    cfg.everything.max_global_results = 99_999;
    cfg.everything.max_dedicated_results = 99_999;
    cfg.clipboard.max_persisted_items = 9_999_999;
    cfg.clipboard.hotkey = "Alt+Space".into();
    cfg.clipboard.excluded_apps = vec![
        "KeePass".into(),
        "keepass.exe".into(),
        "..\\evil.exe".into(),
        "Bitwarden.EXE".into(),
    ];
    cfg.window.width_dip = 99_999;
    cfg.window.custom_height_dip = Some(5);
    cfg.capture.hotkey = "Alt+T".into();
    cfg.capture.pin_opacity = 5;
    cfg.capture.save_dir = r"\\evil\share".into();
    cfg.super_panel.hold_ms = 50;
    cfg.super_panel.trigger_mode = "invalid".into();
    cfg.super_panel.excluded_apps = vec!["Blender".into(), "blender.exe".into(), "..\\bad.exe".into()];
    cfg.update.repo = "https://evil.com/../../etc/passwd".into();
    cfg.web_searches.push(WebSearchEngine {
        keyword: "bad".into(),
        name: "Exploit".into(),
        url: "file:///C:/Windows/System32/cmd.exe?{q}".into(),
    });
    cfg.web_searches.push(WebSearchEngine {
        keyword: "f".into(),
        name: "Reserved Conflict".into(),
        url: "https://example.com/?q={q}".into(),
    });

    let notes = sanitize_config(&mut cfg);
    assert!(!notes.is_empty());
    assert_eq!(cfg.apps.extra_scan_depth, 12);
    assert_eq!(cfg.apps.extra_dirs, vec![r"E:\Tools".to_string()]);
    assert_eq!(cfg.everything.max_global_results, 10);
    assert_eq!(cfg.everything.max_dedicated_results, 50);
    assert_eq!(cfg.clipboard.max_persisted_items, 2000);
    assert_eq!(cfg.clipboard.hotkey, "Alt+V");
    if cfg!(windows) {
        assert_eq!(cfg.clipboard.excluded_apps, vec!["keepass.exe", "bitwarden.exe"]);
    } else {
        assert_eq!(cfg.clipboard.excluded_apps, vec!["keepass", "keepass.exe", "bitwarden.exe"]);
    }
    assert!(validate_scan_dir("/").is_err());
    assert!(validate_scan_dir("/usr/bin").is_err());
    assert_eq!(validate_scan_dir("/home/timmy/Tools/").as_deref(), Ok("/home/timmy/Tools"));
    assert_eq!(cfg.window.width_dip, 1600);
    assert_eq!(cfg.window.custom_height_dip, Some(92));
    assert_eq!(cfg.capture.hotkey, "Alt+S");
    assert_eq!(cfg.capture.pin_opacity, 30);
    assert!(cfg.capture.save_dir.is_empty());
    assert_eq!(cfg.super_panel.hold_ms, 180);
    assert_eq!(cfg.super_panel.trigger_mode, "right_hold");
    if cfg!(windows) {
        assert_eq!(cfg.super_panel.excluded_apps, vec!["blender.exe"]);
    }
    assert_eq!(cfg.update.repo, "q871958549/Tomoyo");
    assert!(!cfg.web_searches.iter().any(|w| w.keyword == "bad" || w.keyword == "f"));
}
