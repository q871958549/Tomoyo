//! Linux `inotify` directory watcher with noise filtering and trailing-edge debounce.

use super::super::watcher_filter::{
    parse_inotify_has_relevant, DEBOUNCE_MAX_WAIT_MS, DEBOUNCE_QUIET_MS,
};
use std::ffi::{c_char, c_int, c_short, c_void, CString};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[repr(C)]
#[derive(Clone, Copy)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

const POLLIN: c_short = 0x0001;
const IN_NONBLOCK: c_int = 0o0004000;
const IN_CLOEXEC: c_int = 0o2000000;
const IN_MODIFY: u32 = 0x0000_0002;
const IN_MOVED_FROM: u32 = 0x0000_0040;
const IN_MOVED_TO: u32 = 0x0000_0080;
const IN_CREATE: u32 = 0x0000_0100;
const IN_DELETE: u32 = 0x0000_0200;

unsafe extern "C" {
    fn inotify_init1(flags: c_int) -> c_int;
    fn inotify_add_watch(fd: c_int, pathname: *const c_char, mask: u32) -> c_int;
    fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
    fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    fn close(fd: c_int) -> c_int;
}

pub struct AppDirWatcher {
    stop_write_fd: c_int,
    worker: Option<JoinHandle<()>>,
}

impl AppDirWatcher {
    pub fn start<F>(dirs: Vec<PathBuf>, on_change: F) -> Option<Self>
    where
        F: Fn() + Send + Sync + 'static,
    {
        if dirs.is_empty() {
            return None;
        }
        let inotify_fd = unsafe { inotify_init1(IN_NONBLOCK | IN_CLOEXEC) };
        if inotify_fd < 0 {
            return None;
        }
        let mask = IN_CREATE | IN_DELETE | IN_MOVED_FROM | IN_MOVED_TO | IN_MODIFY;
        let mut watched = 0usize;
        for dir in dirs.into_iter().take(48) {
            if dir.is_dir()
                && let Ok(c_dir) = CString::new(dir.to_string_lossy().as_bytes())
                && unsafe { inotify_add_watch(inotify_fd, c_dir.as_ptr(), mask) } >= 0
            {
                watched += 1;
            }
        }
        if watched == 0 {
            unsafe { close(inotify_fd); }
            return None;
        }
        let mut pipe_fds = [-1 as c_int; 2];
        if unsafe { pipe2(pipe_fds.as_mut_ptr(), IN_NONBLOCK | IN_CLOEXEC) } != 0 {
            unsafe { close(inotify_fd); }
            return None;
        }
        let (stop_read, stop_write) = (pipe_fds[0], pipe_fds[1]);
        let cb = Arc::new(on_change);
        let worker = std::thread::Builder::new()
            .name("tomoyo-apps-inotify".into())
            .spawn(move || {
                let mut fds = [
                    PollFd { fd: stop_read, events: POLLIN, revents: 0 },
                    PollFd { fd: inotify_fd, events: POLLIN, revents: 0 },
                ];
                let mut buf = [0u8; 4096];
                let quiet = Duration::from_millis(DEBOUNCE_QUIET_MS);
                let max_wait = Duration::from_millis(DEBOUNCE_MAX_WAIT_MS);
                let mut pending_since: Option<Instant> = None;
                let mut debounce_deadline: Option<Instant> = None;
                loop {
                    let now = Instant::now();
                    let timeout_ms = match (pending_since, debounce_deadline) {
                        (Some(since), Some(dl)) => {
                            let ceiling = dl.min(since + max_wait);
                            if now >= ceiling {
                                pending_since = None;
                                debounce_deadline = None;
                                cb();
                                continue;
                            }
                            ceiling.duration_since(now).as_millis().clamp(1, i32::MAX as u128) as c_int
                        }
                        _ => -1,
                    };
                    fds[0].revents = 0;
                    fds[1].revents = 0;
                    let n = unsafe { poll(fds.as_mut_ptr(), fds.len(), timeout_ms) };
                    if n < 0 || (fds[0].revents & POLLIN) != 0 {
                        break;
                    }
                    if n == 0 {
                        if debounce_deadline.take().is_some() {
                            pending_since = None;
                            cb();
                        }
                        continue;
                    }
                    if (fds[1].revents & POLLIN) != 0 {
                        let mut relevant = false;
                        loop {
                            let bytes = unsafe {
                                read(inotify_fd, buf.as_mut_ptr().cast::<c_void>(), buf.len())
                            };
                            if bytes <= 0 {
                                break;
                            }
                            relevant |= parse_inotify_has_relevant(&buf[..bytes as usize]);
                        }
                        if relevant {
                            let hit = Instant::now();
                            pending_since.get_or_insert(hit);
                            debounce_deadline = Some(hit + quiet);
                        }
                    }
                }
                unsafe {
                    close(inotify_fd);
                    close(stop_read);
                }
            })
            .ok();
        Some(Self { stop_write_fd: stop_write, worker })
    }
}

impl Drop for AppDirWatcher {
    fn drop(&mut self) {
        if self.stop_write_fd >= 0 {
            let b: u8 = 1;
            unsafe {
                let _ = write(self.stop_write_fd, (&b as *const u8).cast::<c_void>(), 1);
                close(self.stop_write_fd);
            }
            self.stop_write_fd = -1;
        }
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}
