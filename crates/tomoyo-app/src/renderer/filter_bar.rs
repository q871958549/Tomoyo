//! Filter matching and live per-category counts backing the left filter sidebar.

use tomoyo_protocol::{
    extension_short_tag, IconSpec, ResultCategory, ResultItem, SearchFilter, VisibleFilterTab,
};

pub type FilterCounts = Vec<(SearchFilter, usize)>;

pub fn item_matches_filter(
    item: &ResultItem,
    filter: SearchFilter,
    custom_tabs: &[VisibleFilterTab],
) -> bool {
    if filter == SearchFilter::All {
        return true;
    }
    if let SearchFilter::Custom(_) = filter {
        if item.category != ResultCategory::File {
            return false;
        }
        let exts = custom_tabs
            .iter()
            .find(|t| t.filter == filter)
            .map(|t| t.extensions.as_slice())
            .unwrap_or(&[]);
        if exts.is_empty() {
            return true;
        }
        let path = match &item.icon {
            IconSpec::ShellPath(p) => p.as_str(),
            _ => return false,
        };
        let ext = std::path::Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("");
        return !ext.is_empty() && exts.iter().any(|candidate| ext.eq_ignore_ascii_case(candidate));
    }
    match filter {
        SearchFilter::All => true,
        SearchFilter::App => item.category == ResultCategory::App,
        SearchFilter::Plugin => item.category == ResultCategory::Plugin,
        SearchFilter::Folder => item.category == ResultCategory::Folder,
        SearchFilter::Custom(_) => false,
        other => {
            if item.category != ResultCategory::File {
                return false;
            }
            let path = match &item.icon {
                IconSpec::ShellPath(p) => p.as_str(),
                _ => return false,
            };
            let ext = std::path::Path::new(path)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("");
            if ext.is_empty() {
                return false;
            }
            let short = extension_short_tag(&ext.to_ascii_lowercase());
            match other {
                SearchFilter::Pdf => short == "PDF",
                SearchFilter::Excel => short == "XLS",
                SearchFilter::Word => short == "DOC",
                SearchFilter::Ppt => short == "PPT",
                SearchFilter::Image => short == "IMG",
                SearchFilter::Archive => short == "ZIP",
                _ => false,
            }
        }
    }
}

pub fn compute_filter_counts(items: &[ResultItem], tabs: &[VisibleFilterTab]) -> FilterCounts {
    tabs.iter()
        .map(|tab| {
            let n = if tab.filter == SearchFilter::All {
                items.len()
            } else {
                items.iter().filter(|it| item_matches_filter(it, tab.filter, tabs)).count()
            };
            (tab.filter, n)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(id: &str, category: ResultCategory, icon: IconSpec) -> ResultItem {
        ResultItem {
            id: id.into(),
            provider_id: "test".into(),
            title: id.into(),
            subtitle: String::new(),
            category,
            score: 100,
            icon,
            badge: None,
            copy_text: None,
            actions: Vec::new(),
            preview: None,
        }
    }

    #[test]
    fn counts_folders_plugins_and_files_by_category() {
        let tabs = vec![
            VisibleFilterTab { filter: SearchFilter::All, label: "全部".into(), extensions: vec![] },
            VisibleFilterTab { filter: SearchFilter::Plugin, label: "插件".into(), extensions: vec![] },
            VisibleFilterTab { filter: SearchFilter::Folder, label: "文件夹".into(), extensions: vec![] },
            VisibleFilterTab { filter: SearchFilter::Pdf, label: "PDF".into(), extensions: vec![] },
        ];
        let items = vec![
            mk_item("ev:C:\\Docs", ResultCategory::Folder, IconSpec::ShellPath(r"C:\Docs".into())),
            mk_item("dir:c:\\desk\\proj", ResultCategory::Folder, IconSpec::ShellPath(r"C:\Desk\proj".into())),
            mk_item("plugin-entry:official-notes", ResultCategory::Plugin, IconSpec::Monogram("NT".into())),
            mk_item("ev:C:\\a.pdf", ResultCategory::File, IconSpec::ShellPath(r"C:\a.pdf".into())),
        ];
        let counts = compute_filter_counts(&items, &tabs);
        assert_eq!(counts, vec![
            (SearchFilter::All, 4),
            (SearchFilter::Plugin, 1),
            (SearchFilter::Folder, 2),
            (SearchFilter::Pdf, 1),
        ]);
    }
}
