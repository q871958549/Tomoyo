//! Native Windows region screen recording coordinator (`tomoyo-capture.exe`).
//!
//! Captures the chosen physical-pixel rectangle via a reusable GDI DIB (`+0` GDI leaks) with
//! optional cursor compositing, encodes MP4 (Media Foundation H.264 + WASAPI AAC) or GIF89a
//! (pure-Rust Median-Cut + dirty-rect LZW), and drives the floating `WDA_EXCLUDEFROMCAPTURE` HUD.

#![cfg(windows)]

use crate::export::{default_save_dir, local_timestamp_compact};
use crate::screen::ScreenRect;
use crate::win_record_audio::WinAudioMixer;
use crate::win_record_gif::GifEncoder;
use crate::win_record_grab::ScreenGrabber;
use crate::win_record_hud::run_recording_hud_loop;
use crate::win_record_hud_draw::copy_file_to_clipboard;
use crate::win_record_mf::MfMp4Writer;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    CreateEventW, OpenEventW, SetEvent, EVENT_MODIFY_STATE,
};

const STOP_EVENT_NAME: windows::core::PCWSTR = w!("Local\\TomoyoCaptureStopRec");

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RecFormat {
    Mp4,
    Gif,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RecAudio {
    None,
    System,
    Mic,
    Both,
}

pub struct RecordRequest {
    pub screen_x: i32,
    pub screen_y: i32,
    pub width: i32,
    pub height: i32,
    pub format: RecFormat,
    pub fps: u8,
    pub audio: RecAudio,
    pub include_cursor: bool,
    pub save_dir: String,
}

pub(crate) struct SharedRecState {
    pub mode: AtomicU8, // 0=rec, 1=paused, 2=saving, 3=done, 4=error/cancelled
    pub frames: AtomicU64,
    pub bytes: AtomicU64,
    pub stop_requested: AtomicBool,
    pub discard_on_stop: AtomicBool,
    pub final_path: Mutex<Option<PathBuf>>,
    pub status_note: Mutex<Option<String>>,
    pub copied_flash: AtomicBool,
}

/// If another `tomoyo-capture.exe` recording session is active, signals it to finish & save.
pub fn try_stop_active_recording() -> bool {
    unsafe {
        if let Ok(h) = OpenEventW(EVENT_MODIFY_STATE, false, STOP_EVENT_NAME)
            && !h.is_invalid()
        {
            let _ = SetEvent(h);
            let _ = CloseHandle(h);
            return true;
        }
    }
    false
}

pub fn run_screen_recording(mut req: RecordRequest) {
    req.width = (req.width & !1).max(2);
    req.height = (req.height & !1).max(2);
    req.fps = match req.fps {
        0..=20 => 15,
        21..=45 => 30,
        _ => 60,
    };

    let stop_event: HANDLE = unsafe {
        CreateEventW(None, true, false, STOP_EVENT_NAME).unwrap_or(HANDLE::default())
    };
    let shared = Arc::new(SharedRecState {
        mode: AtomicU8::new(0),
        frames: AtomicU64::new(0),
        bytes: AtomicU64::new(0),
        stop_requested: AtomicBool::new(false),
        discard_on_stop: AtomicBool::new(false),
        final_path: Mutex::new(None),
        status_note: Mutex::new(None),
        copied_flash: AtomicBool::new(false),
    });

    let ts = local_timestamp_compact(false);
    let ext = if req.format == RecFormat::Gif { "gif" } else { "mp4" };
    let out_path = default_save_dir(&req.save_dir).join(format!("Tomoyo_{ts}.{ext}"));
    let rect = ScreenRect { x: req.screen_x, y: req.screen_y, w: req.width, h: req.height };

    let sh_bg = Arc::clone(&shared);
    let path_bg = out_path.clone();
    let format = req.format;
    let fps = req.fps;
    let audio = req.audio;
    let include_cursor = req.include_cursor;

    let worker = std::thread::Builder::new()
        .name("tomoyo-win-rec".into())
        .spawn(move || {
            let res = match format {
                RecFormat::Mp4 => record_mp4_loop(rect, fps, audio, include_cursor, &path_bg, &sh_bg),
                RecFormat::Gif => record_gif_loop(rect, fps, include_cursor, &path_bg, &sh_bg),
            };
            if sh_bg.discard_on_stop.load(Ordering::Acquire) {
                let _ = std::fs::remove_file(&path_bg);
                sh_bg.mode.store(4, Ordering::Release);
                return;
            }
            match res {
                Ok(sz) => {
                    sh_bg.bytes.store(sz, Ordering::Relaxed);
                    if copy_file_to_clipboard(&path_bg).is_ok() {
                        sh_bg.copied_flash.store(true, Ordering::Relaxed);
                    }
                    if let Ok(mut fp) = sh_bg.final_path.lock() {
                        *fp = Some(path_bg);
                    }
                    sh_bg.mode.store(3, Ordering::Release);
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&path_bg);
                    if let Ok(mut note) = sh_bg.status_note.lock() {
                        *note = Some(e);
                    }
                    sh_bg.mode.store(4, Ordering::Release);
                }
            }
        })
        .ok();

    run_recording_hud_loop(rect, shared, worker, stop_event);

    if !stop_event.is_invalid() {
        unsafe { let _ = CloseHandle(stop_event); }
    }
}

fn record_mp4_loop(
    rect: ScreenRect,
    fps: u8,
    audio_mode: RecAudio,
    include_cursor: bool,
    out_path: &Path,
    shared: &Arc<SharedRecState>,
) -> Result<u64, String> {
    let mut grabber = ScreenGrabber::new(rect.x, rect.y, rect.w, rect.h)?;
    let mut audio_cap = match audio_mode {
        RecAudio::None => None,
        RecAudio::System => WinAudioMixer::start(true, false),
        RecAudio::Mic => WinAudioMixer::start(false, true),
        RecAudio::Both => WinAudioMixer::start(true, true),
    };
    let audio_rate = audio_cap.as_ref().map(WinAudioMixer::sample_rate);
    let mut writer = MfMp4Writer::create(out_path, rect.w as u32, rect.h as u32, fps, audio_rate)?;
    if !writer.has_audio() {
        audio_cap = None;
    }

    let frame_period = Duration::from_nanos(1_000_000_000 / (fps as u64).max(1));
    let frame_hns = 10_000_000i64 / (fps as i64).max(1);
    let mut next_tick = Instant::now();
    let mut active_elapsed = Duration::ZERO;
    let mut segment_start: Option<Instant> = None;
    let mut last_pts_hns = -1i64;
    let mut audio_written_frames = 0i64;
    let mut pcm_buf: Vec<i16> = Vec::with_capacity(4096);
    let mut stat_tick = 0u32;

    while !shared.stop_requested.load(Ordering::Acquire) {
        let paused = shared.mode.load(Ordering::Acquire) == 1;
        if let Some(ac) = audio_cap.as_mut() {
            pcm_buf.clear();
            ac.drain_mixed_pcm16(&mut pcm_buf, paused);
            if !paused && !pcm_buf.is_empty() {
                let rate = ac.sample_rate();
                let ts_hns = (audio_written_frames * 10_000_000) / (rate as i64);
                let _ = writer.write_audio_pcm16(&pcm_buf, ts_hns, rate);
                audio_written_frames += (pcm_buf.len() / 2) as i64;
            }
        }
        if paused {
            if let Some(t0) = segment_start.take() {
                active_elapsed += Instant::now().saturating_duration_since(t0);
            }
        } else {
            let seg = *segment_start.get_or_insert_with(Instant::now);
            let elapsed_now = active_elapsed + Instant::now().saturating_duration_since(seg);
            let bgra = grabber.grab(include_cursor);
            let raw_pts = (elapsed_now.as_nanos() / 100) as i64;
            let pts_hns = if last_pts_hns < 0 { 0 } else { raw_pts.max(last_pts_hns + 10_000) };
            writer.write_video_frame(bgra, (rect.w as usize) * 4, pts_hns, frame_hns)?;
            last_pts_hns = pts_hns;
            shared.frames.fetch_add(1, Ordering::Relaxed);
            stat_tick += 1;
            if stat_tick.is_multiple_of(12)
                && let Ok(meta) = std::fs::metadata(out_path)
            {
                shared.bytes.store(meta.len(), Ordering::Relaxed);
            }
        }
        next_tick += frame_period;
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
        } else if now.saturating_duration_since(next_tick) > frame_period * 4 {
            next_tick = now;
        }
    }

    if shared.discard_on_stop.load(Ordering::Acquire) {
        drop(writer);
        return Ok(0);
    }
    writer.finish()
}

fn record_gif_loop(
    rect: ScreenRect,
    fps: u8,
    include_cursor: bool,
    out_path: &Path,
    shared: &Arc<SharedRecState>,
) -> Result<u64, String> {
    let mut grabber = ScreenGrabber::new(rect.x, rect.y, rect.w, rect.h)?;
    let mut enc = GifEncoder::create(out_path, rect.w as u32, rect.h as u32)?;
    let eff_fps = fps.clamp(10, 30); // GIF centisecond timing caps smooth playback at <= 30fps
    let delay_cs = ((100u32 + eff_fps as u32 / 2) / eff_fps as u32).max(3) as u16;
    let frame_period = Duration::from_millis((delay_cs as u64) * 10);
    let mut next_tick = Instant::now();

    while !shared.stop_requested.load(Ordering::Acquire) {
        let paused = shared.mode.load(Ordering::Acquire) == 1;
        if !paused {
            let bgra = grabber.grab(include_cursor);
            enc.push_bgra_frame(bgra, delay_cs)?;
            shared.frames.fetch_add(1, Ordering::Relaxed);
            shared.bytes.store(enc.bytes_written(), Ordering::Relaxed);
        }
        next_tick += frame_period;
        let now = Instant::now();
        if next_tick > now {
            std::thread::sleep(next_tick - now);
        } else if now.saturating_duration_since(next_tick) > frame_period * 4 {
            next_tick = now;
        }
    }

    if shared.discard_on_stop.load(Ordering::Acquire) {
        drop(enc);
        return Ok(0);
    }
    enc.finish()
}
