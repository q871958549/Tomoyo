//! Query dispatch, filter sidebar counts & preview hydration for Linux `AppCore`.

use crate::linux::shell_state::AppCore;
use crate::renderer::{
    clipboard_sidebar_tabs, compute_filter_counts, is_clipboard_mode_query, item_matches_filter,
    should_show_filter_sidebar, FOOTER_HEIGHT_DIP, HEADER_HEIGHT_DIP, MAX_WINDOW_WIDTH_DIP,
    MIN_WINDOW_WIDTH_DIP, SIDEBAR_WIDTH_DIP,
};
use std::sync::atomic::Ordering;
use tomoyo_core::Lang;
use tomoyo_protocol::{
    build_visible_filter_tabs_ordered, AttachedContext, ClipboardSnapshot, ResultItem, SearchFilter,
    VisibleFilterTab,
};

pub(super) use crate::linux::shell_query_render::spawn_query_worker;

pub(super) struct QueryJob {
    pub query: String,
    pub generation: u64,
    pub clipboard: Option<ClipboardSnapshot>,
    pub attached: Option<AttachedContext>,
    pub filter: SearchFilter,
    pub immediate: bool,
}

impl AppCore {
    pub(super) fn visible_filter_tabs(&self) -> Vec<VisibleFilterTab> {
        let zh = self.lang == Lang::Zh;
        if is_clipboard_mode_query(&self.current_query) {
            return clipboard_sidebar_tabs(zh);
        }
        self.config
            .read()
            .map(|c| {
                build_visible_filter_tabs_ordered(
                    zh,
                    &c.hidden_builtin_filters,
                    &c.custom_filters,
                    &c.filter_tab_order,
                )
            })
            .unwrap_or_else(|_| build_visible_filter_tabs_ordered(zh, &[], &[], &[]))
    }

    pub(super) fn is_preview_visible(&self) -> bool {
        self.preview_enabled
            && !self.results.is_empty()
            && !self.action_menu_open
            && (self.cached_preview.is_some()
                || self.results.get(self.selected).is_some_and(|i| i.preview.is_some()))
    }

    pub(super) fn is_filter_bar_visible(&self) -> bool {
        should_show_filter_sidebar(
            self.show_filter_bar,
            self.attached.is_some(),
            &self.current_query,
            self.active_filter,
            self.results.len(),
        )
    }

    pub(super) fn set_active_filter(&mut self, filter: SearchFilter) {
        if self.active_filter == filter {
            return;
        }
        self.active_filter = filter;
        self.selected = 0;
        self.scroll_offset = 0;
        self.hovered = None;
        self.action_menu_open = false;
        if filter != SearchFilter::All
            && !crate::renderer::is_clipboard_mode_query(&self.current_query)
            && let Some(stripped) = self.router.strip_non_file_dedicated_prefix(&self.current_query)
        {
            self.set_query_text(&stripped);
            return;
        }
        self.dispatch_query_inner(true);
    }

    pub(super) fn desired_width_dip(&self) -> i32 {
        self.list_width_dip.clamp(MIN_WINDOW_WIDTH_DIP, MAX_WINDOW_WIDTH_DIP)
    }

    pub(super) fn list_bounds_dip(&self, w_dip: f32) -> (f32, f32) {
        let lx0 = if self.is_filter_bar_visible() { SIDEBAR_WIDTH_DIP } else { 0.0 };
        let avail_w = (w_dip - lx0).max(320.0);
        let list_w = if self.is_preview_visible() && avail_w >= 540.0 {
            let pw = (self.preview_width_dip as f32).clamp(220.0, (avail_w * 0.46).max(220.0));
            (avail_w - pw).max(320.0)
        } else {
            avail_w
        };
        (lx0, lx0 + list_w)
    }

    pub(super) fn desired_height_dip(&self) -> i32 {
        if let Some(h) = self.custom_height_dip {
            return h.clamp(HEADER_HEIGHT_DIP + FOOTER_HEIGHT_DIP, 1080);
        }
        if self.is_filter_bar_visible() {
            return HEADER_HEIGHT_DIP
                + 8
                + (self.max_visible_rows as i32) * self.typography.row_height_dip()
                + FOOTER_HEIGHT_DIP;
        }
        let rows = self.results.len().min(self.max_visible_rows) as i32;
        if rows == 0 {
            HEADER_HEIGHT_DIP + FOOTER_HEIGHT_DIP
        } else {
            let min_preview_rows = if self.is_preview_visible() { 5 } else { 0 };
            let content_h = crate::renderer::row_style::compact_content_height_dip(
                &self.results, self.typography.row_height_dip(), self.max_visible_rows, min_preview_rows,
            );
            HEADER_HEIGHT_DIP + 8 + content_h + FOOTER_HEIGHT_DIP
        }
    }

    pub(super) fn active_mode_badge(&self) -> Option<&'static str> {
        let q = self.current_query.trim_start();
        if q.starts_with("cb ") || q.eq_ignore_ascii_case("cb") { Some("剪贴板") }
        else if q.starts_with("f ") { Some("文件搜索") }
        else if q.starts_with("tr ") { Some("翻译") }
        else if q.starts_with(':') { Some("系统指令") }
        else { None }
    }

    pub(super) fn attached_capsule_label(&self) -> Option<String> {
        self.attached.as_ref().map(|a| match a {
            AttachedContext::Image { width, height, .. } => format!("🖼 {width}×{height}"),
            AttachedContext::Files { paths } => format!("📎 {} 项文件", paths.len()),
        })
    }

    pub(super) fn dispatch_query(&mut self) {
        self.dispatch_query_inner(false);
    }

    fn dispatch_query_inner(&mut self, immediate: bool) {
        let qgen = self.router.next_generation();
        let batch = self.router.search_fast(
            &self.current_query,
            qgen,
            30,
            self.last_clip_snapshot.clone(),
            self.attached.clone(),
            self.active_filter,
        );
        if immediate && batch.run_slow_ipc && batch.items.is_empty() {
            let tabs = self.visible_filter_tabs();
            let cached: Vec<ResultItem> = if self.cached_all_query == self.current_query {
                self.cached_all_results
                    .iter()
                    .filter(|it| item_matches_filter(it, self.active_filter, &tabs))
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            if cached.is_empty() {
                self.results.clear();
                self.selected = 0;
                self.scroll_offset = 0;
                self.cached_preview_id = None;
                self.cached_preview = None;
                self.invalidate();
            } else {
                self.apply_results(cached);
            }
        } else {
            self.apply_results(batch.items);
        }
        if batch.run_slow_ipc {
            self.query_in_flight.fetch_add(1, Ordering::AcqRel);
            if self
                .query_tx
                .send(QueryJob {
                    query: self.current_query.clone(),
                    generation: qgen,
                    clipboard: self.last_clip_snapshot.clone(),
                    attached: self.attached.clone(),
                    filter: self.active_filter,
                    immediate,
                })
                .is_err()
            {
                self.query_in_flight.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }

    pub(super) fn inject_context_clipboard_card(&mut self) {
        if self.ui.is_null()
            || !self.current_query.trim().is_empty()
            || self.active_filter != SearchFilter::All
            || self.attached.is_some()
        {
            return;
        }
        let Ok(cfg) = self.config.read().map(|c| c.clone()) else {
            return;
        };
        let now_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let has_img = crate::actions::clipboard_has_image();
        let mut idx = 0usize;
        if let Some(card) = crate::context_card::build_context_card(
            self.last_clip_snapshot.as_ref(),
            has_img,
            now_unix,
            &cfg,
            self.lang,
        ) && !self.results.iter().any(|r| r.id == card.id)
        {
            self.results.insert(0, card);
            idx = 1;
        }
        if let Some(guide) = crate::context_card::build_onboarding_card(
            &cfg,
            self.router.is_first_run_frecency(),
            self.lang,
        ) && !self.results.iter().any(|r| r.id == guide.id)
        {
            self.results.insert(idx.min(self.results.len()), guide);
        }
        if self.results.len() > 16 {
            self.results.truncate(16);
        }
    }

    pub(super) fn apply_results(&mut self, items: Vec<ResultItem>) {
        self.results = items;
        self.inject_context_clipboard_card();
        if self.selected >= self.results.len() {
            self.selected = 0;
        }
        self.scroll_offset = 0;
        let tabs = self.visible_filter_tabs();
        if is_clipboard_mode_query(&self.current_query) {
            self.filter_counts = None;
        } else if self.active_filter == SearchFilter::All {
            self.counts_query = self.current_query.clone();
            self.filter_counts = Some(compute_filter_counts(&self.results, &tabs));
            self.cached_all_query = self.current_query.clone();
            self.cached_all_results = self.results.clone();
        } else if self.counts_query != self.current_query {
            self.filter_counts = None;
        }
        self.cached_preview_id = None;
        self.refresh_selected_preview();
        self.resize_to_fit();
        self.invalidate();
    }

    pub(super) fn refresh_selected_preview(&mut self) {
        if !self.preview_enabled {
            self.preview_loader.cancel_all();
            self.cached_preview_id = None;
            self.cached_preview = None;
            return;
        }
        let Some(item) = self.results.get(self.selected) else {
            self.cached_preview = None;
            return;
        };
        if let Some(pr) = self.preview_loader.drain_latest()
            && pr.item_id == item.id
        {
            self.cached_preview = Some(pr.preview);
            self.cached_preview_id = Some(item.id.clone());
            return;
        }
        if self.cached_preview_id.as_deref() == Some(&item.id) {
            return;
        }
        self.cached_preview = item.preview.as_ref().map(|spec| {
            self.preview_loader
                .resolve_or_enqueue(&item.id, spec, self.lang)
                .unwrap_or_else(|| crate::preview_loader::pending_preview_placeholder(item, self.lang))
        });
        self.cached_preview_id = Some(item.id.clone());
    }
}
