//! Live Linux Wayland (`libpipewire-0.3` + `RemoteDesktop`) & X11 (`XTest`) scrolling capture.

use crate::export::{handoff_ocr_copy_direct, handoff_to_ocr_or_translate};
use crate::linux_portal::SourceError;
use crate::linux_scroll_input::{log_scroll_event, open_initial_source, reopen_rd_or_screencast};
use crate::linux_scroll_worker::{Command, Mailbox, Snapshot, Worker};
use crate::linux_scroll_render::{
    build_hud_buttons, paint_linux_hud, paint_linux_preview, HudBtn,
    ScrollCmd, HUD_H, HUD_W,
};
use crate::linux_scroll_session::{AutoScrollState, ScrollSession};
use crate::screen::ScreenRect;
use crate::scroll_preview_core::{place_hud_outside, place_preview_outside};
use crate::stitch::ScrollAxis;
use std::ffi::{c_int, c_void};
use std::sync::Arc;
use std::time::Instant;

unsafe extern "C" {
    fn tomoyo_cap_scroll_borders_show(x: c_int, y: c_int, w: c_int, h: c_int, sw: c_int, sh: c_int, horiz: c_int, alert: c_int);
    fn tomoyo_cap_scroll_borders_set_tone(horiz: c_int, alert: c_int);
    fn tomoyo_cap_rec_borders_hide();
    fn tomoyo_cap_scroll_ui_monitor_metrics(x: c_int, y: c_int, w: c_int, h: c_int, sw: c_int, sh: c_int, olx: *mut c_int, oly: *mut c_int, olw: *mut c_int, olh: *mut c_int, omw: *mut c_int, omh: *mut c_int, osx: *mut f64, osy: *mut f64);
    fn tomoyo_cap_scroll_ui_run(reg_x: c_int, reg_y: c_int, reg_w: c_int, reg_h: c_int, sw: c_int, sh: c_int, hx: c_int, hy: c_int, hw: c_int, hh: c_int, pvis: c_int, px: c_int, py: c_int, pw: c_int, ph: c_int, ctx: *mut c_void, on_draw: unsafe extern "C" fn(*mut c_void, c_int, *mut c_void, c_int, c_int), on_mouse: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int, c_int) -> c_int, on_tick: unsafe extern "C" fn(*mut c_void) -> c_int);
    fn tomoyo_cap_scroll_ui_update_preview(vis: c_int, lx: c_int, ly: c_int, pw: c_int, ph: c_int);
    fn tomoyo_cap_scroll_ui_get_hud_rect(ox: *mut c_int, oy: *mut c_int, ow: *mut c_int, oh: *mut c_int);
}

pub struct ScrollRequest {
    pub rect: ScreenRect, pub snap_w: i32, pub snap_h: i32,
    pub monitors: Vec<ScreenRect>, pub save_dir: String,
    pub frozen: Option<(u32, u32, Vec<u8>)>,
}
pub enum ScrollOutcome { Done, SaveAs { width: u32, height: u32, bgra: Vec<u8>, save_dir: String }, Pin { width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32 } }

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

struct UiCtx {
    mailbox: Arc<Mailbox>, view: Snapshot,
    needs_permission: bool, region: ScreenRect, screen: ScreenRect,
    hud_buf: Vec<u8>, buttons: [HudBtn; 10], hovered: Option<usize>,
    open: bool, collapsed: bool, ratio: Option<f32>, overlaps: bool,
    hud: ScreenRect, preview: Option<ScreenRect>, tone: (bool, bool), note_active: bool,
    hint: Option<Instant>, exit: ScrollCmd,
}

impl UiCtx {
    fn dispatch(&mut self, cmd: ScrollCmd) -> c_int {
        let op = match cmd {
            ScrollCmd::Undo => Command::Undo,
            ScrollCmd::Axis => { self.ratio = None; Command::Axis }
            ScrollCmd::Auto if !self.needs_permission && !self.view.offline => Command::SetAuto(!self.view.automatic),
            ScrollCmd::Preview => {
                if self.overlaps {
                    self.hint = Some(Instant::now() + std::time::Duration::from_secs(2));
                } else if self.collapsed {
                    self.collapsed = false;
                    self.open = true;
                    self.mailbox.send(Command::Preview(false, self.ratio));
                } else {
                    self.open = !self.open;
                }
                return 3;
            }
            // Tear down GTK callbacks before portal dialogs or clipboard work.
            _ => { self.exit = cmd; return 1; }
        };
        self.mailbox.send(op);
        3
    }

    fn alert(&self) -> bool {
        self.view.offline || self.view.limit || self.view.alert_until.is_some_and(|t| Instant::now() < t)
    }

    fn message(&self) -> Option<&str> {
        if self.view.offline { return Some("采集中断 · 可复制或重连"); }
        if self.hint.is_some_and(|t| Instant::now() < t) { return Some("选区过宽 · 缩窄后可预览"); }
        self.view.note.as_ref().filter(|(_, t)| Instant::now() < *t).map(|(s, _)| s.as_str())
            .or_else(|| self.view.alignment_lost.then(|| crate::scroll_preview_core::guidance::alignment_hint(self.view.axis)))
    }

    fn update_layout(&mut self, hud: ScreenRect) -> bool {
        let p = &self.view.preview;
        let placement = place_preview_outside(self.region, hud, self.screen, self.view.axis, p.w, p.h);
        self.overlaps = placement.overlaps_region;
        let visible = self.open && !self.overlaps;
        let rect = placement.rect;
        let preview = visible.then_some(rect);
        if preview == self.preview && hud == self.hud { return false; }
        self.mailbox.send(Command::Layout(hud, preview));
        self.hud = hud;
        if self.preview != preview {
            self.preview = preview;
            unsafe { tomoyo_cap_scroll_ui_update_preview(i32::from(visible), rect.x, rect.y, p.w, p.h); }
        }
        true
    }
}

unsafe extern "C" fn on_ui_draw(ctx_p: *mut c_void, win_id: c_int, cr: *mut c_void, w: c_int, h: c_int) {
    let ctx = unsafe { &mut *(ctx_p as *mut UiCtx) };
    if win_id == 0 {
        let dot = if ctx.alert() { 2 } else if ctx.view.automatic { 1 } else { 0 };
        ctx.buttons = build_hud_buttons(
            ctx.view.axis, ctx.view.automatic, ctx.preview.is_some() && !ctx.collapsed,
            ctx.view.can_undo, ctx.view.offline, w,
        );
        let note = ctx.message().map(str::to_owned);
        let metrics = ctx.view.metrics.clone();
        paint_linux_hud(
            cr, w, h, &mut ctx.hud_buf, ctx.view.light, ctx.view.axis, ctx.view.automatic,
            ctx.view.offline, &metrics, note.as_deref(), dot, &ctx.buttons, ctx.hovered,
        );
    } else {
        paint_linux_preview(cr, w, h, &ctx.view.preview);
    }
}

unsafe extern "C" fn on_ui_mouse(ctx_p: *mut c_void, win_id: c_int, kind: c_int, x: c_int, y: c_int, arg: c_int) -> c_int {
    let ctx = unsafe { &mut *(ctx_p as *mut UiCtx) };
    if kind == 9 {
        return match (arg & (1 << 2) != 0, x) {
            (true, 0x007A | 0x005A) => ctx.dispatch(ScrollCmd::Undo),
            (true, 0x0073 | 0x0053) => ctx.dispatch(ScrollCmd::Save),
            (false, 0x0020) => ctx.dispatch(ScrollCmd::Auto),
            (_, 0xFF0D | 0xFF8D) => ctx.dispatch(ScrollCmd::Copy),
            _ => 0,
        };
    }
    if win_id == 1 {
        if kind == 6 && !ctx.collapsed {
            ctx.ratio = crate::scroll_preview_core::guidance::review_ratio(ctx.ratio, arg);
        } else if kind == 1 && arg == 1 && ctx.view.preview.toggle.contains(x, y) {
            ctx.collapsed = !ctx.collapsed;
        } else if kind == 1 && arg == 1 && ctx.ratio.is_some() {
            ctx.ratio = None;
        } else { return 0; }
        ctx.mailbox.send(Command::Preview(ctx.collapsed, ctx.ratio));
        return 3;
    }
    let hit = ctx.buttons.iter().position(|b| b.rect.contains(x, y));
    if kind == 5 && ctx.hovered != hit { ctx.hovered = hit; return 3; }
    if kind == 1 && arg == 1 {
        let Some(idx) = hit else { return 2; };
        return if ctx.buttons[idx].enabled { ctx.dispatch(ctx.buttons[idx].cmd) } else { 0 };
    }
    0
}

unsafe extern "C" fn on_ui_tick(ctx_p: *mut c_void) -> c_int {
    let ctx = unsafe { &mut *(ctx_p as *mut UiCtx) };
    let latest = ctx.mailbox.take_view();
    let mut redraw = latest.is_some();
    if let Some(view) = latest { ctx.view = view; }
    redraw |= ctx.update_layout(current_hud_rect());
    let note = ctx.message().is_some();
    redraw |= note != ctx.note_active;
    ctx.note_active = note;
    let tone = (ctx.view.axis == ScrollAxis::Horizontal, ctx.alert());
    if tone != ctx.tone {
        ctx.tone = tone;
        unsafe { tomoyo_cap_scroll_borders_set_tone(i32::from(tone.0), i32::from(tone.1)); }
        redraw = true;
    }
    i32::from(redraw)
}

fn run_panels(mut worker: Box<Worker>, req: &ScrollRequest, open: &mut bool) -> Result<(Box<Worker>, ScrollCmd), String> {
    let br = worker.src.border;
    let (sw, sh) = (req.snap_w, req.snap_h);
    let hud = worker.hud;
    let view = worker.snapshot();
    let (pw, ph) = (view.preview.w, view.preview.h);
    let pv = place_preview_outside(worker.region, hud, worker.screen, view.axis, pw, ph);
    let visible = *open && !pv.overlaps_region;
    worker.preview_rect = visible.then_some(pv.rect);
    let mut ctx = UiCtx {
        mailbox: Arc::new(Mailbox::default()), hud_buf: Vec::new(),
        buttons: build_hud_buttons(view.axis, view.automatic, visible, view.can_undo, view.offline, hud.w),
        needs_permission: worker.src.has_wayland && !worker.src.rd_active,
        region: worker.region, screen: worker.screen,
        hud, preview: worker.preview_rect, overlaps: pv.overlaps_region, open: *open,
        collapsed: worker.collapsed, ratio: worker.ratio, hovered: None, hint: None,
        tone: (view.axis == ScrollAxis::Horizontal, view.offline || view.limit || worker.session.is_alert_active()),
        note_active: false, exit: ScrollCmd::Cancel, view,
    };
    let mailbox = ctx.mailbox.clone();
    let thread = std::thread::Builder::new().name("tomoyo-scroll-worker".into())
        .spawn(move || worker.run(mailbox)).map_err(|e| e.to_string())?;
    let ptr = &mut ctx as *mut UiCtx as *mut c_void;
    unsafe {
        tomoyo_cap_scroll_borders_show(br.x, br.y, br.w, br.h, sw, sh, i32::from(ctx.tone.0), i32::from(ctx.tone.1));
        tomoyo_cap_scroll_ui_run(br.x, br.y, br.w, br.h, sw, sh, hud.x, hud.y, hud.w, hud.h,
            i32::from(visible), pv.rect.x, pv.rect.y, pw, ph, ptr, on_ui_draw, on_ui_mouse, on_ui_tick);
        tomoyo_cap_rec_borders_hide();
    }
    ctx.mailbox.send(Command::Stop);
    *open = ctx.open;
    let worker = thread.join().map_err(|_| "长截图采集线程异常退出")?;
    Ok((worker, ctx.exit))
}

fn reopen(worker: &mut Worker, req: &mut ScrollRequest) {
    let retry = worker.offline;
    let s = &mut worker.session;
    let old_border = worker.src.border;
    worker.auto.reset(s.canvas.axis, worker.region);
    worker.offline = true;
    worker.src.close();
    let result = if retry {
        open_initial_source(req).map(|(src, first)| (src, first, None))
    } else {
        reopen_rd_or_screencast(req)
    };
    let (src, first, rd_err) = match result {
        Ok(parts) => parts,
        Err(e) => { log_scroll_event(&format!("restore failed: {}", e.message())); return; }
    };
    if (src.fw, src.fh) != (s.frame_w, s.frame_h) || src.border != old_border {
        log_scroll_event("source dimensions changed; kept previous canvas");
        return;
    }
    worker.offline = false;
    worker.src = src;
    s.observe(Some(&first), Instant::now());
    s.settle(false);
    worker.auto.enabled = !retry && worker.src.rd_active;
    if let Some(e) = rd_err { s.set_note(format!("未开启自动滚动 · {e}"), 3000); }
    else { s.set_note(if retry { "已恢复采集 · 请手动滚动" } else { "自动滚动中…" }, 1800); }
}

pub fn run_scroll_capture(mut req: ScrollRequest) -> Result<ScrollOutcome, String> {
    let (mon_reg0, mon_scr0, _, sy0) = compute_mon_metrics(req.rect, req.snap_w, req.snap_h);
    let (w, h) = crate::scroll_preview_core::guidance::hud_size(mon_scr0.w, HUD_W, HUD_H);
    let hud_pl0 = place_hud_outside(mon_reg0, mon_scr0, w, h);
    let mut hud_inset = false;
    if hud_pl0.overlaps_region {
        let rem_h = (hud_pl0.rect.y - 6).min(mon_reg0.bottom()) - mon_reg0.y;
        if rem_h >= 120 && sy0 > 0.0 {
            let new_h = ((rem_h as f64) / sy0).floor() as i32;
            if new_h >= 60 && new_h < req.rect.h { req.rect.h = new_h; hud_inset = true; }
        }
    }
    let (src, first) = match open_initial_source(&mut req) {
        Ok(parts) => parts,
        Err(SourceError::Cancelled) => return Ok(ScrollOutcome::Done),
        Err(e) => return Err(e.message().to_owned()),
    };
    let (region, screen, _, _) = compute_mon_metrics(src.border, req.snap_w, req.snap_h);
    let (w, h) = crate::scroll_preview_core::guidance::hud_size(screen.w, HUD_W, HUD_H);
    let hud = place_hud_outside(region, screen, w, h).rect;
    let mut session = ScrollSession::new(ScrollAxis::Vertical, src.fw, src.fh, first);
    if hud_inset { session.set_note("选区近底边 · 已自动避让控制条", 2400); }
    let auto = AutoScrollState::new(session.canvas.axis, region);
    let mut worker = Box::new(Worker {
        src, session, auto, offline: false, region, screen, hud, preview_rect: None, collapsed: false, ratio: None,
    });
    let mut open = true;
    loop {
        let cmd;
        (worker, cmd) = run_panels(worker, &req, &mut open)?;
        if matches!(cmd, ScrollCmd::Cancel) { return Ok(ScrollOutcome::Done); }
        worker.session.settle(false);
        if matches!(cmd, ScrollCmd::Auto) {
            reopen(&mut worker, &mut req);
            continue;
        }
        let br = worker.src.border;
        worker.src.close();
        let c = worker.session.canvas;
        let (width, height, bgra) = (c.width, c.height, c.bgra);
        return match cmd {
            ScrollCmd::Pin => Ok(ScrollOutcome::Pin { width, height, bgra, screen_x: br.x, screen_y: br.y }),
            ScrollCmd::Save => Ok(ScrollOutcome::SaveAs { width, height, bgra, save_dir: req.save_dir }),
            ScrollCmd::Text | ScrollCmd::Translate => {
                if matches!(cmd, ScrollCmd::Text) {
                    handoff_ocr_copy_direct(width, height, &bgra)?;
                } else {
                    handoff_to_ocr_or_translate(width, height, &bgra, true)?;
                }
                Ok(ScrollOutcome::Done)
            }
            ScrollCmd::Copy => {
                let owner = crate::linux_clip::copy_before_exit(width, height, &bgra, &req.save_dir)
                    .map_err(|e| format!("复制失败 · {e}"))?;
                if owner == crate::linux_clip::ImageOwner::Persistent {
                    let _ = std::process::Command::new("notify-send").args(["Tomoyo 长截图已复制", &format!("{width}×{height}（{}帧）", c.frames)]).spawn();
                }
                Ok(ScrollOutcome::Done)
            }
            _ => Ok(ScrollOutcome::Done),
        };
    }
}
