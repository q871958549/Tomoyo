//! Live Linux Wayland (`libpipewire-0.3` ScreenCast) & X11 manual-scroll stitching capture.

use crate::annotate::AnnotColor;
use crate::export::copy_bgra_to_clipboard;
use crate::linux_record::{load_matching_token, resolve_portal_crop, take_cstr};
use crate::linux_scroll_session::{normalize_frame_bgra, render_scroll_preview_bgra, ScrollSession};
use crate::overlay_icons::{draw_capsule, fill_circle_aa, fill_rounded_rect_aa, stroke_rounded_rect_aa};
use crate::screen::ScreenRect;
use crate::stitch::ScrollAxis;
use std::ffi::{c_char, c_int, c_void, CString};
use std::process::Command;
use std::time::Instant;
use tomoyo_core::logs_dir;

unsafe extern "C" {
    fn tomoyo_cap_portal_screencast(
        cursor_mode: c_int, restore_tok: *const c_char,
        out_node: *mut u32, out_w: *mut c_int, out_h: *mut c_int,
        out_tok: *mut *mut c_char, out_err: *mut *mut c_char,
    ) -> c_int;
    fn tomoyo_cap_portal_close_session();
    fn tomoyo_cap_rec_borders_show(x: c_int, y: c_int, w: c_int, h: c_int, sw: c_int, sh: c_int);
    fn tomoyo_cap_rec_borders_hide();
    fn tomoyo_cap_rec_hud_run(
        title: *const c_char, w: c_int, h: c_int, x: c_int, y: c_int, sw: c_int, sh: c_int, ctx: *mut c_void,
        on_draw: unsafe extern "C" fn(*mut c_void, *mut c_void, c_int, c_int),
        on_mouse: unsafe extern "C" fn(*mut c_void, c_int, c_int, c_int, c_int) -> c_int,
        on_tick: unsafe extern "C" fn(*mut c_void) -> c_int,
    );
    fn tomoyo_cap_rec_hud_resize(w: c_int, h: c_int);
    fn tomoyo_cap_cairo_blit_bgra(cr: *mut c_void, bgra: *const u8, w: c_int, h: c_int, dw: c_int, dh: c_int);
    fn tomoyo_cap_pango_draw(
        cr: *mut c_void, font: *const c_char, rgb: u32, align: c_int, wrap: c_int,
        text: *const c_char, x: f64, y: f64, w: f64, h: f64,
    );
    fn tomoyo_pw_rec_start(pw_fd: c_int, node_id: u32, cx: c_int, cy: c_int, cw: c_int, ch: c_int, fps: c_int) -> *mut c_void;
    fn tomoyo_pw_rec_wait_first(h: *mut c_void, timeout_ms: c_int, ow: *mut c_int, oh: *mut c_int, is_rgb0: *mut c_int) -> c_int;
    fn tomoyo_pw_rec_copy_latest(h: *mut c_void, dst: *mut u8, dst_len: usize) -> c_int;
    fn tomoyo_pw_rec_error(h: *mut c_void) -> *const c_char;
    fn tomoyo_pw_rec_stop(h: *mut c_void);
    fn tomoyo_cap_x11_grab(ow: *mut c_int, oh: *mut c_int, olen: *mut usize) -> *mut u8;
    fn tomoyo_cap_free(p: *mut c_void);
}

pub struct ScrollRequest {
    pub rect: ScreenRect,
    pub snap_w: i32,
    pub snap_h: i32,
    pub monitors: Vec<ScreenRect>,
    pub save_dir: String,
}

pub enum ScrollOutcome {
    Done,
    SaveAs { width: u32, height: u32, bgra: Vec<u8>, save_dir: String },
    Pin { width: u32, height: u32, bgra: Vec<u8>, screen_x: i32, screen_y: i32 },
}

struct PwGuard(*mut c_void);
impl Drop for PwGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { tomoyo_pw_rec_stop(self.0); }
        }
        unsafe { tomoyo_cap_portal_close_session(); }
    }
}

fn grab_x11_crop(r: ScreenRect, dst: &mut Vec<u8>) -> Option<(u32, u32)> {
    let (mut sw, mut sh, mut slen) = (0 as c_int, 0 as c_int, 0usize);
    let ptr = unsafe { tomoyo_cap_x11_grab(&mut sw, &mut sh, &mut slen) };
    if ptr.is_null() || sw <= 0 || sh <= 0 {
        return None;
    }
    let src = unsafe { std::slice::from_raw_parts(ptr, slen) };
    let cr = r.clamp_to(sw, sh);
    if !cr.is_valid() {
        unsafe { tomoyo_cap_free(ptr.cast()); }
        return None;
    }
    let (cw, ch) = (cr.w as usize, cr.h as usize);
    dst.resize(cw * ch * 4, 255);
    for y in 0..ch {
        let s_off = ((cr.y as usize + y) * sw as usize + cr.x as usize) * 4;
        dst[y * cw * 4..(y + 1) * cw * 4].copy_from_slice(&src[s_off..s_off + cw * 4]);
    }
    unsafe { tomoyo_cap_free(ptr.cast()); }
    Some((cr.w as u32, cr.h as u32))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScrollCmd { Axis, Preview, Undo, Pin, Save, Copy, Cancel }

const HUD_W: i32 = 596;
const HUD_BAR_H: i32 = 46;
const HUD_EXPANDED_H: i32 = 164;

struct HudCtx {
    pw: *mut c_void,
    is_rgb0: bool,
    x11_rect: ScreenRect,
    border_rect: ScreenRect,
    save_dir: String,
    fw: u32,
    fh: u32,
    scratch: Vec<u8>,
    session: ScrollSession,
    hud_buf: Vec<u8>,
    preview_open: bool,
    preview_buf: Vec<u8>,
    preview_key: (usize, u32, u32, u8, i32, i32),
    buttons: [(ScrollCmd, ScreenRect, &'static str, bool, bool); 7],
    hovered: Option<usize>,
    tick_phase: u32,
    outcome: ScrollOutcome,
}

impl HudCtx {
    fn hud_buttons(w: i32, axis: ScrollAxis, preview_open: bool) -> [(ScrollCmd, ScreenRect, &'static str, bool, bool); 7] {
        let ax_lbl = if axis == ScrollAxis::Vertical { "纵向" } else { "横向" };
        let pv_lbl = if preview_open { "收起" } else { "预览" };
        [
            (ScrollCmd::Axis, ScreenRect { x: w - 362, y: 9, w: 46, h: 28 }, ax_lbl, false, false),
            (ScrollCmd::Preview, ScreenRect { x: w - 310, y: 9, w: 46, h: 28 }, pv_lbl, false, false),
            (ScrollCmd::Undo, ScreenRect { x: w - 258, y: 9, w: 46, h: 28 }, "撤销", false, false),
            (ScrollCmd::Pin, ScreenRect { x: w - 206, y: 9, w: 46, h: 28 }, "贴图", false, false),
            (ScrollCmd::Save, ScreenRect { x: w - 154, y: 9, w: 46, h: 28 }, "另存", false, false),
            (ScrollCmd::Copy, ScreenRect { x: w - 102, y: 9, w: 64, h: 28 }, "✓ 复制", true, false),
            (ScrollCmd::Cancel, ScreenRect { x: w - 32, y: 9, w: 24, h: 28 }, "✕", false, true),
        ]
    }

    fn toggle_preview(&mut self) {
        self.preview_open = !self.preview_open;
        let nh = if self.preview_open { HUD_EXPANDED_H } else { HUD_BAR_H };
        unsafe { tomoyo_cap_rec_hud_resize(HUD_W, nh); }
    }

    fn blit_preview(&mut self, w: i32, h: i32) {
        let (pw, ph) = (w - 16, h - 56);
        if !self.preview_open || pw < 32 || ph < 24 { return; }
        let c = &self.session.canvas;
        let key = (c.frames, c.width, c.height, u8::from(c.axis == ScrollAxis::Horizontal), pw, ph);
        if self.preview_key != key || self.preview_buf.len() != (pw as usize) * (ph as usize) * 4 {
            self.preview_buf = render_scroll_preview_bgra(c, pw as u32, ph as u32);
            self.preview_key = key;
        }
        let row_bytes = (pw as usize) * 4;
        for py in 0..(ph as usize) {
            let dst = ((48 + py) * (w as usize) + 8) * 4;
            let src = py * row_bytes;
            if dst + row_bytes <= self.hud_buf.len() && src + row_bytes <= self.preview_buf.len() {
                self.hud_buf[dst..dst + row_bytes].copy_from_slice(&self.preview_buf[src..src + row_bytes]);
            }
        }
    }
}

unsafe extern "C" fn on_scroll_tick(ctx: *mut c_void) -> c_int {
    let st = unsafe { &mut *(ctx as *mut HudCtx) };
    st.tick_phase = st.tick_phase.wrapping_add(1);
    let ok = if !st.pw.is_null() {
        let got = unsafe { tomoyo_pw_rec_copy_latest(st.pw, st.scratch.as_mut_ptr(), st.scratch.len()) };
        if got != 0 { normalize_frame_bgra(&mut st.scratch, st.is_rgb0); true } else { false }
    } else {
        grab_x11_crop(st.x11_rect, &mut st.scratch) == Some((st.fw, st.fh))
    };
    if ok {
        st.session.feed_frame(&st.scratch, st.fw, st.fh);
    }
    1
}

unsafe extern "C" fn on_scroll_draw(ctx: *mut c_void, cr: *mut c_void, w: c_int, h: c_int) {
    let st = unsafe { &mut *(ctx as *mut HudCtx) };
    let need = (w.max(1) as usize) * (h.max(1) as usize) * 4;
    if st.hud_buf.len() != need { st.hud_buf.resize(need, 0); }
    st.hud_buf.fill(0);
    draw_capsule(&mut st.hud_buf, w, h, ScreenRect { x: 1, y: 1, w: w - 2, h: h - 2 }, 11.0);
    let dot = if st.session.limit_hit { AnnotColor(0xF5, 0x9E, 0x0B) }
        else if (st.tick_phase % 6) < 3 { AnnotColor(0x10, 0xB9, 0x81) }
        else { AnnotColor(0x05, 0x96, 0x69) };
    fill_circle_aa(&mut st.hud_buf, w, h, 18.0, HUD_BAR_H as f32 * 0.5, 5.0, dot, 1.0);
    st.buttons = HudCtx::hud_buttons(w, st.session.canvas.axis, st.preview_open);
    for (i, &(cmd, br, _, accent, danger)) in st.buttons.iter().enumerate() {
        let dis = (cmd == ScrollCmd::Undo && !st.session.canvas.can_undo())
            || (cmd == ScrollCmd::Axis && st.session.canvas.frames > 1);
        let hov = !dis && st.hovered == Some(i);
        if accent {
            fill_rounded_rect_aa(&mut st.hud_buf, w, h, br, 6.0, if hov { AnnotColor(0x1D, 0x4E, 0xD8) } else { AnnotColor(0x25, 0x63, 0xEB) }, 1.0);
        } else if danger {
            fill_rounded_rect_aa(&mut st.hud_buf, w, h, br, 6.0, AnnotColor(0xEF, 0x44, 0x44), if hov { 0.35 } else { 0.16 });
        } else {
            let a = if dis { 0.03 } else if hov { 0.16 } else { 0.08 };
            fill_rounded_rect_aa(&mut st.hud_buf, w, h, br, 6.0, AnnotColor(0xFF, 0xFF, 0xFF), a);
            stroke_rounded_rect_aa(&mut st.hud_buf, w, h, br, 6.0, 1.0, AnnotColor(0x38, 0x3D, 0x4F), if dis { 0.4 } else { 0.9 });
        }
    }
    st.blit_preview(w, h);
    unsafe { tomoyo_cap_cairo_blit_bgra(cr, st.hud_buf.as_ptr(), w, h, w, h); }
    let fnt = CString::new("sans-serif 12px").unwrap();
    let msg = st.session.note.as_ref().filter(|(_, t)| Instant::now() < *t).map(|(s, _)| s.clone()).unwrap_or_else(|| {
        let c = &st.session.canvas;
        let ax = if c.axis == ScrollAxis::Vertical { "纵" } else { "横" };
        format!("{ax} · {}帧 · {}×{}", c.frames, c.width, c.height)
    });
    if let Ok(cs) = CString::new(msg) {
        unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), 0xF8FAFC, 0, 0, cs.as_ptr(), 30.0, 0.0, (w - 400).max(80) as f64, HUD_BAR_H as f64); }
    }
    for &(cmd, br, txt, accent, danger) in &st.buttons {
        let dis = (cmd == ScrollCmd::Undo && !st.session.canvas.can_undo())
            || (cmd == ScrollCmd::Axis && st.session.canvas.frames > 1);
        let rgb = if dis { 0x64748B } else if accent { 0xFFFFFF } else if danger { 0xFCA5A5 } else { 0xE2E8F0 };
        if let Ok(cs) = CString::new(txt) {
            unsafe { tomoyo_cap_pango_draw(cr, fnt.as_ptr(), rgb, 1, 0, cs.as_ptr(), br.x as f64, br.y as f64, br.w as f64, br.h as f64); }
        }
    }
}

unsafe extern "C" fn on_scroll_mouse(ctx: *mut c_void, kind: c_int, x: c_int, y: c_int, btn: c_int) -> c_int {
    let st = unsafe { &mut *(ctx as *mut HudCtx) };
    if kind == 9 {
        let ctrl = (y & (1 << 2)) != 0;
        let kv = x as u32;
        if ctrl && matches!(kv, 0x007A | 0x005A) { st.session.undo(); return 3; }
        if !ctrl && matches!(kv, 0x0068 | 0x0048) { st.session.toggle_axis(); return 3; }
        if !ctrl && matches!(kv, 0x0070 | 0x0050) { st.toggle_preview(); return 3; }
        if matches!(kv, 0xFF0D | 0xFF8D) {
            let c = &st.session.canvas;
            let _ = copy_bgra_to_clipboard(c.width, c.height, &c.bgra);
            st.outcome = ScrollOutcome::Done;
            return 1;
        }
        return 0;
    }
    let hit = st.buttons.iter().position(|(_, r, _, _, _)| r.contains(x, y));
    if kind == 5 { st.hovered = hit; return 0; }
    if kind == 1 && btn == 1 {
        let Some(idx) = hit else { return 2; };
        match st.buttons[idx].0 {
            ScrollCmd::Axis => { st.session.toggle_axis(); }
            ScrollCmd::Preview => { st.toggle_preview(); }
            ScrollCmd::Undo => { st.session.undo(); }
            ScrollCmd::Pin => {
                let c = &mut st.session.canvas;
                let bgra = std::mem::take(&mut c.bgra);
                st.outcome = ScrollOutcome::Pin {
                    width: c.width, height: c.height, bgra,
                    screen_x: st.border_rect.x, screen_y: st.border_rect.y,
                };
                return 1;
            }
            ScrollCmd::Save => {
                let c = &mut st.session.canvas;
                let bgra = std::mem::take(&mut c.bgra);
                st.outcome = ScrollOutcome::SaveAs {
                    width: c.width, height: c.height, bgra, save_dir: st.save_dir.clone(),
                };
                return 1;
            }
            ScrollCmd::Copy => {
                let c = &st.session.canvas;
                let _ = copy_bgra_to_clipboard(c.width, c.height, &c.bgra);
                let _ = Command::new("notify-send").args(["Tomoyo 长截图已复制", &format!("{}×{}（{}帧）", c.width, c.height, c.frames)]).spawn();
                st.outcome = ScrollOutcome::Done;
                return 1;
            }
            ScrollCmd::Cancel => { st.outcome = ScrollOutcome::Done; return 1; }
        }
    }
    0
}

pub fn run_scroll_capture(req: ScrollRequest) -> Result<ScrollOutcome, String> {
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let mut pw_guard = PwGuard(std::ptr::null_mut());
    let mut first = Vec::new();
    let (fw, fh, is_rgb0, border_rect, x11_rect) = if has_wayland {
        let prev_tok = load_matching_token(req.snap_w, req.snap_h, &req.monitors);
        let c_tok = CString::new(prev_tok.as_str()).unwrap_or_default();
        let (mut node, mut sw, mut sh) = (0u32, req.snap_w, req.snap_h);
        let (mut new_tok, mut err_p) = (std::ptr::null_mut(), std::ptr::null_mut());
        let fd = unsafe {
            tomoyo_cap_portal_screencast(0, if prev_tok.is_empty() { std::ptr::null() } else { c_tok.as_ptr() }, &mut node, &mut sw, &mut sh, &mut new_tok, &mut err_p)
        };
        let ntok = take_cstr(new_tok).filter(|s| !s.is_empty());
        if fd < 0 || node == 0 {
            return Err(take_cstr(err_p).unwrap_or_else(|| "Wayland ScreenCast 启动失败".into()));
        }
        let _ = take_cstr(err_p);
        let (sw, sh) = (sw.max(16), sh.max(16));
        let (crop, br_opt, save_tok) = resolve_portal_crop(req.rect, req.snap_w, req.snap_h, sw, sh, &req.monitors);
        let _ = std::fs::create_dir_all(logs_dir());
        if save_tok && let Some(t) = ntok {
            let _ = std::fs::write(logs_dir().join("screencast_token"), format!("v2:{sw}x{sh}:{t}"));
        } else if !save_tok {
            let _ = std::fs::remove_file(logs_dir().join("screencast_token"));
        }
        let pw = unsafe { tomoyo_pw_rec_start(fd, node, crop.x, crop.y, crop.w, crop.h, 15) };
        if pw.is_null() {
            unsafe { tomoyo_cap_portal_close_session(); }
            return Err("PipeWire 长截图流初始化失败".into());
        }
        pw_guard.0 = pw;
        let (mut aw, mut ah, mut rgb0) = (0 as c_int, 0 as c_int, 0 as c_int);
        if unsafe { tomoyo_pw_rec_wait_first(pw, 5000, &mut aw, &mut ah, &mut rgb0) } == 0 || aw < 32 || ah < 32 {
            let msg = unsafe {
                let ep = tomoyo_pw_rec_error(pw);
                if ep.is_null() { "未收到桌面画面帧，请检查长截图权限".into() } else { std::ffi::CStr::from_ptr(ep).to_string_lossy().into_owned() }
            };
            return Err(msg);
        }
        first.resize((aw as usize) * (ah as usize) * 4, 255);
        if unsafe { tomoyo_pw_rec_copy_latest(pw, first.as_mut_ptr(), first.len()) } == 0 {
            return Err("读取首帧画面失败".into());
        }
        normalize_frame_bgra(&mut first, rgb0 != 0);
        (aw as u32, ah as u32, rgb0 != 0, br_opt.unwrap_or(crop), crop)
    } else {
        let cr = req.rect.clamp_to(req.snap_w, req.snap_h);
        let (cw, ch) = grab_x11_crop(cr, &mut first).ok_or_else(|| "X11 长截图抓帧失败".to_string())?;
        (cw, ch, false, cr, cr)
    };

    let (hud_w, hud_h) = (HUD_W, HUD_EXPANDED_H);
    let hud_x = (border_rect.x + (border_rect.w - hud_w) / 2).clamp(12, (req.snap_w - hud_w - 12).max(12));
    let hud_y = if border_rect.bottom() + hud_h + 18 <= req.snap_h { border_rect.bottom() + 12 }
        else if border_rect.y >= hud_h + 18 { border_rect.y - hud_h - 12 }
        else { 14 };
    unsafe { tomoyo_cap_rec_borders_show(border_rect.x, border_rect.y, border_rect.w, border_rect.h, req.snap_w, req.snap_h); }

    let mut ctx = Box::new(HudCtx {
        pw: pw_guard.0, is_rgb0, x11_rect, border_rect, save_dir: req.save_dir,
        fw, fh, scratch: vec![0u8; first.len()],
        session: ScrollSession::new(ScrollAxis::Vertical, fw, fh, first),
        hud_buf: vec![0u8; (hud_w * hud_h * 4) as usize],
        preview_open: true, preview_buf: Vec::new(), preview_key: (0, 0, 0, 0, 0, 0),
        buttons: HudCtx::hud_buttons(hud_w, ScrollAxis::Vertical, true),
        hovered: None, tick_phase: 0, outcome: ScrollOutcome::Done,
    });
    let title = CString::new("Tomoyo 滚动长截图").unwrap();
    let ptr = &mut *ctx as *mut HudCtx as *mut c_void;
    unsafe {
        tomoyo_cap_rec_hud_run(title.as_ptr(), hud_w, hud_h, hud_x, hud_y, req.snap_w, req.snap_h, ptr, on_scroll_draw, on_scroll_mouse, on_scroll_tick);
        tomoyo_cap_rec_borders_hide();
    }
    drop(pw_guard);
    Ok(ctx.outcome)
}
