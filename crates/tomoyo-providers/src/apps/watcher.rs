//! Kernel-blocked incremental directory watcher with noise filtering & trailing-edge debounce.
//!
//! Spends 0% CPU when idle by sleeping inside `WaitForMultipleObjects` / `poll()`, ignoring
//! `.tmp`/`.log`/`.crdownload` churn and coalescing rapid bursts over a quiet window.

#[cfg(windows)]
mod win_impl {
    use super::super::watcher_filter::{is_noise_rel_path, DEBOUNCE_MAX_WAIT_MS, DEBOUNCE_QUIET_MS};
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadDirectoryChangesW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
        FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
        FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_INFORMATION, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
    use windows::Win32::System::Threading::{
        CreateEventW, ResetEvent, SetEvent, WaitForMultipleObjects, INFINITE,
    };

    const WATCH_FLAGS: windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE =
        windows::Win32::Storage::FileSystem::FILE_NOTIFY_CHANGE(
            FILE_NOTIFY_CHANGE_FILE_NAME.0
                | FILE_NOTIFY_CHANGE_DIR_NAME.0
                | FILE_NOTIFY_CHANGE_LAST_WRITE.0,
        );

    struct WatchSlot {
        dir_handle: HANDLE,
        event: HANDLE,
        overlapped: OVERLAPPED,
        buf: [u32; 1024],
        armed: bool,
    }

    impl WatchSlot {
        fn open(dir: &Path) -> Option<Box<Self>> {
            let wide: Vec<u16> = dir.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
            let dir_handle = unsafe {
                CreateFileW(
                    PCWSTR(wide.as_ptr()),
                    FILE_LIST_DIRECTORY.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                    None,
                )
                .ok()?
            };
            let Ok(event) = (unsafe { CreateEventW(None, true, false, None) }) else {
                unsafe { let _ = CloseHandle(dir_handle); }
                return None;
            };
            let mut slot = Box::new(Self {
                dir_handle,
                event,
                overlapped: unsafe { std::mem::zeroed() },
                buf: [0u32; 1024],
                armed: false,
            });
            if slot.arm() {
                Some(slot)
            } else {
                None
            }
        }

        fn arm(&mut self) -> bool {
            unsafe {
                let _ = ResetEvent(self.event);
                self.overlapped = std::mem::zeroed();
                self.overlapped.hEvent = self.event;
                let res = ReadDirectoryChangesW(
                    self.dir_handle,
                    self.buf.as_mut_ptr().cast::<c_void>(),
                    (self.buf.len() * 4) as u32,
                    true,
                    WATCH_FLAGS,
                    None,
                    Some(&mut self.overlapped),
                    None,
                );
                self.armed =
                    res.is_ok() || res.as_ref().is_err_and(|e| e.code() == ERROR_IO_PENDING.to_hresult());
                self.armed
            }
        }
    }

    impl Drop for WatchSlot {
        fn drop(&mut self) {
            unsafe {
                if self.armed && !self.dir_handle.is_invalid() {
                    let mut bytes = 0u32;
                    if CancelIoEx(self.dir_handle, Some(&self.overlapped)).is_ok() {
                        let _ = GetOverlappedResult(self.dir_handle, &self.overlapped, &mut bytes, true);
                    }
                    self.armed = false;
                }
                if !self.event.is_invalid() {
                    let _ = CloseHandle(self.event);
                }
                if !self.dir_handle.is_invalid() {
                    let _ = CloseHandle(self.dir_handle);
                }
            }
        }
    }

    fn parse_notify_has_relevant(buf: &[u32], bytes: usize) -> bool {
        if bytes == 0 {
            return true;
        }
        let raw = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes.min(buf.len() * 4)) };
        let hdr_size = std::mem::size_of::<FILE_NOTIFY_INFORMATION>();
        let mut off = 0usize;
        while off + hdr_size <= raw.len() {
            let info = unsafe { &*(raw.as_ptr().add(off).cast::<FILE_NOTIFY_INFORMATION>()) };
            let name_bytes = info.FileNameLength as usize;
            let name_start = off + std::mem::offset_of!(FILE_NOTIFY_INFORMATION, FileName);
            if name_start + name_bytes <= raw.len() {
                let utf16: Vec<u16> = raw[name_start..name_start + name_bytes]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                let rel = String::from_utf16_lossy(&utf16);
                if !is_noise_rel_path(&rel) {
                    return true;
                }
            } else {
                return true;
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            let next = off + info.NextEntryOffset as usize;
            if next <= off || next >= raw.len() {
                break;
            }
            off = next;
        }
        false
    }

    pub struct AppDirWatcher {
        stop_event: HANDLE,
        worker: Option<JoinHandle<()>>,
    }

    unsafe impl Send for AppDirWatcher {}
    unsafe impl Sync for AppDirWatcher {}

    impl AppDirWatcher {
        pub fn start<F>(dirs: Vec<PathBuf>, on_change: F) -> Option<Self>
        where
            F: Fn() + Send + Sync + 'static,
        {
            if dirs.is_empty() {
                return None;
            }
            let stop_event = unsafe { CreateEventW(None, true, false, None).ok()? };
            let stop_raw = stop_event.0 as usize;
            let cb = Arc::new(on_change);
            let worker = std::thread::Builder::new()
                .name("tomoyo-apps-watcher".into())
                .spawn(move || {
                    let stop = HANDLE(stop_raw as *mut c_void);
                    let mut slots: Vec<Box<WatchSlot>> = dirs
                        .into_iter()
                        .filter(|d| d.is_dir())
                        .take(32)
                        .filter_map(|d| WatchSlot::open(&d))
                        .collect();
                    if slots.is_empty() {
                        return;
                    }
                    let mut handles: Vec<HANDLE> = Vec::with_capacity(slots.len() + 1);
                    handles.push(stop);
                    for s in &slots {
                        handles.push(s.event);
                    }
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
                                ceiling.duration_since(now).as_millis().clamp(1, u32::MAX as u128) as u32
                            }
                            _ => INFINITE,
                        };

                        let wait = unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) };
                        if wait == WAIT_TIMEOUT {
                            if debounce_deadline.take().is_some() {
                                pending_since = None;
                                cb();
                            }
                            continue;
                        }
                        let idx = wait.0.saturating_sub(WAIT_OBJECT_0.0) as usize;
                        if idx == 0 || idx >= handles.len() {
                            break;
                        }
                        let slot = &mut slots[idx - 1];
                        let mut bytes = 0u32;
                        let ok = unsafe {
                            GetOverlappedResult(slot.dir_handle, &slot.overlapped, &mut bytes, false).is_ok()
                        };
                        slot.armed = false;
                        let relevant = if ok {
                            parse_notify_has_relevant(&slot.buf, bytes as usize)
                        } else {
                            true
                        };
                        let _ = slot.arm();
                        if relevant {
                            let hit = Instant::now();
                            pending_since.get_or_insert(hit);
                            debounce_deadline = Some(hit + quiet);
                        }
                    }
                })
                .ok();

            Some(Self { stop_event, worker })
        }
    }

    impl Drop for AppDirWatcher {
        fn drop(&mut self) {
            if !self.stop_event.is_invalid() {
                unsafe { let _ = SetEvent(self.stop_event); }
            }
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
            if !self.stop_event.is_invalid() {
                unsafe { let _ = CloseHandle(self.stop_event); }
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "watcher_linux.rs"]
mod win_impl;

#[cfg(all(not(windows), not(target_os = "linux")))]
mod win_impl {
    use std::path::PathBuf;
    pub struct AppDirWatcher;
    impl AppDirWatcher {
        pub fn start<F>(_dirs: Vec<PathBuf>, _on_change: F) -> Option<Self>
        where
            F: Fn() + Send + Sync + 'static,
        {
            None
        }
    }
}

pub use win_impl::AppDirWatcher;
