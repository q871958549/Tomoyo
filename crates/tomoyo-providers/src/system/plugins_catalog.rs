//! Zero-network offline catalog searcher surfacing uninstalled Store plugins in launcher search.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tomoyo_core::{score_match, IndexedText, Lang};
use tomoyo_protocol::{
    ActionKind, ActionSpec, IconSpec, InternalCommandKind, PluginRegistryIndex, PreviewSpec,
    QueryContext, RegistryPluginEntry, ResultCategory, ResultItem, SearchFilter,
};

#[derive(Clone)]
struct CatalogSearchItem {
    id: String,
    name: String,
    version: String,
    description: String,
    runtime_kind: String,
    keywords: Vec<String>,
    tags: Vec<String>,
    name_idx: IndexedText,
    tags_idx: IndexedText,
    desc_idx: IndexedText,
}

#[derive(Default)]
pub(super) struct CatalogIndex {
    items: Vec<CatalogSearchItem>,
}

fn find_local_index_path() -> Option<PathBuf> {
    let mut cands = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        cands.push(dir.join("registry").join("index.json"));
    }
    cands.push(tomoyo_core::data_dir().join("registry").join("index.json"));
    cands.push(PathBuf::from("registry").join("index.json"));
    cands.into_iter().find(|p| p.is_file())
}

fn resolve_local_shard_path(index_path: &Path, shard_source: &str) -> Option<PathBuf> {
    let raw = shard_source.trim();
    if raw.is_empty() || raw.starts_with("http://") || raw.starts_with("https://") {
        return None;
    }
    let idx_dir = index_path.parent()?;
    let rel_clean = raw.trim_start_matches("./");
    let stripped = rel_clean.strip_prefix("registry/").unwrap_or(rel_clean);
    let mut cands = vec![idx_dir.join(stripped), idx_dir.join(rel_clean)];
    if let Some(root) = idx_dir.parent() {
        cands.push(root.join(rel_clean));
    }
    cands.push(PathBuf::from(rel_clean));
    cands.into_iter().find(|p| p.is_file())
}

fn convert_entry(e: RegistryPluginEntry) -> CatalogSearchItem {
    let tags_str = format!("{} {}", e.tags.join(" "), e.keywords.join(" "));
    let name_idx = IndexedText::new(&e.name);
    let tags_idx = IndexedText::new(&tags_str);
    let desc_idx = IndexedText::new(&e.description);
    CatalogSearchItem {
        id: e.id,
        name: e.name,
        version: e.version,
        description: e.description,
        runtime_kind: e.runtime_kind,
        keywords: e.keywords,
        tags: e.tags,
        name_idx,
        tags_idx,
        desc_idx,
    }
}

impl CatalogIndex {
    pub fn load_local() -> Self {
        let Some(index_path) = find_local_index_path() else {
            return Self::default();
        };
        Self::load_from_index_path(&index_path)
    }

    pub(crate) fn load_from_index_path(index_path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(index_path) else {
            return Self::default();
        };
        let Ok(root) = serde_json::from_str::<PluginRegistryIndex>(&raw) else {
            return Self::default();
        };
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let mut push_entry = |entry: RegistryPluginEntry| {
            let key = entry.id.trim().to_ascii_lowercase();
            if !key.is_empty() && seen.insert(key) {
                items.push(convert_entry(entry));
            }
        };
        for entry in root.plugins {
            push_entry(entry);
        }
        for shard in &root.shards {
            let Some(sp) = resolve_local_shard_path(index_path, &shard.source) else {
                continue;
            };
            if let Ok(sraw) = std::fs::read_to_string(sp)
                && let Ok(parsed) = serde_json::from_str::<PluginRegistryIndex>(&sraw)
            {
                for entry in parsed.plugins {
                    push_entry(entry);
                }
            }
        }
        Self { items }
    }

    pub fn query_uninstalled(
        &self,
        provider_id: &str,
        installed_ids_lower: &HashSet<String>,
        ctx: &QueryContext,
        lang: Lang,
    ) -> Vec<ResultItem> {
        if self.items.is_empty()
            || ctx.attached.is_some()
            || !matches!(ctx.filter, SearchFilter::All | SearchFilter::Plugin)
        {
            return Vec::new();
        }
        let q = ctx.trimmed.trim();
        if q.starts_with(':') {
            return Vec::new();
        }
        let browse_all = ctx.filter == SearchFilter::Plugin && q.is_empty();
        if !browse_all && q.chars().count() < 2 {
            return Vec::new();
        }

        let low = q.to_ascii_lowercase();
        let mut out = Vec::new();
        for (idx, it) in self.items.iter().enumerate() {
            if installed_ids_lower.contains(&it.id.to_ascii_lowercase()) {
                continue;
            }
            let score = if browse_all {
                7_100 - (idx as i64) * 15
            } else {
                let mut best: Option<i64> = None;
                let mut bump = |v: i64| best = Some(best.map_or(v, |p| p.max(v)));
                if it.keywords.iter().any(|k| k.eq_ignore_ascii_case(&low)) || it.id.eq_ignore_ascii_case(&low) {
                    bump(7_100);
                }
                if let Some(s) = score_match(q, &it.name_idx) {
                    bump((s * 3 / 4).clamp(5_200, 6_900));
                }
                if let Some(s) = score_match(q, &it.tags_idx) {
                    bump((s * 3 / 4).clamp(5_000, 6_700));
                }
                if let Some(s) = score_match(q, &it.desc_idx) && s >= 4_200 {
                    bump(5_400);
                }
                let Some(s) = best else { continue };
                s
            };

            let clean_name = [" (官方插件)", "（官方插件）", " (Official Plugin)", "(官方插件)"]
                .iter()
                .find_map(|s| it.name.strip_suffix(s))
                .map(str::trim_end)
                .unwrap_or(&it.name);
            let tag_str = it.tags.iter().take(4).cloned().collect::<Vec<_>>().join(" · ");
            let subtitle = format!(
                "{} · v{} · {}{}",
                lang.pick("插件市场可安装 · Enter 跳转安装", "Available in Store · Enter to install"),
                it.version,
                it.runtime_kind.to_ascii_uppercase(),
                if tag_str.is_empty() { String::new() } else { format!(" · {tag_str}") }
            );
            out.push(ResultItem {
                id: format!("plugin-store:{}", it.id),
                provider_id: provider_id.into(),
                title: format!("{clean_name} · {}", lang.pick("插件市场", "Store")),
                subtitle,
                category: ResultCategory::Plugin,
                score,
                icon: IconSpec::Monogram("GET".into()),
                badge: Some(lang.pick("可安装", "GET").into()),
                copy_text: Some(it.id.clone()),
                actions: vec![ActionSpec {
                    id: "open_store_install".into(),
                    label: lang.pick("前往插件市场安装", "Install from Store").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::InternalCommand {
                        command: InternalCommandKind::OpenSettingsRoute {
                            route: format!("plugins:{}", it.id),
                        },
                    },
                }],
                preview: Some(PreviewSpec::RichCard {
                    title: it.name.clone(),
                    subtitle: it.id.clone(),
                    badges: vec![
                        format!("v{}", it.version),
                        it.runtime_kind.to_ascii_uppercase(),
                        lang.pick("未安装", "Not Installed").into(),
                    ],
                    rows: vec![
                        (lang.pick("关键词", "Keywords").into(), it.keywords.join(" / ")),
                        (lang.pick("标签", "Tags").into(), tag_str),
                    ],
                    body: it.description.clone(),
                }),
            });
            if browse_all && out.len() >= 6 {
                break;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_uninstalled_catalog_from_local_index_and_shards() {
        let dir = std::env::temp_dir().join(format!("tomoyo_cat_test_{}", std::process::id()));
        let shards = dir.join("shards");
        let _ = std::fs::create_dir_all(&shards);
        std::fs::write(
            shards.join("examples.json"),
            r#"{"schema_version":2,"name":"Ex","plugins":[{"id":"dev.tomoyo.example-webview-json","name":"JSON Inspector","version":"1.0.0","description":"Format and explore JSON","author":"Tomoyo","license":"MIT","runtime_kind":"webview","tags":["json","tree"],"keywords":["json"]}]}"#,
        ).unwrap();
        let idx = dir.join("index.json");
        std::fs::write(
            &idx,
            r#"{"schema_version":2,"name":"Root","shards":[{"id":"examples","source":"registry/shards/examples.json"}]}"#,
        ).unwrap();

        let catalog = CatalogIndex::load_from_index_path(&idx);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(catalog.items.len(), 1);

        let installed = HashSet::new();
        let hits = catalog.query_uninstalled("sys", &installed, &QueryContext::new("json", 1, 10), Lang::Zh);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "plugin-store:dev.tomoyo.example-webview-json");
    }
}
