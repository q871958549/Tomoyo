//! Zero-memorization 1-click left sidebar filter rail for launcher `cb` (clipboard) mode.

use tomoyo_protocol::{SearchFilter, VisibleFilterTab};

pub const CB_PIN: SearchFilter = SearchFilter::Custom(201);
pub const CB_TEXT: SearchFilter = SearchFilter::Custom(202);
pub const CB_IMG: SearchFilter = SearchFilter::Custom(203);
pub const CB_LINK: SearchFilter = SearchFilter::Custom(204);
pub const CB_FILE: SearchFilter = SearchFilter::Custom(205);
pub const CB_CODE: SearchFilter = SearchFilter::Custom(206);
pub const CB_COLOR: SearchFilter = SearchFilter::Custom(207);
pub const CB_TODAY: SearchFilter = SearchFilter::Custom(208);

const SUBTYPE_FILTERS: [(SearchFilter, &str, &[&str]); 6] = [
    (CB_TEXT, "@text", &["@text", "@txt", "@文本", "@文字"]),
    (CB_IMG, "@img", &["@img", "@image", "@图片", "@图"]),
    (CB_LINK, "@link", &["@link", "@url", "@链接", "@网址"]),
    (CB_FILE, "@file", &["@file", "@files", "@path", "@文件", "@路径"]),
    (CB_CODE, "@code", &["@code", "@代码"]),
    (CB_COLOR, "@color", &["@color", "@颜色", "@色值"]),
];

const PIN_ALIASES: &[&str] = &["@pin", "@fav", "@置顶", "@收藏"];
const TIME_ALIASES: &[&str] = &["@today", "@今天", "@今日", "@7d", "@week", "@近7天", "@本周", "@30d", "@month", "@近30天", "@本月"];
const TODAY_ALIASES: &[&str] = &["@today", "@今天", "@今日"];

fn cb_args(query: &str) -> Option<&str> {
    let t = query.trim_start();
    if t.eq_ignore_ascii_case("cb") {
        return Some("");
    }
    let rest = t.get(2..)?;
    if t.get(..2).is_some_and(|p| p.eq_ignore_ascii_case("cb")) && rest.starts_with(char::is_whitespace) {
        Some(rest.trim())
    } else {
        None
    }
}

pub fn is_clipboard_mode_query(query: &str) -> bool {
    let Some(args) = cb_args(query) else { return false };
    !args.starts_with(':') && !args.eq_ignore_ascii_case("stack")
}

pub fn is_clipboard_tabs(tabs: &[VisibleFilterTab]) -> bool {
    tabs.get(1).is_some_and(|t| t.filter == CB_PIN)
}

pub fn clipboard_sidebar_tabs(zh: bool) -> Vec<VisibleFilterTab> {
    let specs: [(SearchFilter, &str, &str); 9] = [
        (SearchFilter::All, "全部记录", "All"),
        (CB_PIN, "置顶收藏", "Pinned"),
        (CB_TEXT, "纯文本", "Text"),
        (CB_IMG, "图片截图", "Images"),
        (CB_LINK, "网址链接", "Links"),
        (CB_FILE, "文件目录", "Files"),
        (CB_CODE, "代码片段", "Code"),
        (CB_COLOR, "色值", "Colors"),
        (CB_TODAY, "今天", "Today"),
    ];
    specs
        .into_iter()
        .map(|(filter, zh_lbl, en_lbl)| VisibleFilterTab {
            filter,
            label: if zh { zh_lbl } else { en_lbl }.into(),
            extensions: Vec::new(),
        })
        .collect()
}

fn is_any_cb_token(low: &str) -> bool {
    PIN_ALIASES.contains(&low)
        || TIME_ALIASES.contains(&low)
        || SUBTYPE_FILTERS.iter().any(|(_, _, aliases)| aliases.contains(&low))
}

fn is_subtype_token(low: &str) -> bool {
    SUBTYPE_FILTERS.iter().any(|(_, _, aliases)| aliases.contains(&low))
}

pub fn is_clipboard_tab_active(query: &str, filter: SearchFilter) -> bool {
    let args = cb_args(query).unwrap_or("");
    let toks: Vec<String> = args.split_whitespace().map(|s| s.to_ascii_lowercase()).collect();
    if filter == SearchFilter::All {
        return !toks.iter().any(|t| is_any_cb_token(t));
    }
    if filter == CB_PIN {
        return toks.iter().any(|t| PIN_ALIASES.contains(&t.as_str()));
    }
    if filter == CB_TODAY {
        return toks.iter().any(|t| TODAY_ALIASES.contains(&t.as_str()));
    }
    SUBTYPE_FILTERS
        .iter()
        .find(|(f, _, _)| *f == filter)
        .is_some_and(|(_, _, aliases)| toks.iter().any(|t| aliases.contains(&t.as_str())))
}

pub fn toggle_clipboard_filter_in_query(query: &str, filter: SearchFilter) -> String {
    let args = cb_args(query).unwrap_or("");
    let raw_toks: Vec<&str> = args.split_whitespace().collect();
    let was_active = is_clipboard_tab_active(query, filter);
    let mut out: Vec<String> = Vec::with_capacity(raw_toks.len() + 2);

    if filter == SearchFilter::All {
        for tok in raw_toks {
            if !is_any_cb_token(&tok.to_ascii_lowercase()) {
                out.push(tok.to_string());
            }
        }
    } else if filter == CB_PIN {
        for tok in raw_toks {
            if !PIN_ALIASES.contains(&tok.to_ascii_lowercase().as_str()) {
                out.push(tok.to_string());
            }
        }
        if !was_active {
            out.insert(0, "@pin".into());
        }
    } else if filter == CB_TODAY {
        for tok in raw_toks {
            if !TIME_ALIASES.contains(&tok.to_ascii_lowercase().as_str()) {
                out.push(tok.to_string());
            }
        }
        if !was_active {
            out.push("@today".into());
        }
    } else if let Some((_, canonical, _)) = SUBTYPE_FILTERS.iter().find(|(f, _, _)| *f == filter) {
        for tok in raw_toks {
            if !is_subtype_token(&tok.to_ascii_lowercase()) {
                out.push(tok.to_string());
            }
        }
        if !was_active {
            out.push((*canonical).into());
        }
    } else {
        out = raw_toks.into_iter().map(String::from).collect();
    }

    if out.is_empty() {
        "cb ".into()
    } else {
        format!("cb {} ", out.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_clipboard_mode_and_toggles_combinable_tokens() {
        assert!(is_clipboard_mode_query("cb"));
        assert!(is_clipboard_mode_query("cb @img"));
        assert!(!is_clipboard_mode_query("cb :clear"));
        assert!(!is_clipboard_mode_query("cb stack"));
        assert!(!is_clipboard_mode_query("foo bar"));

        assert!(is_clipboard_tab_active("cb ", SearchFilter::All));
        let img = toggle_clipboard_filter_in_query("cb hello", CB_IMG);
        assert_eq!(img, "cb hello @img ");
        assert!(is_clipboard_tab_active(&img, CB_IMG));

        let both = toggle_clipboard_filter_in_query(&img, CB_TODAY);
        assert_eq!(both, "cb hello @img @today ");
        assert!(is_clipboard_tab_active(&both, CB_IMG));
        assert!(is_clipboard_tab_active(&both, CB_TODAY));

        let switched = toggle_clipboard_filter_in_query(&both, CB_CODE);
        assert_eq!(switched, "cb hello @today @code ");

        let reset = toggle_clipboard_filter_in_query(&switched, SearchFilter::All);
        assert_eq!(reset, "cb hello ");
    }
}
