use super::*;

fn mk_launch_item(id: &str, provider: &str, title: &str, path: &str, score: i64) -> ResultItem {
    ResultItem {
        id: id.into(),
        provider_id: provider.into(),
        title: title.into(),
        subtitle: path.into(),
        category: ResultCategory::App,
        score,
        icon: IconSpec::ShellPath(path.into()),
        badge: None,
        copy_text: Some(path.into()),
        actions: vec![ActionSpec {
            id: "launch".into(),
            label: "Open".into(),
            shortcut: Some("Enter".into()),
            kind: ActionKind::LaunchPath {
                path: path.into(),
                args: None,
                working_dir: None,
            },
        }],
        preview: None,
    }
}

#[test]
fn deduplicates_identical_filesystem_paths_across_apps_and_everything() {
    let frecency = Arc::new(RwLock::new(FrecencyStore::default()));
    let app = mk_launch_item(
        "app:tomoyo",
        "builtin.apps",
        "Tomoyo",
        r"C:\Users\Administrator\DeskBox\应用\Tomoyo.lnk",
        9_000,
    );
    let ev = mk_launch_item(
        "ev:tomoyo",
        "builtin.everything",
        "Tomoyo.lnk",
        r"c:\users\administrator\deskbox\应用\tomoyo.lnk",
        7_500,
    );
    let ranked = rank_and_dedup(&frecency, "tomoyo", vec![ev, app], 10);
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].id, "app:tomoyo");
}

#[test]
fn clusters_mixed_categories_by_section_top_score() {
    let frecency = Arc::new(RwLock::new(FrecencyStore::default()));
    let mk = |id: &str, cat: ResultCategory, score: i64| ResultItem {
        id: id.into(), provider_id: "t".into(), title: id.into(), subtitle: String::new(),
        category: cat, score, icon: IconSpec::Monogram("T".into()),
        badge: None, copy_text: None, actions: Vec::new(), preview: None,
    };
    let items = vec![
        mk("plugin-entry:a", ResultCategory::Plugin, 9000),
        mk("ev:C:\\Docs", ResultCategory::Folder, 8500),
        mk("plugin-entry:b", ResultCategory::Plugin, 6000),
        mk("plugin-entry:store", ResultCategory::Plugin, 7400),
        mk("ev:C:\\a.pdf", ResultCategory::File, 5000),
    ];
    let ranked = rank_and_dedup(&frecency, "插件", items, 10);
    let ids: Vec<&str> = ranked.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(ids, vec!["plugin-entry:a", "plugin-entry:b", "ev:C:\\Docs", "plugin-entry:store", "ev:C:\\a.pdf"]);
}
