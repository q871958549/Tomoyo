use crate::everything_items::{build_entry_item, empty_result_item, hint_items, offline_item};
use crate::everything_rank::compute_ev_score;
#[cfg(not(target_os = "linux"))]
use crate::everything_rank::{build_prefix_query, merge_unique_entries};
#[cfg(not(target_os = "linux"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_os = "linux"))]
use std::sync::{Mutex, OnceLock};
use std::sync::{Arc, RwLock};
#[cfg(not(target_os = "linux"))]
use std::time::{SystemTime, UNIX_EPOCH};
use tomoyo_core::{Lang, Provider, TomoyoConfig};
#[cfg(not(target_os = "linux"))]
use tomoyo_everything::{EverythingQueryOptions, SortOrder};
use tomoyo_protocol::{QueryContext, ResultItem, SearchFilter};

#[cfg(not(target_os = "linux"))]
static EV_TIMEOUT_STREAK: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_os = "linux"))]
static EV_COOLDOWN_UNTIL_MS: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_os = "linux"))]
static LAST_WARN_KEY: OnceLock<Mutex<String>> = OnceLock::new();

#[cfg(not(target_os = "linux"))]
fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Skips global unprefixed Everything IPC for non-file inputs (math like `5564*0.05` or 2-char ASCII).
pub(crate) fn should_skip_global_everything(search_text: &str) -> bool {
    let s = search_text.trim();
    if s.is_empty() || matches!(s.as_bytes().first(), Some(b'=' | b'?' | b'>' | b':')) {
        return true;
    }
    if s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("http") || p.eq_ignore_ascii_case("www.")) {
        return true;
    }
    if looks_like_pure_math(s) {
        return true;
    }
    let has_path_or_ext = s.contains('.') || s.contains(':') || s.contains('\\') || s.contains('/');
    if !has_path_or_ext {
        if s.is_ascii() {
            return s.len() < 3;
        }
        return s.chars().count() < 2;
    }
    false
}

fn looks_like_pure_math(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    if low.starts_with("0x") && low.len() > 2 && low[2..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    if low.starts_with("0b") && low.len() > 2 && low[2..].bytes().all(|b| b == b'0' || b == b'1') {
        return true;
    }
    let has_digit = s.bytes().any(|b| b.is_ascii_digit());
    let has_op = s.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'^'));
    if !has_digit || !has_op {
        return false;
    }
    s.bytes().all(|b| {
        b.is_ascii_digit() || matches!(b, b' ' | b'.' | b'+' | b'-' | b'*' | b'/' | b'%' | b'^' | b'(' | b')')
    })
}

/// First-class file search provider: Everything 1.4/1.5a IPC on Windows, `fd`/`plocate` on Linux.
pub struct EverythingProvider {
    config: Arc<RwLock<TomoyoConfig>>,
}

impl EverythingProvider {
    pub fn new(config: Arc<RwLock<TomoyoConfig>>) -> Self {
        Self { config }
    }

    fn lang(&self) -> Lang {
        self.config.read().map(|c| c.lang()).unwrap_or(Lang::Zh)
    }
}

impl Provider for EverythingProvider {
    fn id(&self) -> &'static str {
        "builtin.everything"
    }

    fn name(&self) -> &'static str {
        "File Search (Everything / fd)"
    }

    fn prefixes(&self) -> &'static [&'static str] {
        &["f", "ev"]
    }

    fn supports_global(&self) -> bool {
        true
    }

    fn is_slow_ipc(&self) -> bool {
        true
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let lang = self.lang();
        let dedicated = ctx.keyword.is_some();
        let filtered_file_mode = ctx.filter.is_file_only();
        let search_text = if dedicated {
            ctx.args.trim()
        } else {
            ctx.trimmed.as_str()
        };

        if search_text.is_empty() && !filtered_file_mode {
            return if dedicated {
                hint_items(lang, &self.config)
            } else {
                Vec::new()
            };
        }

        if !dedicated && !filtered_file_mode && should_skip_global_everything(search_text) {
            return Vec::new();
        }
        if dedicated && search_text.is_empty() && !filtered_file_mode {
            return hint_items(lang, &self.config);
        }

        let (cfg_global, cfg_ded, _extra_filter, _custom_expr, custom_tab) = self
            .config
            .read()
            .map(|c| {
                let ct = match ctx.filter {
                    SearchFilter::Custom(i) => c.custom_filters.get(i as usize).cloned(),
                    _ => None,
                };
                let ce = ct.as_ref().and_then(|t| t.effective_everything_expr());
                (
                    c.everything.max_global_results,
                    c.everything.max_dedicated_results,
                    c.everything.extra_filter.clone(),
                    ce,
                    ct,
                )
            })
            .unwrap_or((6, 30, String::new(), None, None));

        let expanded = dedicated || filtered_file_mode;
        if !expanded && cfg_global == 0 {
            return Vec::new();
        }
        let target_cap = if expanded {
            ctx.limit.min(cfg_ded).clamp(1, 50)
        } else {
            ctx.limit.min(cfg_global).clamp(1, 10)
        };
        let nl = if expanded && !search_text.is_empty() {
            Some(crate::everything_nl::translate_natural_query(search_text, lang))
        } else {
            None
        };
        #[cfg_attr(target_os = "linux", allow(unused_variables))]
        let translated_nl = nl.as_ref().is_some_and(|t| t.translated);
        let query_text = nl
            .as_ref()
            .filter(|t| t.translated)
            .map(|t| t.everything_query.as_str())
            .unwrap_or(search_text);
        let score_text = nl
            .as_ref()
            .filter(|t| t.translated)
            .map(|t| t.score_keywords.as_str())
            .unwrap_or(search_text);

        #[cfg(target_os = "linux")]
        {
            let _ = _custom_expr;
            match crate::everything_linux::query_linux_files(
                query_text,
                ctx.filter,
                custom_tab.as_ref(),
                target_cap,
            ) {
                Ok(resp) => {
                    if resp.entries.is_empty() && expanded {
                        return vec![empty_result_item(self.id(), search_text, ctx.filter, lang)];
                    }
                    let mut items: Vec<ResultItem> = resp
                        .entries
                        .into_iter()
                        .enumerate()
                        .map(|(idx, entry)| {
                            let score = compute_ev_score(score_text, &entry, expanded, idx);
                            build_entry_item(self.id(), entry, score, lang)
                        })
                        .collect();
                    items.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
                    items.truncate(target_cap);
                    items
                }
                Err(_) => {
                    if expanded {
                        vec![offline_item(self.id())]
                    } else {
                        Vec::new()
                    }
                }
            }
        }

        #[cfg(not(target_os = "linux"))]
        {
            let _ = custom_tab;
            if !expanded && now_epoch_ms() < EV_COOLDOWN_UNTIL_MS.load(Ordering::Relaxed) {
                tracing::debug!("Everything global query `{search_text}` skipped during IPC cooldown");
                return Vec::new();
            }
            let mut parts: Vec<String> = Vec::with_capacity(3);
            if !query_text.is_empty() {
                parts.push(query_text.to_string());
            }
            if let Some(expr) = ctx.filter.everything_expr() {
                parts.push(expr.to_string());
            } else if let Some(expr) = _custom_expr.as_deref() {
                parts.push(expr.to_string());
            }
            if expanded && !_extra_filter.trim().is_empty() {
                parts.push(_extra_filter.trim().to_string());
            }
            let effective_query = parts.join(" ");
            let fetch_limit = if score_text.is_empty() {
                target_cap as u32
            } else if expanded {
                (target_cap * 6).clamp(48, 80) as u32
            } else {
                (target_cap * 3).clamp(18, 32) as u32
            };
            let opts = EverythingQueryOptions {
                max_results: fetch_limit,
                sort: if score_text.is_empty() {
                    SortOrder::DateModifiedDesc
                } else {
                    SortOrder::NameAsc
                },
                timeout_ms: if expanded { 900 } else { 220 },
                include_size: expanded,
                include_date_modified: true,
                ..Default::default()
            };

            let first_started = std::time::Instant::now();
            match tomoyo_everything::query(&effective_query, &opts) {
                Ok(mut resp) => {
                    let first_elapsed_ms = first_started.elapsed().as_millis();
                    EV_TIMEOUT_STREAK.store(0, Ordering::Relaxed);
                    EV_COOLDOWN_UNTIL_MS.store(0, Ordering::Relaxed);
                    let is_plain_token = !translated_nl
                        && !score_text.is_empty()
                        && !score_text.contains(char::is_whitespace)
                        && !score_text.contains(':');
                    let low_tok = score_text.to_lowercase();
                    let has_prefix = resp.entries.iter().any(|e| e.name.to_lowercase().starts_with(&low_tok));
                    let run_prefix = is_plain_token && resp.total_items > fetch_limit && (expanded || (first_elapsed_ms < 75 && !has_prefix));
                    if run_prefix {
                        let prefix_q = build_prefix_query(
                            score_text,
                            ctx.filter,
                            &_extra_filter,
                            _custom_expr.as_deref(),
                            expanded,
                        );
                        let prefix_opts = EverythingQueryOptions {
                            max_results: 32,
                            sort: SortOrder::NameAsc,
                            timeout_ms: if expanded { 280 } else { 110 },
                            include_size: expanded,
                            include_date_modified: true,
                            ..Default::default()
                        };
                        if let Ok(pref_resp) = tomoyo_everything::query(&prefix_q, &prefix_opts) {
                            merge_unique_entries(&mut resp.entries, pref_resp.entries);
                        }
                    }

                    if resp.entries.is_empty() && expanded {
                        return vec![empty_result_item(self.id(), search_text, ctx.filter, lang)];
                    }

                    let mut items: Vec<ResultItem> = resp
                        .entries
                        .into_iter()
                        .enumerate()
                        .map(|(idx, entry)| {
                            let score = compute_ev_score(score_text, &entry, expanded, idx);
                            build_entry_item(self.id(), entry, score, lang)
                        })
                        .collect();

                    items.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
                    items.truncate(target_cap);
                    items
                }
                Err(tomoyo_everything::EverythingError::NotRunning) => {
                    if expanded {
                        vec![offline_item(self.id())]
                    } else {
                        Vec::new()
                    }
                }
                Err(e) => {
                    let is_timeout = matches!(e, tomoyo_everything::EverythingError::Timeout(_));
                    if is_timeout {
                        let streak = EV_TIMEOUT_STREAK.fetch_add(1, Ordering::Relaxed) + 1;
                        let cd_ms = match streak { 1 => 3_000, 2 => 8_000, _ => 15_000 };
                        EV_COOLDOWN_UNTIL_MS.store(now_epoch_ms().saturating_add(cd_ms), Ordering::Relaxed);
                        if expanded || streak == 1 {
                            tracing::warn!("Everything query `{effective_query}` failed: {e} (cooldown={cd_ms}ms; hint: Everything indexing/UI busy)");
                        } else {
                            tracing::debug!("Everything query `{effective_query}` timed out (streak={streak}, cooldown={cd_ms}ms): {e}");
                        }
                    } else {
                        let msg_key = e.to_string();
                        let lock = LAST_WARN_KEY.get_or_init(|| Mutex::new(String::new()));
                        if let Ok(mut prev) = lock.lock()
                            && *prev != msg_key
                        {
                            *prev = msg_key;
                            tracing::warn!("Everything query `{effective_query}` failed: {e}");
                        }
                    }
                    Vec::new()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::should_skip_global_everything;

    #[test]
    fn skips_math_and_short_ascii_in_global_everything() {
        assert!(should_skip_global_everything("5564*0.05"));
        assert!(should_skip_global_everything("5564*"));
        assert!(should_skip_global_everything("55"));
        assert!(should_skip_global_everything("ru"));
        assert!(should_skip_global_everything("oc"));
        assert!(!should_skip_global_everything("rust"));
        assert!(!should_skip_global_everything("a.rs"));
        assert!(!should_skip_global_everything("报告"));
        assert!(!should_skip_global_everything("v2-4"));
    }
}
