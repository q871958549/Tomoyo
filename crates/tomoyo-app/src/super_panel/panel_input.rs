//! Input dispatch, keyboard navigation, and live relayout actions for `PanelState`.

use super::inline_trans::spawn_inline_translate;
use super::panel_layout::{compute_layout, place_near_cursor, SuperHit};
use super::panel_wnd::{close_active_panel, sync_actual_panel_bounds, PanelState, WM_APP_SP_TRANS_READY};
use super::{InlineTransState, SuperActionKind, SuperPanelExec};
use std::sync::Arc;
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, PostMessageW, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE};

impl PanelState {
    pub(super) fn relayout_and_repaint(&mut self) {
        self.layout = compute_layout(&self.ctx, &self.trans, self.actions.len());
        let w_px = (self.layout.w_dip * self.scale).round() as i32;
        let h_px = (self.layout.h_dip * self.scale).round() as i32;
        let (x, y) = place_near_cursor(self.anchor, w_px, h_px);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w_px, h_px, SWP_NOACTIVATE);
        }
        sync_actual_panel_bounds(self.hwnd, x, y, w_px, h_px, false);
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt).is_ok() && ScreenToClient(self.hwnd, &mut pt).as_bool() } {
            self.hovered = self.layout.hit_test(pt.x as f32 / self.scale, pt.y as f32 / self.scale);
        }
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }

    pub(super) fn dispatch_and_close(&mut self, kind: SuperActionKind) {
        if let Ok(mut g) = self.exec_slot.lock() {
            *g = Some(SuperPanelExec { kind });
        }
        unsafe {
            let _ = PostMessageW(Some(self.host_hwnd), self.exec_msg, WPARAM(0), LPARAM(0));
        }
        close_active_panel();
    }

    pub(super) fn trigger_hit(&mut self, hit: SuperHit) {
        match hit {
            SuperHit::CopyTranslation => {
                if let InlineTransState::Ready { translated, .. } = &self.trans {
                    let txt = translated.clone();
                    let toast = self.lang.pick("✓ 已复制译文", "✓ Copied translation").to_string();
                    self.dispatch_and_close(SuperActionKind::CopyText { text: txt, toast });
                }
            }
            SuperHit::OpenTranslator => {
                let src = self.ctx.selected_text().unwrap_or_default().to_string();
                self.dispatch_and_close(SuperActionKind::OpenTranslator(src));
            }
            SuperHit::Row(idx) => {
                let Some(act) = self.actions.get(idx).cloned() else {
                    return;
                };
                match act.kind {
                    SuperActionKind::QuickTranslate => {
                        if let InlineTransState::Ready { translated, .. } = &self.trans {
                            let txt = translated.clone();
                            let toast = self.lang.pick("✓ 已复制译文", "✓ Copied translation").to_string();
                            self.dispatch_and_close(SuperActionKind::CopyText { text: txt, toast });
                        } else if self.translate_enabled
                            && let Some(spec) = self.translate_spec.clone()
                            && let Some(text) = self.ctx.selected_text().map(str::to_string)
                        {
                            self.trans = InlineTransState::Loading;
                            spawn_inline_translate(
                                text,
                                spec,
                                Arc::clone(&self.trans_slot),
                                self.hwnd,
                                WM_APP_SP_TRANS_READY,
                                self.seq,
                                self.lang,
                            );
                            self.relayout_and_repaint();
                        }
                    }
                    other => self.dispatch_and_close(other),
                }
            }
        }
    }

    pub(super) fn handle_key(&mut self, vk: u16) {
        if vk == VK_ESCAPE.0 {
            close_active_panel();
            return;
        }
        let ctrl = unsafe { (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0 };
        if ctrl && vk == b'C' as u16 {
            if let InlineTransState::Ready { translated, .. } = &self.trans {
                let txt = translated.clone();
                let toast = self.lang.pick("✓ 已复制译文", "✓ Copied translation").to_string();
                self.dispatch_and_close(SuperActionKind::CopyText { text: txt, toast });
            } else if let Some(raw) = self.ctx.selected_text() {
                let toast = self.lang.pick("✓ 已复制文本", "✓ Copied text").to_string();
                self.dispatch_and_close(SuperActionKind::CopyText { text: raw.to_string(), toast });
            }
            return;
        }
        if (b'1' as u16..=b'6' as u16).contains(&vk) {
            let idx = (vk - b'1' as u16) as usize;
            if idx < self.actions.len() {
                self.trigger_hit(SuperHit::Row(idx));
            }
            return;
        }
        let n = self.actions.len();
        if n == 0 {
            return;
        }
        if vk == VK_RETURN.0 {
            if let Some(idx) = self.selected_row {
                self.trigger_hit(SuperHit::Row(idx));
            } else if matches!(self.trans, InlineTransState::Ready { .. }) {
                self.trigger_hit(SuperHit::CopyTranslation);
            } else {
                self.trigger_hit(SuperHit::Row(0));
            }
            return;
        }
        let next = match vk {
            x if x == VK_DOWN.0 => self.selected_row.map(|c| (c + 1) % n).unwrap_or(0),
            x if x == VK_UP.0 => self.selected_row.map(|c| (c + n - 1) % n).unwrap_or(n - 1),
            _ => return,
        };
        self.selected_row = Some(next);
        self.hovered = Some(SuperHit::Row(next));
        unsafe { let _ = InvalidateRect(Some(self.hwnd), None, false); }
    }
}
