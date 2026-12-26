//! Linux Cairo/SDF launcher frame paint & background query worker.

use crate::linux::ipc::schedule_on_ui;
use crate::linux::shell_query::QueryJob;
use crate::linux::shell_state::{with_current_core, AppCore};
use crate::renderer::{compute_filter_counts, RenderState};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tomoyo_core::{QueryRouter, UpdateStatus};
use tomoyo_protocol::SearchFilter;

impl AppCore {
    pub(super) fn self_test_paint(&mut self, query: &str) -> usize {
        self.current_query = query.to_string();
        let qgen = self.router.next_generation();
        self.results = self.router.search_with_filter(
            query,
            qgen,
            20,
            self.last_clip_snapshot.clone(),
            self.attached.clone(),
            self.active_filter,
        );
        self.selected = 0;
        let tabs = self.visible_filter_tabs();
        self.filter_counts = (self.active_filter == SearchFilter::All)
            .then(|| compute_filter_counts(&self.results, &tabs));
        self.hovered = (self.results.len() > 1).then_some(1);
        self.cached_preview_id = None;
        self.refresh_selected_preview();
        let count = self.results.len();
        let (w, h) = (self.desired_width_dip(), self.desired_height_dip());
        self.render_internal(None, w, h);
        count
    }

    pub(super) fn render_with_cr(&mut self, cr: *mut c_void, w: i32, h: i32) {
        self.render_internal(Some(cr), w, h);
    }

    fn render_internal(&mut self, cr: Option<*mut c_void>, w: i32, h: i32) {
        let tabs = self.visible_filter_tabs();
        let badge = self.active_mode_badge();
        let cap = self.attached_capsule_label();
        let toast_str = self
            .toast
            .as_ref()
            .filter(|(_, exp)| Instant::now() < *exp)
            .map(|(s, _)| s.as_str());
        let upd_badge = match self.updater.snapshot() {
            UpdateStatus::Available { release, .. } => Some(format!("发现 v{}", release.version)),
            _ => None,
        };
        let state = RenderState {
            lang: self.lang,
            theme: self.theme,
            query: &self.current_query,
            hovered_logo: self.hovered_logo,
            mode_badge: badge,
            attached_capsule: cap.as_deref(),
            update_badge: upd_badge.as_deref(),
            filter_bar_visible: self.is_filter_bar_visible(),
            filter_bar_wrap: false,
            filter_tabs: &tabs,
            active_filter: self.active_filter,
            hovered_filter: self.hovered_filter,
            hovered_overflow: false,
            filter_counts: self.filter_counts.as_ref(),
            filter_pill_override: None,
            sidebar_scroll: self.sidebar.scroll,
            hovered_add_tag: self.sidebar.hovered_add_tag,
            sidebar_drag: self.sidebar_drag_visual(),
            typography: &self.typography,
            items: &self.results,
            selected: self.selected,
            hovered: self.hovered,
            launching_row: self.launching_row,
            scroll_offset: self.scroll_offset,
            scrollbar_visual: self.scrollbar_visual(),
            max_visible_rows: self.max_visible_rows,
            preview_width_dip: self.preview_width_dip,
            action_menu_open: self.action_menu_open,
            selected_action: self.selected_action,
            inline_dock_active: false,
            preview: self.cached_preview.as_ref(),
            everything_status: Some(if self.everything_ok {
                "fd / plocate 就绪"
            } else {
                "未安装 fd/plocate"
            }),
            toast: toast_str,
            dpi_scale: self.dpi_scale,
        };
        let has_preedit = !self.ui.is_null()
            && unsafe { crate::linux::tomoyo_linux_entry_has_preedit(self.ui) != 0 };
        self.renderer.set_placeholder((self.current_query.is_empty() && !has_preedit).then(|| {
            self.lang.pick(
                "搜索应用、文件 (f )、计算、网页 (g/bd )、工作流 (flow )…",
                "Search apps, files (f ), calc, web (g ), flows (flow )…",
            )
        }));
        match cr {
            Some(c) => self.renderer.paint_cairo(c, w, h, &state),
            None => self.renderer.paint_offscreen_for_test(w, h, &state),
        }
    }
}

pub(super) fn spawn_query_worker(
    router: Arc<QueryRouter>,
    rx: Receiver<QueryJob>,
    in_flight: Arc<AtomicUsize>,
) {
    let _ = std::thread::Builder::new().name("tomoyo-query-worker".into()).spawn(move || {
        let mut pending: Option<QueryJob> = None;
        loop {
            let mut job = match pending.take() {
                Some(j) => j,
                None => match rx.recv() {
                    Ok(j) => j,
                    Err(_) => break,
                },
            };
            let mut dropped = 0usize;
            while let Ok(newer) = rx.try_recv() {
                job = newer;
                dropped += 1;
            }
            if dropped > 0 {
                in_flight.fetch_sub(dropped, Ordering::Release);
            }
            if router.is_stale(job.generation) {
                in_flight.fetch_sub(1, Ordering::Release);
                continue;
            }
            if !job.immediate {
                match rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(newer) => {
                        pending = Some(newer);
                        in_flight.fetch_sub(1, Ordering::Release);
                        continue;
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => {
                        in_flight.fetch_sub(1, Ordering::Release);
                        break;
                    }
                }
            }
            if !router.is_stale(job.generation) {
                let batch = router.search_fast(
                    &job.query,
                    job.generation,
                    30,
                    job.clipboard,
                    job.attached,
                    job.filter,
                );
                if batch.run_slow_ipc {
                    let merged = router.search_slow_and_merge(batch, 30);
                    let qgen = job.generation;
                    schedule_on_ui(move || {
                        with_current_core(|st| {
                            if !st.router.is_stale(qgen) {
                                st.apply_results(merged);
                            }
                        })
                    });
                }
            }
            in_flight.fetch_sub(1, Ordering::Release);
        }
    });
}
