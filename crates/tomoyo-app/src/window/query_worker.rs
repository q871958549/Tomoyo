//! Two-phase background search worker for the main launcher shell (instant in-memory results +
//! debounced slow IPC/Everything merge).

use super::{QueryJob, QueryOutcome, WM_APP_RESULTS_READY};
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;
use tomoyo_core::QueryRouter;
use tomoyo_protocol::SearchFilter;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub(super) fn spawn_query_worker(
    worker_router: Arc<QueryRouter>,
    hwnd_raw: usize,
    query_rx: Receiver<QueryJob>,
    result_tx: Sender<QueryOutcome>,
) {
    let _ = std::thread::Builder::new()
        .name("tomoyo-query-worker".into())
        .spawn(move || {
            let mut next_pending: Option<QueryJob> = None;
            loop {
                let mut job = match next_pending.take() {
                    Some(j) => j,
                    None => match query_rx.recv() {
                        Ok(j) => j,
                        Err(_) => break,
                    },
                };
                while let Ok(newer) = query_rx.try_recv() {
                    job = newer;
                }
                if worker_router.is_stale(job.generation) {
                    continue;
                }

                // Phase 1: Instant in-memory search (Apps/Calc/Web/System) -> post immediately
                let batch = worker_router.search_fast(
                    &job.query,
                    job.generation,
                    30,
                    job.clipboard,
                    job.attached,
                    job.filter,
                );
                if worker_router.is_stale(job.generation) {
                    continue;
                }

                if !batch.run_slow_ipc || !batch.items.is_empty() {
                    post_query_outcome(
                        hwnd_raw,
                        &result_tx,
                        QueryOutcome {
                            generation: job.generation,
                            items: batch.items.clone(),
                            is_partial: batch.run_slow_ipc,
                        },
                    );
                }

                if !batch.run_slow_ipc {
                    continue;
                }

                // Debounce slow IPC: 115ms for unprefixed global typing bursts, 25ms for dedicated `f ` / file tabs.
                let debounce_ms = if batch.effective_ctx.keyword.is_some()
                    || batch.effective_ctx.filter.is_file_only()
                    || batch.effective_ctx.filter == SearchFilter::Plugin
                {
                    25
                } else {
                    115
                };
                match query_rx.recv_timeout(Duration::from_millis(debounce_ms)) {
                    Ok(newer) => {
                        next_pending = Some(newer);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }

                if worker_router.is_stale(job.generation) {
                    continue;
                }
                let merged = worker_router.search_slow_and_merge(batch, 30);
                if worker_router.is_stale(job.generation) {
                    continue;
                }
                post_query_outcome(
                    hwnd_raw,
                    &result_tx,
                    QueryOutcome {
                        generation: job.generation,
                        items: merged,
                        is_partial: false,
                    },
                );
            }
        });
}

fn post_query_outcome(hwnd_raw: usize, tx: &Sender<QueryOutcome>, out: QueryOutcome) {
    if tx.send(out).is_ok() {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd_raw as *mut c_void)),
                WM_APP_RESULTS_READY,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}
