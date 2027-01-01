//! Unit tests for `ScriptCommandsProvider`: header parsing, injection-safe `.sh`/`.py`
//! execution, bounded timeout enforcement, TSV `inline` output parsing, and `mtime` caching.

use tomoyo_core::find_script_program as find_program;
use super::*;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;
use tomoyo_core::{FrecencyStore, QueryRouter};
use tomoyo_protocol::ActionKind;

static TMP_SEQ: AtomicUsize = AtomicUsize::new(1);

fn temp_scripts_dir() -> PathBuf {
    let id = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("tomoyo_scripts_test_{}_{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn parses_hash_and_slash_headers_and_rejects_bad_keywords_or_modes() {
    let lines = [
        "#!/usr/bin/env bash",
        "# @tomoyo.title Public IP & Geo",
        "// @tomoyo.keyword MyIP",
        "# @tomoyo.description Fetch public IPv4 & ASN",
        "# @tomoyo.mode inline",
        "# @tomoyo.arg ip_or_host",
    ];
    let meta = parse_script_headers(&lines, Path::new("myip.sh"), ScriptExt::Sh).unwrap();
    assert_eq!(meta.title, "Public IP & Geo");
    assert_eq!(meta.keyword, "myip");
    assert_eq!(meta.description, "Fetch public IPv4 & ASN");
    assert_eq!(meta.mode, ScriptMode::Inline);
    assert_eq!(meta.arg_hint.as_deref(), Some("ip_or_host"));

    let bad_kw = ["# @tomoyo.title Bad", "# @tomoyo.keyword two words"];
    assert!(parse_script_headers(&bad_kw, Path::new("bad.sh"), ScriptExt::Sh).is_err());

    let bad_mode = ["# @tomoyo.title Bad", "# @tomoyo.keyword ok", "# @tomoyo.mode daemon"];
    assert!(parse_script_headers(&bad_mode, Path::new("bad.sh"), ScriptExt::Sh).is_err());
}

#[test]
fn parses_inline_tsv_and_plain_lines_into_copyable_results() {
    let meta = ScriptMeta {
        path: PathBuf::from("/tmp/demo.py"),
        ext: ScriptExt::Py,
        title: "Demo".into(),
        keyword: "demo".into(),
        description: String::new(),
        mode: ScriptMode::Inline,
        arg_hint: None,
        super_panel: false,
    };
    let out = "Row One\tSub One\tsecret_copy_1\nPlain Line\n\nTwo Col\tOnly Sub\n";
    let items = parse_inline_stdout(&meta, out, Lang::En, 10);
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].title, "Row One");
    assert_eq!(items[0].subtitle, "Sub One");
    assert_eq!(items[0].copy_text.as_deref(), Some("secret_copy_1"));
    assert!(matches!(items[0].actions[0].kind, ActionKind::CopyText { ref text, paste_immediately: false } if text == "secret_copy_1"));
    assert_eq!(items[1].title, "Plain Line");
    assert_eq!(items[1].copy_text.as_deref(), Some("Plain Line"));
    assert_eq!(items[2].title, "Two Col");
    assert_eq!(items[2].subtitle, "Only Sub");
    assert_eq!(items[2].copy_text.as_deref(), Some("Two Col"));
}

#[test]
fn caches_metadata_by_mtime_and_invalidates_on_file_update() {
    let dir = temp_scripts_dir();
    let script = dir.join("ip.py");
    std::fs::write(&script, "# @tomoyo.title Old IP\n# @tomoyo.keyword myip\n# @tomoyo.mode exec\n").unwrap();
    // Hidden/temp files must be ignored completely:
    std::fs::write(dir.join(".hidden.sh"), "# @tomoyo.title Hid\n# @tomoyo.keyword hid\n").unwrap();
    std::fs::write(dir.join("backup.sh~"), "# @tomoyo.title Tmp\n# @tomoyo.keyword tmp\n").unwrap();

    let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
    let prov = ScriptCommandsProvider::with_dir(cfg, dir.clone());

    let hits1 = prov.query(&QueryContext::new("", 1, 10));
    assert_eq!(hits1.len(), 1);
    assert_eq!(hits1[0].title, "Old IP");
    assert_eq!(prov.parse_count(), 1);

    let hits2 = prov.query(&QueryContext::new("myip", 2, 10));
    assert_eq!(hits2[0].title, "Old IP");
    assert_eq!(prov.parse_count(), 1, "unchanged mtime/len must hit cache without re-parsing");

    // Update file contents (different byte length + updated mtime -> immediate cache invalidation)
    std::fs::write(&script, "# @tomoyo.title Updated Public IP\n# @tomoyo.keyword myip\n# @tomoyo.mode exec\n").unwrap();
    let hits3 = prov.query(&QueryContext::new("", 3, 10));
    assert_eq!(hits3[0].title, "Updated Public IP");
    assert_eq!(prov.parse_count(), 2, "modified script must re-parse once");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn prevents_command_injection_and_routes_through_query_router_slow_path() {
    let dir = temp_scripts_dir();
    let marker = dir.join("pwned.txt");
    let py_available = find_program(&["python3", "python"]).is_some_and(|bin| {
        std::process::Command::new(bin)
            .args(["-c", "import sys; sys.stdout.write('ok')"])
            .output()
            .is_ok_and(|o| o.status.success())
    });

    #[cfg(unix)]
    {
        let sh_path = dir.join("echo_safe.sh");
        std::fs::write(
            &sh_path,
            "#!/usr/bin/env bash\n# @tomoyo.title Safe Echo\n# @tomoyo.keyword safecho\n# @tomoyo.mode inline\n# @tomoyo.arg text\nprintf 'ARG=%s\\tENV=%s\\t%s\\n' \"$1\" \"$TOMOYO_ARG\" \"$1\"\n",
        ).unwrap();
    }
    if py_available {
        let py_path = dir.join("py_safe.py");
        std::fs::write(
            &py_path,
            "# @tomoyo.title Py Safe\n# @tomoyo.keyword pysafe\n# @tomoyo.mode inline\nimport os, sys\na = sys.argv[1]\ne = os.environ.get('TOMOYO_ARG', '')\nprint(f'PY={a}\\tENV={e}\\t{a}')\n",
        ).unwrap();
    }
    std::fs::write(
        dir.join("deploy.py"),
        "# @tomoyo.title Deploy Job\n# @tomoyo.keyword deploy\n# @tomoyo.mode exec\n",
    ).unwrap();

    let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
    let mut prov_raw = ScriptCommandsProvider::with_dir(cfg.clone(), dir.clone());
    prov_raw.inline_timeout = Duration::from_millis(8_000);
    let prov = Arc::new(prov_raw);
    let router = QueryRouter::new(vec![prov], None, Arc::new(RwLock::new(FrecencyStore::default()))).with_config(cfg);

    // Empty query surfaces both exec-mode (`PluginExecute`) and inline-mode (`FillQuery`) triggers:
    let empty_hits = router.search("", router.next_generation(), 10, None, None);
    assert!(empty_hits.iter().any(|i| i.id == "script-cmd:deploy"));

    let payload = format!("hello; touch '{}' $(touch '{}') `touch '{}'`", marker.display(), marker.display(), marker.display());

    #[cfg(unix)]
    {
        let g = router.next_generation();
        let fast = router.search_fast(&format!("safecho {payload}"), g, 10, None, None, tomoyo_protocol::SearchFilter::All);
        assert!(fast.is_dedicated_route && fast.run_slow_ipc && fast.items.is_empty(), "inline script must defer to slow path");
        let hits = router.search_slow_and_merge(fast, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, format!("ARG={payload}"));
        assert_eq!(hits[0].subtitle, format!("ENV={payload}"));
        assert_eq!(hits[0].copy_text.as_deref(), Some(payload.as_str()));
        assert!(!marker.exists(), "shell metacharacters must NEVER be evaluated");
    }

    if py_available {
        let hits = router.search(&format!("pysafe {payload}"), router.next_generation(), 10, None, None);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title, format!("PY={payload}"));
        assert_eq!(hits[0].subtitle, format!("ENV={payload}"));
        assert!(!marker.exists(), "python argument passing must NEVER evaluate shell metacharacters");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enforces_bounded_timeout_without_hanging() {
    let dir = temp_scripts_dir();
    #[cfg(unix)]
    std::fs::write(
        dir.join("hang.sh"),
        "#!/usr/bin/env bash\n# @tomoyo.title Hang Test\n# @tomoyo.keyword hangtest\n# @tomoyo.mode inline\nsleep 10\necho never\n",
    ).unwrap();
    #[cfg(windows)]
    std::fs::write(
        dir.join("hang.py"),
        "# @tomoyo.title Hang Test\n# @tomoyo.keyword hangtest\n# @tomoyo.mode inline\nimport time\ntime.sleep(10)\n",
    ).unwrap();

    #[cfg(windows)]
    if find_program(&["python", "python3"]).is_none() {
        let _ = std::fs::remove_dir_all(&dir);
        return;
    }

    let cfg = Arc::new(RwLock::new(TomoyoConfig::default()));
    let mut prov = ScriptCommandsProvider::with_dir(cfg, dir.clone());
    prov.inline_timeout = Duration::from_millis(140);

    let t0 = Instant::now();
    let ctx = QueryContext::new("hangtest", 1, 10).with_keyword("hangtest", "");
    let hits = prov.query(&ctx);
    assert!(t0.elapsed() < Duration::from_millis(1_500), "timeout must bound hung script cleanly");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].title.contains("140ms"));

    let _ = std::fs::remove_dir_all(&dir);
}
