//! Hit-testing, visible slot math, mode badge & attached-capsule label helpers for `AppShell`.

use super::AppShell;
use crate::renderer::{hit_test_sidebar, SidebarHit, FOOTER_HEIGHT_DIP, HEADER_HEIGHT_DIP};
use tomoyo_core::{ExternalPluginBridge, Lang};
use tomoyo_protocol::{AttachedContext, SearchFilter};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

impl AppShell {
    pub(super) fn current_visible_slots(&self) -> Vec<crate::renderer::row_style::SlotGeom> {
        let row_h = self.typography.row_height_dip().max(1) as f32;
        let avail_h = (self.desired_height_dip() - HEADER_HEIGHT_DIP - 4 - FOOTER_HEIGHT_DIP).max(0) as f32;
        crate::renderer::row_style::compute_visible_slots(
            &self.results, self.scroll_offset, HEADER_HEIGHT_DIP as f32 + 4.0, avail_h, row_h, self.geom.max_visible_rows.max(1),
        )
    }

    pub(super) fn ensure_selected_visible(&mut self) {
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
            return;
        }
        while self.scroll_offset < self.selected {
            if self.current_visible_slots().last().is_some_and(|s| s.idx >= self.selected) {
                break;
            }
            self.scroll_offset += 1;
        }
    }

    pub(super) fn current_client_dip(&self) -> (f32, f32) {
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(self.hwnd, &mut rc); }
        let scale = self.dpi_scale.max(1.0);
        ((rc.right - rc.left) as f32 / scale, (rc.bottom - rc.top) as f32 / scale)
    }

    pub(super) fn current_list_bounds_dip(&self) -> (f32, f32) {
        let (w_dip, _) = self.current_client_dip();
        self.list_bounds_dip(w_dip)
    }

    pub(super) fn hit_test_logo_icon(&self, x_px: i32, y_px: i32) -> bool {
        let scale = self.dpi_scale.max(1.0);
        let (xd, yd) = (x_px as f32 / scale, y_px as f32 / scale);
        (10.0..=54.0).contains(&xd) && (9.0..=53.0).contains(&yd)
    }

    pub(super) fn hit_test_update_badge(&self, x_px: i32, y_px: i32) -> bool {
        let Some(rel) = self.updater.available_release() else {
            return false;
        };
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(self.hwnd, &mut rc); }
        let scale = self.dpi_scale.max(1.0);
        let w_dip = (rc.right - rc.left) as f32 / scale;
        let fy0 = ((rc.bottom - rc.top) as f32 / scale) - FOOTER_HEIGHT_DIP as f32;
        let ver = format!("↑ v{}", rel.version);
        let uw = (ver.chars().count() as f32 * 7.2 + 18.0).clamp(64.0, 120.0);
        let ux0 = w_dip - 190.0 - uw;
        let (xd, yd) = (x_px as f32 / scale, y_px as f32 / scale);
        ux0 > 220.0 && xd >= ux0 && xd <= w_dip - 190.0 && yd >= fy0 + 5.0 && yd <= fy0 + 25.0
    }

    pub(super) fn is_over_preview_divider(&self, x_px: i32, y_px: i32) -> bool {
        if !self.is_preview_visible() {
            return false;
        }
        let (w_dip, h_dip) = self.current_client_dip();
        let (lx0, lx1) = self.list_bounds_dip(w_dip);
        if (w_dip - lx0) < 540.0 {
            return false;
        }
        let scale = self.dpi_scale.max(1.0);
        let y_dip = y_px as f32 / scale;
        if y_dip < HEADER_HEIGHT_DIP as f32 || y_dip > h_dip - FOOTER_HEIGHT_DIP as f32 {
            return false;
        }
        let dx = x_px as f32 / scale - lx1;
        (-3.5..=5.0).contains(&dx)
    }

    pub(super) fn hit_test_sidebar(&self, x_px: i32, y_px: i32) -> Option<SidebarHit> {
        if !self.is_filter_bar_visible() {
            return None;
        }
        let scale = self.dpi_scale.max(1.0);
        let (_, h_dip) = self.current_client_dip();
        let tabs = self.visible_filter_tabs();
        hit_test_sidebar(
            x_px as f32 / scale,
            y_px as f32 / scale,
            HEADER_HEIGHT_DIP as f32,
            h_dip - FOOTER_HEIGHT_DIP as f32,
            &tabs,
            self.inter.sidebar_scroll,
        )
    }

    pub(super) fn hit_test_row(&self, x_px: i32, y_px: i32) -> Option<usize> {
        let scale = self.dpi_scale.max(1.0);
        let x_dip = x_px as f32 / scale;
        let y_dip = y_px as f32 / scale;
        let (lx0, lx1) = self.current_list_bounds_dip();
        if x_dip < lx0 || x_dip > lx1 {
            return None;
        }
        let row_h = self.typography.row_height_dip().max(1) as f32;
        crate::renderer::row_style::hit_test_slot(&self.current_visible_slots(), row_h, y_dip)
    }

    pub(super) fn active_mode_badge(&self) -> Option<String> {
        let t = self.current_query.trim();
        let l = self.lang;
        if t.starts_with(':') { return Some(l.pick("命令", "COMMAND").into()); }
        let low = t.to_lowercase();
        if low.starts_with("f ") || low.starts_with("ev ") { return Some(l.pick("文件搜索", "EVERYTHING").into()); }
        if low == "cb" || low.starts_with("cb ") { return Some(l.pick("剪贴板", "CLIPBOARD").into()); }
        if low == "w" || low.starts_with("w ") { return Some(l.pick("窗口切换", "WINDOWS").into()); }
        if low == "kill" || low.starts_with("kill ") || low == "ps" || low.starts_with("ps ") {
            return Some(l.pick("进程管理", "PROCESS").into());
        }
        if low.starts_with("= ") || low.starts_with("b64 ") || low.starts_with("b64d ") {
            return Some(l.pick("计算", "CALC").into());
        }
        if low == "snip" || low.starts_with("snip ") { return Some(l.pick("片段", "SNIPPET").into()); }
        if let Some(first) = low.split_whitespace().next() {
            if self.plugin_host.matches_keyword(first) { return Some(l.pick("插件", "PLUGIN").into()); }
            if self.config.read().map(|c| c.web_searches.iter().any(|w| w.keyword.eq_ignore_ascii_case(first))).unwrap_or(false) && low.contains(' ') {
                return Some(l.pick("网页搜索", "WEB").into());
            }
        }
        if self.active_filter != SearchFilter::All {
            if let SearchFilter::Custom(idx) = self.active_filter
                && let Some(lbl) = self.config.read().ok().and_then(|c| c.custom_filters.get(idx as usize).map(|t| t.label.clone())) {
                    return Some(lbl);
                }
            return Some(self.active_filter.label(l == Lang::Zh).into());
        }
        None
    }

    pub(super) fn attached_capsule_label(&self) -> Option<String> {
        let l = self.lang;
        match self.attached.as_ref()? {
            AttachedContext::Image { width, height, .. } => Some(match l {
                Lang::Zh => format!("📎 图片 {width}×{height}"),
                Lang::En => format!("📎 Img {width}×{height}"),
            }),
            AttachedContext::Files { paths } => Some(match l {
                Lang::Zh => format!("📎 {} 个文件", paths.len()),
                Lang::En => format!("📎 {} file(s)", paths.len()),
            }),
        }
    }
}
