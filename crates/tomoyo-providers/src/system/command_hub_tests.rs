use super::*;

#[test]
fn recognizes_question_and_single_slash_without_path_false_positives() {
    assert!(is_command_hub_query("?"));
    assert!(is_command_hub_query("？文件"));
    assert!(is_command_hub_query("/"));
    assert!(is_command_hub_query("/截图"));
    assert!(!is_command_hub_query("/usr/bin/env"));
    assert!(!is_command_hub_query("cargo"));
}

#[test]
fn root_hub_surfaces_three_scenario_group_cards_first_in_zh_and_en() {
    for q in ["/", "?", "？"] {
        let zh = build_command_hub_items("builtin.system", q, Lang::Zh);
        assert!(zh.len() >= 12);
        assert_eq!(zh[0].id, "hub:group:tools");
        assert_eq!(zh[1].id, "hub:group:search");
        assert_eq!(zh[2].id, "hub:group:auto");
        assert!(zh[0].title.contains("高频工具"));
        assert!(zh[1].title.contains("精准搜索"));
        assert!(zh[2].title.contains("自动化与设置"));
        assert_eq!(zh[0].actions.len(), 4);
    }
    let en = build_command_hub_items("builtin.system", "/", Lang::En);
    assert_eq!(en[0].id, "hub:group:tools");
    assert!(en[0].title.contains("Daily Tools"));
}

#[test]
fn filters_hub_entries_smoothly_for_slash_and_question_keywords() {
    let cap = build_command_hub_items("builtin.system", "? 截图", Lang::Zh);
    assert_eq!(cap[0].id, "hub:capture");
    let tr = build_command_hub_items("builtin.system", "/tr", Lang::Zh);
    assert_eq!(tr[0].id, "hub:translate");
    let pdf = build_command_hub_items("builtin.system", "/pdf", Lang::Zh);
    assert_eq!(pdf[0].id, "hub:doc_filter");
    let set = build_command_hub_items("builtin.system", "/settings", Lang::En);
    assert_eq!(set[0].id, "hub:settings");
    let upd = build_command_hub_items("builtin.system", "?update", Lang::Zh);
    assert_eq!(upd[0].id, "hub:update");
}
