//! Live Linux Wayland (`libpipewire-0.3` + `RemoteDesktop`) & X11 (`XTest`) scrolling capture.

use crate::export::copy_bgra_to_clipboard;
use crate::linux_scroll_input::{
    emit_auto_action, log_scroll_event, open_initial_source, query_cursor_if_x11,
    reopen_rd_or_screencast, CaptureSource,
};
use crate::linux_scroll_render::{
    build_hud_buttons, paint_linux_hud, paint_linux_preview, preview_target_dims, HudBtn,
    ScrollCmd, HUD_H, HUD_W,
};
use crate::linux_scroll_session::{drive_scroll_tick, AutoAction, AutoScrollState, ScrollSession};
use crate::screen::ScreenRect;
use crate::scroll_preview_core::{place_hud_outside, place_preview_outside};
use crate::stitch::ScrollAxis;
use std::ffi::{c_int, c_void};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

unsafe extern "C" {
    fn tomoyo_cap_scroll_borders_show(x: c_int, y: c_int, w: c_int, h: c_int, sw: c_int, sh: c_int, horiz: c_int, alert: c_int);
    fn tomoyo_cap_scroll_borders_set_tone(horiz: c_int, alert: c_int);
    fn tomoyo_cap_rec_borders_hide();
    fn tomoyo_cap_scroll_ui_monitor_metrics(x: c_int, y: c_int, w: c_int, h: c_int, sw: c_int, sh: c_int, olx: *mut c_int, oly: *mut c_int, olw: *mut c_int, olh: *mut c_int, omw: *mut c_int, omh: *mut c_int, osx: *mut f64, osy: *mut f64);
    fn tomoyo_cap_scroll_ui_run(reg_x: c_int, reg_y: c_int, reg_w: c_int, reg_h: c_int, sw: c_int, sh: c_int, hx: c_int, hy: c_int, hw: c_int, hh: c_int, pvis: c_int, px: c_int, py: c_int, pw: c_int, ph: c_int, ctx: *mut c_void, on_draw: unsafe extern "C" fn(*mut c_void, c_int, *mut c_void, c_int, c_int), on_mouse: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int) -> c_int, on_tick: unsafe extern "C" fn(*mut c_void) -> c_int);
    fn tomoyo_cap_scroll_ui_update_preview(vis: c_int, lx: c_int, ly: c_int, pw: c_int, ph: c_int);
    fn tomoyo_cap_scroll_ui_set_visible(hud_vis: c_int, prev_vis: c_int);
    fn tomoyo_cap_scroll_ui_get_hud_rect(ox: *mut c_int, oy: *mut c_int, ow: *mut c_int, oh: *mut c_int);
}

pub struct ScrollRequest { pub rect: ScreenRect, pub snap_w: i32, pub snap_h: i32, pub monitors: Vec<ScreenRect>, pub save_dir: String }
pub enum ScrollOutcome { Done, SaveAs { width: u32, height: u32, bgra: Vec<u8>, save_dir: String }, Pin { width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32 } }

struct SharedState {
    has_wayland: bool, session: ScrollSession, auto: AutoScrollState,
    preview_open: bool, preview_collapsed: bool, scroll_ratio: Option<f32>,
    latest_frame: Vec<u8>, mon_region: ScreenRect, mon_screen: ScreenRect, border_rect: ScreenRect,
    hud_rect: ScreenRect, prev_rect: Option<ScreenRect>, prev_overlaps: bool,
    dirty: bool, paused_worker: bool, stop_worker: bool,
}

impl SharedState {
    fn note_active(&self) -> bool { self.session.note.as_ref().is_some_and(|(_, t)| Instant::now() < *t) }
}

struct UiCtx {
    req: ScrollRequest, src: Arc<Mutex<CaptureSource>>, shared: Arc<Mutex<SharedState>>,
    need_rd_upgrade: Arc<AtomicBool>, hud_buf: Vec<u8>, prev_buf: Vec<u8>, buttons: [HudBtn; 8],
    hovered: Option<usize>, prev_toggle_rect: ScreenRect, last_border_state: (bool, bool),
    last_hud_vis: bool, last_pv_geom: (bool, i32, i32, i32, i32), last_hud_dot: u8,
    last_note_active: bool, outcome: ScrollOutcome,
}

fn finish_copy(ctx: &mut UiCtx) -> c_int {
    let sh = ctx.shared.lock().unwrap();
    let c = &sh.session.canvas;
    let _ = copy_bgra_to_clipboard(c.width, c.height, &c.bgra);
    let _ = Command::new("notify-send").args(["Tomoyo 长截图已复制", &format!("{}×{}（{}帧）", c.width, c.height, c.frames)]).spawn();
    ctx.outcome = ScrollOutcome::Done;
    1
}

fn current_hud_rect() -> ScreenRect {
    let (mut x, mut y, mut w, mut h) = (0, 0, HUD_W, HUD_H);
    unsafe { tomoyo_cap_scroll_ui_get_hud_rect(&mut x, &mut y, &mut w, &mut h); }
    ScreenRect { x, y, w, h }
}

fn compute_mon_metrics(rect: ScreenRect, snap_w: i32, snap_h: i32) -> (ScreenRect, ScreenRect, f64, f64) {
    let (mut lx, mut ly, mut lw, mut lh, mut mw, mut mh, mut sx, mut sy) = (0, 0, 0, 0, 1920, 1080, 1.0, 1.0);
    unsafe { tomoyo_cap_scroll_ui_monitor_metrics(rect.x, rect.y, rect.w, rect.h, snap_w, snap_h, &mut lx, &mut ly, &mut lw, &mut lh, &mut mw, &mut mh, &mut sx, &mut sy); }
    (ScreenRect { x: lx, y: ly, w: lw.max(16), h: lh.max(16) }, ScreenRect { x: 0, y: 0, w: mw.max(320), h: mh.max(240) }, sx, sy)
}

fn upgrade_to_remote_desktop(ctx: &mut UiCtx) {
    let req_snap = (ctx.req.snap_w, ctx.req.snap_h);
    let border_rect = { let mut sh = ctx.shared.lock().unwrap(); sh.paused_worker = true; sh.border_rect };
    unsafe { tomoyo_cap_scroll_ui_set_visible(0, 0); tomoyo_cap_rec_borders_hide(); }
    std::thread::sleep(std::time::Duration::from_millis(80));
    let out = { let mut s = ctx.src.lock().unwrap(); reopen_rd_or_screencast(&mut s, &ctx.req) };
    let (pvis, horiz, alert) = {
        let mut sh = ctx.shared.lock().unwrap();
        sh.paused_worker = false;
        if let Some((nfw, nfh)) = out.dims {
            if let Some(first) = out.first && (nfw, nfh) != (sh.session.frame_w, sh.session.frame_h) {
                let ax = sh.session.canvas.axis;
                sh.session = ScrollSession::new(ax, nfw, nfh, first.clone());
                sh.latest_frame = first;
            }
            if out.rd_ok {
                let (ax, reg) = (sh.session.canvas.axis, sh.mon_region);
                sh.auto.reset(ax, reg);
                sh.auto.enabled = true;
                sh.session.set_note("自动滚动中…", 2000);
            } else if let Some(e) = out.rd_err {
                sh.session.set_note(format!("未开启自动滚动: {e}"), 2600);
            } else {
                sh.session.set_note("未授予自动滚动权限 · 可手动滚", 2200);
            }
        } else if let Some(e) = out.err {
            log_scroll_event(&format!("upgrade_to_remote_desktop restore failed: {e}"));
            sh.session.set_note(format!("恢复采集失败: {e}"), 2400);
        }
        sh.dirty = true;
        (i32::from(sh.preview_open && !(sh.has_wayland && sh.prev_overlaps)), i32::from(sh.session.canvas.axis == ScrollAxis::Horizontal), i32::from(sh.session.is_alert_active()))
    };
    ctx.last_hud_vis = true;
    ctx.last_pv_geom.0 = pvis != 0;
    ctx.last_border_state = (horiz != 0, alert != 0);
    unsafe {
        tomoyo_cap_scroll_ui_set_visible(1, pvis);
        tomoyo_cap_scroll_borders_show(border_rect.x, border_rect.y, border_rect.w, border_rect.h, req_snap.0, req_snap.1, horiz, alert);
    }
}

unsafe extern "C" fn on_ui_draw(ctx_p: *mut c_void, win_id: c_int, cr: *mut c_void, w: c_int, h: c_int) {
    let ctx = unsafe { &mut *(ctx_p as *mut UiCtx) };
    let sh = ctx.shared.lock().unwrap();
    let is_light = sh.session.canvas.is_light_content();
    if win_id == 0 {
        let dot = if sh.session.is_alert_active() || sh.session.limit_hit { 2 } else if sh.auto.enabled { 1 } else { 0 };
        ctx.last_hud_dot = dot;
        ctx.buttons = build_hud_buttons(sh.session.canvas.axis, sh.auto.enabled, sh.preview_open && !sh.preview_collapsed, sh.session.canvas.can_undo());
        let msg = sh.session.note.as_ref().filter(|(_, t)| Instant::now() < *t).map(|(s, _)| s.clone()).unwrap_or_else(|| {
            let c = &sh.session.canvas;
            format!("{} · {}帧 · {}×{}", if c.axis == ScrollAxis::Vertical { "纵" } else { "横" }, c.frames, c.width, c.height)
        });
        drop(sh);
        paint_linux_hud(cr, w, h, &mut ctx.hud_buf, is_light, &msg, dot, &ctx.buttons, ctx.hovered);
    } else {
        paint_linux_preview(cr, w, h, &mut ctx.prev_buf, &sh.session.canvas, sh.preview_collapsed, sh.scroll_ratio, &mut ctx.prev_toggle_rect);
    }
}

unsafe extern "C" fn on_ui_mouse(ctx_p: *mut c_void, win_id: c_int, kind: c_int, x: c_int, y: c_int, arg: c_int) -> c_int {
    let ctx = unsafe { &mut *(ctx_p as *mut UiCtx) };
    if kind == 9 {
        let (ctrl, kv) = ((arg & (1 << 2)) != 0, x as u32);
        if ctrl && matches!(kv, 0x007A | 0x005A) { let mut sh = ctx.shared.lock().unwrap(); sh.session.undo(); sh.dirty = true; return 3; }
        if !ctrl && kv == 0x0020 { return execute_cmd(ctx, ScrollCmd::Auto); }
        if matches!(kv, 0xFF0D | 0xFF8D) { return finish_copy(ctx); }
        return 0;
    }
    if win_id == 1 {
        if kind == 6 {
            let mut sh = ctx.shared.lock().unwrap();
            if !sh.preview_collapsed {
                let next = (sh.scroll_ratio.unwrap_or(1.0) + if arg > 0 { -0.14 } else { 0.14 }).clamp(0.0, 1.0);
                sh.scroll_ratio = if next >= 0.985 { None } else { Some(next) };
                return 3;
            }
            return 0;
        }
        if kind == 1 && arg == 1 && ctx.prev_toggle_rect.contains(x, y) {
            let mut sh = ctx.shared.lock().unwrap();
            sh.preview_collapsed = !sh.preview_collapsed; sh.dirty = true; return 3;
        }
        return 0;
    }
    let hit = ctx.buttons.iter().position(|b| b.enabled && b.rect.contains(x, y));
    if kind == 5 { if ctx.hovered != hit { ctx.hovered = hit; return 3; } return 0; }
    if kind == 1 && arg == 1 {
        let Some(idx) = hit else { return 2; };
        return execute_cmd(ctx, ctx.buttons[idx].cmd);
    }
    0
}

fn execute_cmd(ctx: &mut UiCtx, cmd: ScrollCmd) -> c_int {
    match cmd {
        ScrollCmd::Axis => {
            let mut sh = ctx.shared.lock().unwrap();
            let (fresh, reg) = (sh.latest_frame.clone(), sh.mon_region);
            sh.session.toggle_axis_current(fresh);
            let ax = sh.session.canvas.axis;
            sh.auto.reset(ax, reg); sh.scroll_ratio = None; sh.dirty = true;
        }
        ScrollCmd::Auto => {
            let (has_wl, rd_ok) = { let s = ctx.src.lock().unwrap(); (s.has_wayland, s.rd_active) };
            let need_rd = {
                let mut sh = ctx.shared.lock().unwrap();
                if sh.auto.enabled {
                    sh.auto.enabled = false; sh.session.set_note("已暂停 · 可继续手动滚动", 1500); sh.dirty = true; false
                } else if has_wl && !rd_ok { true }
                else {
                    let (ax, reg) = (sh.session.canvas.axis, sh.mon_region);
                    sh.auto.reset(ax, reg); sh.auto.enabled = true; sh.session.set_note("自动滚动中…", 2000); sh.dirty = true; false
                }
            };
            if need_rd { ctx.need_rd_upgrade.store(true, Ordering::Release); }
        }
        ScrollCmd::Preview => {
            let mut sh = ctx.shared.lock().unwrap();
            if !sh.preview_open && sh.has_wayland && sh.prev_overlaps {
                sh.session.set_note("选区过宽 · 缩窄选区可展开侧边预览", 2200);
            } else {
                sh.preview_open = !sh.preview_open;
                if sh.preview_open { sh.preview_collapsed = false; }
            }
            sh.dirty = true;
        }
        ScrollCmd::Undo => { let mut sh = ctx.shared.lock().unwrap(); sh.session.undo(); sh.dirty = true; }
        ScrollCmd::Pin => {
            let mut sh = ctx.shared.lock().unwrap();
            let c = &mut sh.session.canvas;
            ctx.outcome = ScrollOutcome::Pin { width: c.width, height: c.height, bgra: std::mem::take(&mut c.bgra), screen_x: sh.border_rect.x, screen_y: sh.border_rect.y };
            return 1;
        }
        ScrollCmd::Save => {
            let mut sh = ctx.shared.lock().unwrap();
            let c = &mut sh.session.canvas;
            ctx.outcome = ScrollOutcome::SaveAs { width: c.width, height: c.height, bgra: std::mem::take(&mut c.bgra), save_dir: ctx.req.save_dir.clone() };
            return 1;
        }
        ScrollCmd::Copy => return finish_copy(ctx),
        ScrollCmd::Cancel => { ctx.outcome = ScrollOutcome::Done; return 1; }
    }
    3
}

unsafe extern "C" fn on_ui_tick(ctx_p: *mut c_void) -> c_int {
    let ctx = unsafe { &mut *(ctx_p as *mut UiCtx) };
    if ctx.need_rd_upgrade.swap(false, Ordering::AcqRel) { upgrade_to_remote_desktop(ctx); return 1; }
    let hud_rect = current_hud_rect();
    let (redraw, b_state, vis_pair, pv_geom, note_now) = {
        let mut sh = ctx.shared.lock().unwrap();
        sh.hud_rect = hud_rect;
        let auto_on = sh.auto.enabled;
        let (pw, ph) = preview_target_dims(&sh.session.canvas, sh.mon_screen.w, sh.mon_screen.h, sh.preview_collapsed);
        let pv = place_preview_outside(sh.mon_region, hud_rect, sh.mon_screen, sh.session.canvas.axis, pw, ph);
        sh.prev_overlaps = pv.overlaps_region;
        let prev_vis = sh.preview_open && !(sh.has_wayland && sh.prev_overlaps) && !(auto_on && sh.prev_overlaps);
        sh.prev_rect = if prev_vis { Some(pv.rect) } else { None };
        let (horiz, alert, note_now) = (sh.session.canvas.axis == ScrollAxis::Horizontal, sh.session.is_alert_active(), sh.note_active());
        let dot = if alert || sh.session.limit_hit { 2 } else if auto_on { 1 } else { 0 };
        let redraw = sh.dirty || dot != ctx.last_hud_dot || note_now != ctx.last_note_active;
        sh.dirty = false;
        (redraw, (horiz, alert), (true, prev_vis), (prev_vis, pv.rect.x, pv.rect.y, pw, ph), note_now)
    };
    ctx.last_note_active = note_now;
    if vis_pair != (ctx.last_hud_vis, ctx.last_pv_geom.0) { ctx.last_hud_vis = vis_pair.0; unsafe { tomoyo_cap_scroll_ui_set_visible(i32::from(vis_pair.0), i32::from(vis_pair.1)); } }
    if pv_geom != ctx.last_pv_geom || (redraw && pv_geom.0) {
        ctx.last_pv_geom = pv_geom;
        unsafe { tomoyo_cap_scroll_ui_update_preview(i32::from(pv_geom.0), pv_geom.1, pv_geom.2, pv_geom.3, pv_geom.4); }
    }
    if b_state != ctx.last_border_state {
        ctx.last_border_state = b_state;
        unsafe { tomoyo_cap_scroll_borders_set_tone(i32::from(b_state.0), i32::from(b_state.1)); }
    }
    i32::from(redraw)
}

fn spawn_scroll_worker(src: Arc<Mutex<CaptureSource>>, shared: Arc<Mutex<SharedState>>) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("tomoyo-scroll-worker".into()).spawn(move || {
        let (mut last_seq, mut last_gen, mut scratch) = (0u64, 0u64, Vec::new());
        loop {
            let (stop, paused) = { let sh = shared.lock().unwrap(); (sh.stop_worker, sh.paused_worker) };
            if stop { break; }
            if paused { std::thread::sleep(std::time::Duration::from_millis(40)); continue; }
            let (got, has_wl, rd_ok, crop, fw, fh) = {
                let s = src.lock().unwrap();
                if s.session_gen != last_gen { last_gen = s.session_gen; last_seq = 0; }
                let ok = s.wait_next_frame(&mut last_seq, &mut scratch);
                (ok, s.has_wayland, s.rd_active, s.crop, s.fw, s.fh)
            };
            let (action, mon_reg) = {
                let mut sh_guard = shared.lock().unwrap();
                let sh = &mut *sh_guard;
                if sh.stop_worker { break; }
                if sh.paused_worker { continue; }
                let valid = got && fw == sh.session.frame_w && fh == sh.session.frame_h;
                if valid { sh.latest_frame = scratch.clone(); }
                let frame_opt = valid.then_some(scratch.as_slice());
                let (reg, hud, prev) = (sh.mon_region, sh.hud_rect, sh.prev_rect);
                let (dirty, act) = drive_scroll_tick(&mut sh.session, &mut sh.auto, frame_opt, reg, hud, prev, query_cursor_if_x11(has_wl));
                if dirty { sh.dirty = true; }
                (act, reg)
            };
            emit_auto_action(has_wl, rd_ok, crop, mon_reg, action);
            if !has_wl && matches!(action, AutoAction::ScrollWheel { .. })
                && let Ok(mut sh) = shared.lock()
            {
                sh.auto.last_cursor = query_cursor_if_x11(has_wl);
            }
        }
    }).ok()
}

pub fn run_scroll_capture(mut req: ScrollRequest) -> Result<ScrollOutcome, String> {
    let has_wl = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let (mon_reg0, mon_scr0, _, sy0) = compute_mon_metrics(req.rect, req.snap_w, req.snap_h);
    let hud_pl0 = place_hud_outside(mon_reg0, mon_scr0, HUD_W, HUD_H);
    let mut hud_inset = false;
    if has_wl && hud_pl0.overlaps_region {
        let rem_h = (hud_pl0.rect.y - 6).min(mon_reg0.bottom()) - mon_reg0.y;
        if rem_h >= 120 && sy0 > 0.0 {
            let new_h = ((rem_h as f64) / sy0).floor() as i32;
            if new_h >= 60 && new_h < req.rect.h { req.rect.h = new_h; hud_inset = true; }
        }
    }
    let (src_val, first) = open_initial_source(&req)?;
    let br = src_val.border;
    let (mon_reg, mon_scr, _, _) = compute_mon_metrics(br, req.snap_w, req.snap_h);
    let hud_pl = place_hud_outside(mon_reg, mon_scr, HUD_W, HUD_H);
    let mut sess = ScrollSession::new(ScrollAxis::Vertical, src_val.fw, src_val.fh, first.clone());
    let (pw, ph) = preview_target_dims(&sess.canvas, mon_scr.w, mon_scr.h, false);
    let pv_pl = place_preview_outside(mon_reg, hud_pl.rect, mon_scr, ScrollAxis::Vertical, pw, ph);
    let pv_open = !pv_pl.overlaps_region;
    if hud_inset { sess.set_note("选区近底边 · 已自动避让控制条", 2400); }

    let auto = AutoScrollState::new(ScrollAxis::Vertical, mon_reg);
    let (src, shared) = (Arc::new(Mutex::new(src_val)), Arc::new(Mutex::new(SharedState {
        has_wayland: has_wl, session: sess, auto, preview_open: pv_open, preview_collapsed: false, scroll_ratio: None,
        latest_frame: first, mon_region: mon_reg, mon_screen: mon_scr, border_rect: br,
        hud_rect: hud_pl.rect, prev_rect: pv_open.then_some(pv_pl.rect), prev_overlaps: pv_pl.overlaps_region,
        dirty: true, paused_worker: false, stop_worker: false,
    })));
    let worker = spawn_scroll_worker(Arc::clone(&src), Arc::clone(&shared));
    let mut ctx = Box::new(UiCtx {
        req, src: Arc::clone(&src), shared: Arc::clone(&shared), need_rd_upgrade: Arc::new(AtomicBool::new(false)),
        hud_buf: Vec::new(), prev_buf: Vec::new(), buttons: build_hud_buttons(ScrollAxis::Vertical, false, pv_open, false),
        hovered: None, prev_toggle_rect: ScreenRect::default(), last_border_state: (false, false), last_hud_vis: true,
        last_pv_geom: (pv_open, pv_pl.rect.x, pv_pl.rect.y, pw, ph), last_hud_dot: 0, last_note_active: true, outcome: ScrollOutcome::Done,
    });
    unsafe { tomoyo_cap_scroll_borders_show(br.x, br.y, br.w, br.h, ctx.req.snap_w, ctx.req.snap_h, 0, 0); }
    let ptr = &mut *ctx as *mut UiCtx as *mut c_void;
    unsafe {
        tomoyo_cap_scroll_ui_run(br.x, br.y, br.w, br.h, ctx.req.snap_w, ctx.req.snap_h, hud_pl.rect.x, hud_pl.rect.y, HUD_W, HUD_H, i32::from(pv_open), pv_pl.rect.x, pv_pl.rect.y, pw, ph, ptr, on_ui_draw, on_ui_mouse, on_ui_tick);
        tomoyo_cap_rec_borders_hide();
    }
    shared.lock().unwrap().stop_worker = true;
    if let Some(j) = worker { let _ = j.join(); }
    src.lock().unwrap().close();
    Ok(ctx.outcome)
}
