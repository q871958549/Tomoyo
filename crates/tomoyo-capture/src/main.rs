#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Ephemeral On-Demand Native Screenshot, Editable Vector Annotation, Color Picker,
//! Vertical/Horizontal Long Screenshot & Pin-to-Desktop (`tomoyo-capture.exe`).
//!
//! Zero-idle-RAM architecture: exits completely (0 MB) once copy/save/OCR/translate finishes,
//! or stays alive solely while a user-pinned desktop image window remains open.

mod annotate;
mod annotate_arrow;
mod annotate_geom;
mod annotate_interact;
mod annotate_render;
#[cfg(any(windows, target_os = "linux"))]
mod capture_selftest;
mod export;
#[cfg(windows)]
mod export_clipboard;
#[cfg(any(windows, target_os = "linux"))]
mod export_handoff;
mod image_merge;
mod image_merge_cli;
#[cfg(target_os = "linux")]
mod linux_clip;
#[cfg(target_os = "linux")]
mod linux_overlay;
#[cfg(target_os = "linux")]
mod linux_overlay_damage;
#[cfg(target_os = "linux")]
mod linux_overlay_draw;
#[cfg(target_os = "linux")]
mod linux_overlay_input;
#[cfg(target_os = "linux")]
mod linux_pin;
#[cfg(target_os = "linux")]
mod linux_pin_actions;
#[cfg(target_os = "linux")]
mod linux_pin_input;
#[cfg(target_os = "linux")]
mod linux_pin_wm;
#[cfg(target_os = "linux")]
mod linux_portal;
#[cfg(target_os = "linux")]
mod linux_rec_hud;
#[cfg(target_os = "linux")]
mod linux_record;
#[cfg(target_os = "linux")]
mod linux_record_export;
#[cfg(target_os = "linux")]
mod linux_scroll;
#[cfg(target_os = "linux")]
mod linux_scroll_input;
#[cfg(target_os = "linux")]
mod linux_scroll_render;
#[cfg(target_os = "linux")]
mod linux_scroll_session;
#[cfg(target_os = "linux")]
mod linux_scroll_worker;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod overlay_actions;
mod overlay_cursor;
mod overlay_draw;
#[cfg(windows)]
mod overlay_hud_labels;
mod overlay_icon_glyphs;
mod overlay_icons;
#[cfg(windows)]
mod overlay_ime;
#[cfg(windows)]
mod overlay_input;
#[cfg(windows)]
mod overlay_keys;
#[cfg(windows)]
mod overlay_text;
#[cfg(windows)]
mod overlay_text_editor;
mod overlay_toolbar;
mod overlay_toolbar_sub;
mod toolbar_compact;
#[cfg(windows)]
mod pin_actions;
#[cfg(windows)]
mod pin_card;
#[cfg(windows)]
mod pin_clipboard;
#[cfg(any(windows, target_os = "linux", test))]
mod pin_history;
#[cfg(windows)]
mod pin_input;
#[cfg(windows)]
mod pin_menu;
mod pin_ocr_render;
mod pin_ocr_select;
#[cfg(windows)]
mod pin_render;
mod pin_resample;
mod pin_resample_fx;
#[cfg(any(windows, target_os = "linux", test))]
mod pin_resize;
#[cfg(any(windows, target_os = "linux", test))]
mod pin_view;
#[cfg(windows)]
mod pin_window;
mod region_prefs;
mod save_dialog;
mod screen;
#[cfg(windows)]
mod screen_win;
mod snap_detect;
mod snap_motion;
#[cfg(windows)]
mod scroll_capture;
#[cfg(windows)]
mod scroll_hud;
#[cfg(windows)]
mod scroll_preview;
mod scroll_preview_core;
#[cfg(windows)]
mod scroll_state;
mod stitch;
mod stitch_match;
#[cfg(windows)]
mod win_record;
#[cfg(windows)]
mod win_record_audio;
#[cfg(windows)]
mod win_record_gif;
#[cfg(windows)]
mod win_record_grab;
#[cfg(windows)]
mod win_record_hud;
#[cfg(windows)]
mod win_record_hud_draw;
#[cfg(windows)]
mod win_record_mf;

#[cfg(windows)]
fn run_windows_main() {
    use export::load_png_as_bgra;
    use overlay::{run_capture_overlay, CaptureMode, CaptureOutcome};
    use pin_card::render_text_or_color_pin_card;
    use pin_clipboard::read_latest_clipboard_for_pin;
    use pin_window::{run_pin_window, run_pin_window_with_boxes};
    use screen::{capture_virtual_desktop, ScreenRect};
    use scroll_capture::{run_scroll_capture, ScrollOutcome};
    use std::path::Path;
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };

    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if image_merge_cli::try_run_merge_cli(&args) { return; }
    if args.iter().any(|a| a == "--self-test") {
        crate::capture_selftest::run_windows_self_test();
        return;
    }

    if args.iter().any(|a| a == "--toggle-pins") {
        region_prefs::broadcast_toggle_all_pins();
        return;
    }

    if args.iter().any(|a| a == "--reopen-last-pin") {
        if let Some(snap) = pin_history::pop_last_closed_pin() {
            let _ = pin_window::run_restored_pin_window(snap);
        }
        return;
    }

    if args.iter().any(|a| a == "--repeat-region")
        && let Some((ox, oy, saved)) = region_prefs::load_last_region()
        && let Ok(snap) = capture_virtual_desktop()
    {
        let rel = ScreenRect { x: ox + saved.x - snap.origin_x, y: oy + saved.y - snap.origin_y, w: saved.w, h: saved.h }
            .clamp_to(snap.width, snap.height);
        if rel.is_valid()
            && let Some((cw, ch, buf)) = snap.crop_bgra(rel)
        {
            let _ = export::copy_bgra_to_clipboard(cw, ch, &buf);
            return;
        }
    }

    if args.iter().any(|a| a == "--pin-clipboard") {
        let theme = tomoyo_core::CaptureRuntimePrefs::load().theme;
        if let Some(p) = read_latest_clipboard_for_pin(&theme) {
            let _ = run_pin_window_with_boxes(p.width, p.height, p.bgra, i32::MIN, i32::MIN, p.source_text, p.text_boxes);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--pin-text") {
        if let Some(txt) = args.get(pos + 1).map(|s| s.trim()).filter(|s| !s.is_empty()) {
            let theme = tomoyo_core::CaptureRuntimePrefs::load().theme;
            let scale = pin_clipboard::active_cursor_dpi_scale();
            if let Some(p) = render_text_or_color_pin_card(txt, &theme, scale) {
                let _ = run_pin_window_with_boxes(p.width, p.height, p.bgra, i32::MIN, i32::MIN, p.source_text, p.text_boxes);
            }
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--pin") {
        if let Some(p) = args.get(pos + 1) {
            let img_path = Path::new(p);
            let loaded = load_png_as_bgra(img_path)
                .ok()
                .or_else(|| tomoyo_core::image_master::decode_master_bgra(img_path).ok());
            if let Some((w, h, bgra)) = loaded {
                let _ = run_pin_window(w, h, bgra, i32::MIN, i32::MIN);
            }
        }
        return;
    }

    if win_record::try_stop_active_recording() {
        return;
    }

    let mode = if args.iter().any(|a| a == "--ocr") {
        CaptureMode::QuickOcr
    } else if args.iter().any(|a| a == "--translate") {
        CaptureMode::QuickTranslate
    } else if args.iter().any(|a| a == "--record") {
        CaptureMode::Record
    } else if args.iter().any(|a| a == "--scroll") {
        CaptureMode::ScrollLong
    } else {
        CaptureMode::Region
    };

    match run_capture_overlay(mode) {
        Ok(CaptureOutcome::Pin { width, height, bgra, screen_x, screen_y }) => {
            let _ = run_pin_window(width, height, bgra, screen_x, screen_y);
        }
        Ok(CaptureOutcome::ScrollLong { screen_x, screen_y, width, height, save_dir }) => {
            if let Ok(ScrollOutcome::Pin { width, height, bgra, screen_x, screen_y }) =
                run_scroll_capture(screen_x, screen_y, width, height, save_dir)
            {
                let _ = run_pin_window(width, height, bgra, screen_x, screen_y);
            }
        }
        Ok(CaptureOutcome::Record(req)) => {
            win_record::run_screen_recording(req);
        }
        _ => {}
    }
}

#[cfg(target_os = "linux")]
fn run_windows_main() {
    use export::load_png_as_bgra;
    use linux_clip::save_and_copy_dialog;
    use linux_overlay::{run_capture_overlay, CaptureMode, CaptureOutcome};
    use linux_pin::{read_latest_clipboard_for_pin, render_text_or_color_pin_card, run_pin_window};
    use screen::ScreenRect;

    let args: Vec<String> = std::env::args().skip(1).collect();
    if image_merge_cli::try_run_merge_cli(&args) { return; }
    if args.iter().any(|a| a == "--self-test") {
        crate::capture_selftest::run_linux_self_test();
        return;
    }

    if args.iter().any(|a| a == "--toggle-pins") {
        region_prefs::broadcast_toggle_all_pins();
        return;
    }

    if args.iter().any(|a| a == "--reopen-last-pin") {
        if let Some(snap) = pin_history::pop_last_closed_pin() {
            linux_pin::run_restored_pin_window(snap);
        }
        return;
    }

    if args.iter().any(|a| a == "--repeat-region")
        && let Some((ox, oy, saved)) = region_prefs::load_last_region()
        && let Ok(snap) = screen::capture_virtual_desktop()
    {
        let rel = ScreenRect { x: ox + saved.x - snap.origin_x, y: oy + saved.y - snap.origin_y, w: saved.w, h: saved.h }
            .clamp_to(snap.width, snap.height);
        if rel.is_valid()
            && let Some((cw, ch, buf)) = snap.crop_bgra(rel)
        {
            linux_clip::copy_or_notify(cw, ch, &buf);
            return;
        }
    }

    if args.iter().any(|a| a == "--pin-clipboard") {
        let theme = tomoyo_core::CaptureRuntimePrefs::load().theme;
        if let Some(p) = read_latest_clipboard_for_pin(&theme) {
            linux_pin::run_pin_window_with_boxes(p.width, p.height, p.bgra, i32::MIN, i32::MIN, p.source_text, p.text_boxes);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--pin-text")
        && let Some(txt) = args.get(pos + 1).map(|s| s.trim()).filter(|s| !s.is_empty())
    {
        let theme = tomoyo_core::CaptureRuntimePrefs::load().theme;
        let scale = linux_pin::active_monitor_metrics().4;
        if let Some(p) = render_text_or_color_pin_card(txt, &theme, scale) {
            linux_pin::run_pin_window_with_boxes(p.width, p.height, p.bgra, i32::MIN, i32::MIN, p.source_text, p.text_boxes);
        }
        return;
    }

    if let Some(pos) = args.iter().position(|a| a == "--pin")
        && let Some(path) = args.get(pos + 1)
    {
        let img_path = std::path::Path::new(path);
        let loaded = load_png_as_bgra(img_path)
            .ok()
            .or_else(|| tomoyo_core::image_master::decode_master_bgra(img_path).ok());
        if let Some((w, h, bgra)) = loaded {
            run_pin_window(w, h, bgra, i32::MIN, i32::MIN);
        }
        return;
    }

    let mode = if args.iter().any(|a| a == "--ocr") {
        CaptureMode::QuickOcr
    } else if args.iter().any(|a| a == "--translate") {
        CaptureMode::QuickTranslate
    } else if args.iter().any(|a| a == "--record") {
        if linux_record::try_stop_active_recording() { return; }
        CaptureMode::Record
    } else if args.iter().any(|a| a == "--scroll") {
        CaptureMode::ScrollLong
    } else {
        CaptureMode::Region
    };

    match run_capture_overlay(mode) {
        Ok(CaptureOutcome::SaveAs { width, height, bgra, save_dir }) => save_and_copy_dialog(&save_dir, width, height, &bgra),
        Ok(CaptureOutcome::Pin { width, height, bgra, screen_x, screen_y }) => run_pin_window(width, height, bgra, screen_x, screen_y),
        Ok(CaptureOutcome::ScrollLong(req)) => match linux_scroll::run_scroll_capture(req) {
            Ok(linux_scroll::ScrollOutcome::Pin { width, height, bgra, screen_x, screen_y }) => run_pin_window(width, height, bgra, screen_x, screen_y),
            Ok(linux_scroll::ScrollOutcome::SaveAs { width, height, bgra, save_dir }) => save_and_copy_dialog(&save_dir, width, height, &bgra),
            Ok(linux_scroll::ScrollOutcome::Done) => {}
            Err(e) => { let _ = std::process::Command::new("notify-send").args(["Tomoyo 长截图提示", &e]).spawn(); }
        },
        Ok(CaptureOutcome::Record(req)) => {
            if let Err(e) = linux_record::run_screen_recording(req) {
                let _ = std::process::Command::new("notify-send").args(["Tomoyo 录屏提示", &e]).spawn();
            }
        }
        Err(e) => { let _ = std::process::Command::new("notify-send").args(["Tomoyo 截图失败", &e]).spawn(); }
        _ => {}
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn run_windows_main() {
    eprintln!("tomoyo-capture requires Windows or Linux");
}

#[cfg(test)]
pub(crate) static PROCESS_GUI_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn main() {
    run_windows_main();
}
