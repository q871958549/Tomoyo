//! Unit tests for startup parsing, filtering, and SystemProvider shortcuts.

use super::shortcuts::{build_system_shortcuts, query_system_shortcuts};
use super::startup_items::filter_startup_entries;
use super::startup_os::{
    decode_startup_approved, encode_startup_approved, enumerate_startup_entries, extract_exe_path,
    parse_linux_desktop_autostart, StartupEntry, StartupSource, StartupStatus,
};
use tomoyo_core::Lang;

#[test]
fn startup_approved_binary_roundtrips_enabled_and_disabled_timestamps() {
    let en = encode_startup_approved(true, 1_760_000_000);
    assert_eq!(decode_startup_approved(&en), StartupStatus::Enabled);
    let dis = encode_startup_approved(false, 1_760_000_000);
    assert_eq!(
        decode_startup_approved(&dis),
        StartupStatus::Disabled { since_utc_secs: Some(1_760_000_000) }
    );
    assert_eq!(decode_startup_approved(&[]), StartupStatus::Enabled);
    assert_eq!(
        decode_startup_approved(&[0x03, 0, 0, 0]),
        StartupStatus::Disabled { since_utc_secs: None }
    );
}

#[test]
fn extracts_exe_paths_and_parses_linux_desktop_entries() {
    assert_eq!(
        extract_exe_path(r#""C:\Program Files\App\foo.exe" --silent"#).as_deref(),
        Some(r"C:\Program Files\App\foo.exe")
    );
    assert_eq!(
        extract_exe_path(r"C:\Tools\Bar\bar.exe /minimized").as_deref(),
        Some(r"C:\Tools\Bar\bar.exe")
    );
    if let Ok(sd) = std::env::var("SystemRoot") {
        let ex = extract_exe_path(r"%SystemRoot%\System32\notepad.exe test.txt").unwrap();
        assert_eq!(ex.to_lowercase(), format!("{}\\system32\\notepad.exe", sd.to_lowercase()));
    }
    let disabled = parse_linux_desktop_autostart(
        "demo.desktop",
        "[Desktop Entry]\nName=Demo App\nExec=/usr/bin/demo --tray\nX-GNOME-Autostart-enabled=false\n",
        StartupSource::LinuxUserAutostart,
        "/home/u/.config/autostart/demo.desktop",
    )
    .unwrap();
    assert_eq!(disabled.name, "Demo App");
    assert!(!disabled.is_enabled());
    assert_eq!(disabled.toggle_key(), "demo.desktop");

    let sys_hidden = parse_linux_desktop_autostart(
        "sys.desktop",
        "[Desktop Entry]\nName=Sys Daemon\nExec=/usr/bin/sysd\nHidden=true\n",
        StartupSource::LinuxSystemAutostart,
        "/etc/xdg/autostart/sys.desktop",
    )
    .unwrap();
    assert!(!sys_hidden.is_enabled());
    assert_eq!(sys_hidden.source.code(), "linux_system");
}

#[test]
fn filters_startup_entries_by_status_source_missing_and_pinyin() {
    let sample = vec![
        StartupEntry {
            name: "WeChat 微信".into(),
            command: r"C:\WeChat\WeChat.exe".into(),
            exe_path: Some(r"C:\WeChat\WeChat.exe".into()),
            exe_exists: true,
            source: StartupSource::HkcuRun,
            status: StartupStatus::Enabled,
            location: StartupSource::HkcuRun.location(),
            is_tomoyo: false,
        },
        StartupEntry {
            name: "OldUpdater".into(),
            command: r"C:\Dead\updater.exe".into(),
            exe_path: Some(r"C:\Dead\updater.exe".into()),
            exe_exists: false,
            source: StartupSource::UserStartupFolder,
            status: StartupStatus::Disabled { since_utc_secs: Some(1_760_000_000) },
            location: r"C:\Users\u\Startup\OldUpdater.lnk".into(),
            is_tomoyo: false,
        },
    ];
    assert_eq!(filter_startup_entries(&sample, "已启用", Lang::Zh).len(), 1);
    assert_eq!(filter_startup_entries(&sample, "已禁用", Lang::Zh).len(), 1);
    assert_eq!(filter_startup_entries(&sample, "缺失", Lang::Zh)[0].0.name, "OldUpdater");
    assert_eq!(filter_startup_entries(&sample, "hkcu wx", Lang::Zh)[0].0.name, "WeChat 微信");
    assert_eq!(filter_startup_entries(&sample, "folder", Lang::Zh)[0].0.name, "OldUpdater");
    let _live = enumerate_startup_entries();
}

#[test]
fn system_shortcuts_rank_startup_entries_first_and_avoid_single_char_alias_noise() {
    let catalog = build_system_shortcuts();
    for q in ["开机启动", "启动项", "qdx", "startup"] {
        let mut hits = query_system_shortcuts("builtin.system", &catalog, q, Lang::Zh);
        hits.sort_by_key(|i| std::cmp::Reverse(i.score));
        assert!(
            hits.iter().any(|i| i.id == "sys:startup_apps")
                && hits.iter().any(|i| i.id == "sys:startup_list")
                && hits.iter().any(|i| i.id == "sys:startup_folder")
                && hits.iter().any(|i| i.id == "sys:tomoyo_autostart"),
            "query `{q}` missing startup results: {:?}",
            hits.iter().map(|i| &i.id).collect::<Vec<_>>()
        );
        assert_eq!(hits[0].id, "sys:startup_apps", "query `{q}` top hit mismatch");
    }
    let mut folder_hits = query_system_shortcuts("builtin.system", &catalog, "shell:startup", Lang::Zh);
    folder_hits.sort_by_key(|i| std::cmp::Reverse(i.score));
    assert_eq!(folder_hits.first().map(|i| i.id.as_str()), Some("sys:startup_folder"));

    if !cfg!(target_os = "linux") {
        let win_checks = [
            ("环境变量", "sys:env_vars"),
            ("hjbl", "sys:env_vars"),
            ("设备管理器", "sys:devmgmt"),
            ("appwiz", "sys:apps_features"),
            ("蓝牙", "sys:bluetooth"),
            ("services", "sys:services"),
        ];
        for (q, expected_id) in win_checks {
            let mut hits = query_system_shortcuts("builtin.system", &catalog, q, Lang::Zh);
            hits.sort_by_key(|i| std::cmp::Reverse(i.score));
            assert_eq!(hits.first().map(|i| i.id.as_str()), Some(expected_id), "query `{q}`");
        }
    }

    let noise_s = query_system_shortcuts("builtin.system", &catalog, "s", Lang::Zh);
    assert!(
        noise_s.len() <= 2,
        "single-char `s` flooded alias-only results: {:?}",
        noise_s.iter().map(|i| &i.id).collect::<Vec<_>>()
    );
}
