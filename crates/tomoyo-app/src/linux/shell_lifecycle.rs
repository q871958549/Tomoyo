//! Linux GTK3 shell theme/language sync, idle hibernation & clean teardown.

use crate::linux::shell_events;
use crate::linux::shell_state::{with_current_core, AppCore};
use crate::linux::{
    mi_collect, tomoyo_linux_add_timeout, tomoyo_linux_remove_source, tomoyo_linux_ui_destroy,
    tomoyo_linux_ui_queue_draw, tomoyo_linux_ui_set_placeholder, tomoyo_linux_ui_set_theme,
    tomoyo_wl_clip_start, tomoyo_wl_clip_stop,
};
use crate::renderer::ThemePalette;
use std::ffi::{c_int, c_void, CString};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tomoyo_core::{trim_working_set, Lang};

impl AppCore {
    pub(super) fn apply_entry_theme_and_placeholder(&self) {
        if self.ui.is_null() { return; }
        let (t, b, ac) = (self.theme.text_primary, self.theme.bg, self.theme.accent);
        let rgb = ((t.0 as u32) << 16) | ((t.1 as u32) << 8) | (t.2 as u32);
        let bgrgb = ((b.0 as u32) << 16) | ((b.1 as u32) << 8) | (b.2 as u32);
        let acrgb = ((ac.0 as u32) << 16) | ((ac.1 as u32) << 8) | (ac.2 as u32);
        let fam_css = tomoyo_core::format_css_font_stack(&self.typography.font_family, "sans-serif");
        let font_px = (self.typography.title_size as i32).clamp(15, 18);
        if let Ok(cf) = CString::new(fam_css) {
            unsafe { tomoyo_linux_ui_set_theme(self.ui, rgb, bgrgb, acrgb, cf.as_ptr(), font_px); }
        }
        unsafe { tomoyo_linux_ui_set_placeholder(self.ui, c"".as_ptr()); }
    }

    pub(super) fn apply_font_family(&mut self, family: &str, label: &str) {
        self.typography.font_family = family.to_string();
        tomoyo_core::sanitize_typography(&mut self.typography);
        self.apply_entry_theme_and_placeholder();
        if let Ok(mut cfg) = self.config.write() {
            cfg.typography = self.typography.clone();
            let _ = cfg.save();
        }
        let msg = match self.lang {
            Lang::Zh => format!("已切换字体：{label}"),
            Lang::En => format!("Font switched: {label}"),
        };
        self.show_toast(&msg);
        self.dispatch_query();
        self.invalidate();
    }

    pub(super) fn apply_theme(&mut self, name: &str, persist: bool) {
        self.theme = ThemePalette::from_name(name);
        self.theme_name = name.to_string();
        self.apply_entry_theme_and_placeholder();
        if persist && let Ok(mut cfg) = self.config.write() {
            cfg.theme = name.to_string();
            let _ = cfg.save();
        }
        self.invalidate();
    }

    pub(super) fn apply_language(&mut self, code: &str, persist: bool) {
        self.lang = Lang::from_code(code);
        self.apply_entry_theme_and_placeholder();
        if persist && let Ok(mut cfg) = self.config.write() {
            cfg.language = self.lang.code().to_string();
            let _ = cfg.save();
        }
        self.dispatch_query();
        self.invalidate();
    }

    pub(super) fn run_hibernate(&mut self) -> u64 {
        self.cancel_hibernate_timer();
        self.preview_loader.purge_worker();
        self.renderer.hibernate_release();
        self.results.clear();
        self.results.shrink_to_fit();
        self.cached_all_results.clear();
        self.cached_all_results.shrink_to_fit();
        self.cached_all_query.clear();
        self.cached_preview_id = None;
        self.cached_preview = None;
        let cycles = self.router.hibernate_trim();
        unsafe {
            mi_collect(true);
            mi_collect(true);
        }
        trim_working_set();
        cycles
    }

    pub(super) fn schedule_hibernate_timer(&mut self) {
        self.cancel_hibernate_timer();
        let secs = self.config.read().map(|c| c.hibernate_delay_secs).unwrap_or(5).max(1);
        unsafe extern "C" fn on_hib_timer(_d: *mut c_void) -> c_int {
            with_current_core(|st| {
                st.hibernate_source = 0;
                if !st.is_visible() { let _ = st.run_hibernate(); }
            });
            0
        }
        self.hibernate_source = unsafe { tomoyo_linux_add_timeout(secs * 1000, on_hib_timer, std::ptr::null_mut()) };
    }

    pub(super) fn cancel_hibernate_timer(&mut self) {
        if self.hibernate_source != 0 {
            unsafe { tomoyo_linux_remove_source(self.hibernate_source); }
            self.hibernate_source = 0;
        }
    }

    pub(super) fn shutdown_clean(&mut self) {
        if self.shutting_down { return; }
        self.shutting_down = true;
        self.cancel_hibernate_timer();
        self.stop_window_geom();
        self.alive.store(false, Ordering::Release);
        self.hotkeys.unregister_all();
        self.input_assist.shutdown();
        unsafe { crate::linux::tomoyo_linux_super_panel_close(); }
        self.plugin_host.shutdown_all();
        self.preview_loader.cancel_all();
        if self.wl_clip_active {
            unsafe { tomoyo_wl_clip_stop(); }
            self.wl_clip_active = false;
        }
        if !self.ui.is_null() {
            unsafe { tomoyo_linux_ui_destroy(self.ui); }
            self.ui = std::ptr::null_mut();
        }
    }

    pub(super) fn sync_clipboard_watcher(&mut self) {
        if unsafe { crate::linux::tomoyo_wl_clip_active() != 0 } {
            self.wl_clip_active = true;
            return;
        }
        self.wl_clip_active = unsafe { tomoyo_wl_clip_start(shell_events::on_wl_clip_cb) != 0 };
    }

    pub(super) fn invalidate(&self) {
        if !self.ui.is_null() { unsafe { tomoyo_linux_ui_queue_draw(self.ui); } }
    }

    pub(super) fn show_toast(&mut self, msg: &str) {
        self.toast = Some((msg.to_string(), Instant::now() + Duration::from_secs(3)));
        self.invalidate();
    }
}
