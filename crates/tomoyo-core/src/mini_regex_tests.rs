use super::*;

#[test]
fn extracts_and_reformats_ids_dates_and_urls() {
    assert_eq!(
        apply_mini_regex_rule("/[A-Z]+-\\d+/$0/ge", "fix PROJ-12 and API-99 now").unwrap(),
        "PROJ-12\nAPI-99"
    );
    assert_eq!(
        apply_mini_regex_rule(r"https?://\S+", "see https://a.dev/x and http://b.io!").unwrap(),
        "https://a.dev/x\nhttp://b.io!"
    );
    assert_eq!(
        apply_mini_regex_rule(r"/(\d{4})-(\d{2})-(\d{2})/$1\/$2\/$3/g", "d=2026-05-01").unwrap(),
        "d=2026/05/01"
    );
    assert_eq!(
        apply_mini_regex_rule(r"(?i)foo\s+(\w+) => bar:$1", "FOO  World, foo rust").unwrap(),
        "bar:World, bar:rust"
    );
    assert_eq!(apply_mini_regex_rule(r"/<.*?>//g", "<b>hi</b>").unwrap(), "hi");
}

#[test]
fn rejects_invalid_rules_and_bounds_backtracking() {
    assert!(apply_mini_regex_rule("/[abc//g", "a").is_err());
    assert!(apply_mini_regex_rule("   ", "a").is_err());
    let evil = format!("{}c", "a".repeat(28));
    assert!(apply_mini_regex_rule("/(a+)+b/X/", &evil).is_ok());
}
