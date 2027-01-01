use crate::engine::{FastQueryBatch, Provider, QueryRouter};
use crate::engine_rank::{build_zero_result_fallbacks, rank_and_dedup};
use tomoyo_protocol::{QueryContext, ResultItem, SearchFilter};

impl QueryRouter {
    pub(crate) fn run_filtered_fast(
        &self,
        ctx: QueryContext,
        generation: u64,
        limit: usize,
    ) -> FastQueryBatch {
        let mut results = Vec::new();
        for p in &self.providers {
            if !p.supports_global() || p.is_slow_ipc() || !provider_allowed_for_filter(p.as_ref(), ctx.filter) {
                continue;
            }
            if self.is_stale(generation) {
                return empty_fast_batch(ctx);
            }
            results.extend(p.query(&ctx));
        }

        let run_plugin_global = matches!(ctx.filter, SearchFilter::All | SearchFilter::Plugin)
            && !ctx.trimmed.is_empty()
            && self.plugin_bridge.is_some();
        let run_file_ipc = !matches!(ctx.filter, SearchFilter::App | SearchFilter::Plugin)
            && (!ctx.trimmed.is_empty() || ctx.filter.is_file_only());
        let run_slow_ipc = run_plugin_global || run_file_ipc;
        let ranked = self.rank_and_cap_for_query(&ctx.trimmed, results, limit);
        FastQueryBatch {
            items: ranked,
            effective_ctx: ctx,
            is_dedicated_route: false,
            run_slow_ipc,
        }
    }

    /// Phase 2: executes slow IPC providers (Everything / inline ScriptCommands) and external plugins, then merges & ranks.
    pub fn search_slow_and_merge(&self, batch: FastQueryBatch, limit: usize) -> Vec<ResultItem> {
        if !batch.run_slow_ipc {
            return batch.items;
        }
        let ctx = &batch.effective_ctx;
        let generation = ctx.generation;
        let mut combined = batch.items;

        if batch.is_dedicated_route {
            if let Some(kw) = ctx.keyword.as_deref() {
                for p in &self.providers {
                    if !p.is_slow_prefix(kw) {
                        continue;
                    }
                    if self.is_stale(generation) {
                        return Vec::new();
                    }
                    combined.extend(p.query(ctx));
                }
            }
            return self.rank_and_cap_for_query(&ctx.trimmed, combined, limit);
        }

        // Run global plugin hooks first so a slow file-IPC stall never delays plugin matches.
        if matches!(ctx.filter, SearchFilter::All | SearchFilter::Plugin)
            && !ctx.trimmed.is_empty()
            && let Some(bridge) = &self.plugin_bridge
            && !self.is_stale(generation)
        {
            combined.extend(bridge.query_global(ctx));
        }

        if !matches!(ctx.filter, SearchFilter::App | SearchFilter::Plugin) {
            for p in &self.providers {
                if !p.supports_global() || !p.is_slow_ipc() {
                    continue;
                }
                if self.is_stale(generation) {
                    return Vec::new();
                }
                let mut sub_ctx = ctx.clone();
                sub_ctx.limit = if ctx.filter.is_file_only() {
                    limit
                } else {
                    limit.min(10)
                };
                combined.extend(p.query(&sub_ctx));
            }
        }

        let mut ranked = self.rank_and_cap_for_query(&ctx.trimmed, combined, limit);
        if ranked.is_empty() && ctx.filter == SearchFilter::All && !ctx.trimmed.is_empty() {
            ranked = build_zero_result_fallbacks(self.config.as_ref(), &ctx.trimmed);
        }
        ranked
    }

    /// Strips a non-file dedicated command/plugin prefix so clicking a sidebar tab exits command mode cleanly.
    pub fn strip_non_file_dedicated_prefix(&self, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(':')
            || trimmed.starts_with('?')
            || trimmed.starts_with('？')
            || (trimmed.starts_with('/') && !trimmed[1..].contains('/'))
        {
            return None;
        }
        let (first_token, rest) = split_first_token(trimmed);
        let first_lower = first_token.to_lowercase();
        if first_lower.is_empty() || first_lower == "cb" {
            return None;
        }
        let has_space_after = trimmed.len() > first_token.len();
        let is_non_file_provider = self.providers.iter().any(|p| {
            !p.is_slow_ipc()
                && p.matches_prefix(&first_lower)
                && (has_space_after
                    || p.triggers_prefix_immediately(&first_lower)
                    || matches!(first_lower.as_str(), "w" | "kill" | "ps" | "port"))
        });
        let is_plugin_kw = self
            .plugin_bridge
            .as_ref()
            .is_some_and(|b| b.matches_keyword(&first_lower));
        if is_non_file_provider || is_plugin_kw {
            Some(rest.trim_start().to_string())
        } else {
            None
        }
    }

    /// Synchronous convenience search combining Phase 1 and Phase 2 (used by tests & self-test).
    pub fn search(
        &self,
        raw_input: &str,
        generation: u64,
        limit: usize,
        clipboard: Option<tomoyo_protocol::ClipboardSnapshot>,
        attached: Option<tomoyo_protocol::AttachedContext>,
    ) -> Vec<ResultItem> {
        self.search_with_filter(raw_input, generation, limit, clipboard, attached, SearchFilter::All)
    }

    pub fn search_with_filter(
        &self,
        raw_input: &str,
        generation: u64,
        limit: usize,
        clipboard: Option<tomoyo_protocol::ClipboardSnapshot>,
        attached: Option<tomoyo_protocol::AttachedContext>,
        filter: SearchFilter,
    ) -> Vec<ResultItem> {
        let fast = self.search_fast(raw_input, generation, limit, clipboard, attached, filter);
        self.search_slow_and_merge(fast, limit)
    }

    pub fn rank_and_cap(&self, items: Vec<ResultItem>, limit: usize) -> Vec<ResultItem> {
        self.rank_and_cap_for_query("", items, limit)
    }

    pub fn rank_and_cap_for_query(
        &self,
        raw_query: &str,
        items: Vec<ResultItem>,
        limit: usize,
    ) -> Vec<ResultItem> {
        let mut ranked = rank_and_dedup(&self.frecency, raw_query, items, limit);
        crate::engine_rank::attach_plugin_file_actions(self.plugin_bridge.as_deref(), &mut ranked);
        ranked
    }
}

pub(crate) fn empty_fast_batch(ctx: QueryContext) -> FastQueryBatch {
    FastQueryBatch {
        items: Vec::new(),
        effective_ctx: ctx,
        is_dedicated_route: true,
        run_slow_ipc: false,
    }
}

pub(crate) fn provider_allowed_for_filter(provider: &dyn Provider, filter: SearchFilter) -> bool {
    match filter {
        SearchFilter::All => true,
        SearchFilter::App => provider.id() == "builtin.apps",
        SearchFilter::Plugin => matches!(provider.id(), "builtin.system" | "builtin.scripts"),
        SearchFilter::Folder => provider.id() == "builtin.apps",
        _ => provider.supports_file_filters(),
    }
}

pub(crate) fn split_first_token(s: &str) -> (&str, &str) {
    if let Some(idx) = s.find(char::is_whitespace) {
        (&s[..idx], s[idx..].trim_start())
    } else {
        (s, "")
    }
}
