//! Linux GTK3/Cairo/Pango `AppShell` core state, lifecycle, query worker, layout & self-test.

use crate::linux::hotkeys::{HotkeyAction, HotkeyManager};
use crate::linux::ipc::{schedule_on_ui, start_ipc_listeners};
use crate::linux::render_pango::LinuxRenderer;
use crate::linux::shell_query::{spawn_query_worker, QueryJob};
use crate::linux::{
    ensure_tray_icon_png, tomoyo_linux_tray_setup, tomoyo_linux_ui_create,
    tomoyo_linux_ui_get_entry_text, tomoyo_linux_ui_hide, tomoyo_linux_ui_is_visible,
    tomoyo_linux_ui_queue_draw, tomoyo_linux_ui_resize, tomoyo_linux_ui_set_entry_bounds,
    tomoyo_linux_ui_set_entry_text, tomoyo_linux_ui_show, tomoyo_wl_clip_start,
};
use crate::linux::shell_events;
use crate::linux::sidebar_ctrl::SidebarState;
use crate::preview_loader::AsyncPreviewLoader;
use crate::renderer::{FilterCounts, ThemePalette, MAX_WINDOW_WIDTH_DIP, MIN_WINDOW_WIDTH_DIP};
use std::cell::RefCell;
use std::ffi::{c_void, CStr, CString};
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tomoyo_core::{
    Lang, QueryRouter, ResolvedPreview, TomoyoConfig, TypographyConfig, UpdateManager,
};
use tomoyo_plugin_host::{ActivePluginTrayAction, PluginHost};
use tomoyo_protocol::{AttachedContext, ClipboardSnapshot, ResultItem, SearchFilter};
use tomoyo_providers::everything_linux::is_linux_file_search_available;

thread_local! {
    static CURRENT_CORE: RefCell<Option<Weak<RefCell<AppCore>>>> = const { RefCell::new(None) };
}

pub(super) fn with_current_core<F: FnOnce(&mut AppCore)>(f: F) {
    let weak = CURRENT_CORE.with(|c| c.borrow().clone());
    if let Some(w) = weak
        && let Some(rc) = w.upgrade()
        && let Ok(mut guard) = rc.try_borrow_mut()
    {
        f(&mut guard);
    }
}

pub struct AppCore {
    pub(super) ui: *mut c_void,
    pub(super) config: Arc<RwLock<TomoyoConfig>>,
    pub(super) router: Arc<QueryRouter>,
    pub(super) plugin_host: Arc<PluginHost>,
    pub(super) last_clip_snapshot: Option<ClipboardSnapshot>,
    pub(super) last_rich_clip_at: Option<Instant>,
    pub(super) wl_clip_active: bool,
    pub(super) updater: Arc<UpdateManager>,
    pub(super) renderer: LinuxRenderer,
    pub(super) preview_loader: AsyncPreviewLoader,
    pub(super) hotkeys: HotkeyManager,
    pub(super) lang: Lang,
    pub(super) theme_name: String,
    pub(super) theme: ThemePalette,
    pub(super) current_query: String,
    pub(super) results: Vec<ResultItem>,
    pub(super) selected: usize,
    pub(super) scroll_offset: usize,
    pub(super) hovered: Option<usize>,
    pub(super) filter_counts: Option<FilterCounts>,
    pub(super) counts_query: String,
    pub(super) cached_all_query: String,
    pub(super) cached_all_results: Vec<ResultItem>,
    pub(super) active_filter: SearchFilter,
    pub(super) hovered_filter: Option<SearchFilter>,
    pub(super) hovered_logo: bool,
    pub(super) sidebar: SidebarState,
    pub(super) show_filter_bar: bool,
    pub(super) typography: TypographyConfig,
    pub(super) preview_enabled: bool,
    pub(super) preview_width_dip: i32,
    pub(super) list_width_dip: i32,
    pub(super) max_visible_rows: usize,
    pub(super) custom_height_dip: Option<i32>,
    pub(super) last_applied_height_dip: i32,
    pub(super) last_geom_change_at: Option<Instant>,
    pub(super) geom_save_source: u32,
    pub(super) kwin_pos: *mut c_void,
    pub(super) dpi_scale: f32,
    pub(super) custom_pos: Option<(i32, i32)>,
    pub(super) dragging_divider: bool,
    pub(super) scrollbar: crate::linux::scrollbar_ctrl::ScrollbarState,
    pub(super) action_menu_open: bool,
    pub(super) selected_action: usize,
    pub(super) menu_open: bool,
    pub(super) menu_closed_at: Option<Instant>,
    pub(super) menu_refocus: bool,
    pub(super) launching_row: Option<(usize, bool)>,
    pub(super) toast: Option<(String, Instant)>,
    pub(super) attached: Option<AttachedContext>,
    pub(super) cached_preview_id: Option<String>,
    pub(super) cached_preview: Option<ResolvedPreview>,
    pub(super) query_tx: Sender<QueryJob>,
    pub(super) query_in_flight: Arc<AtomicUsize>,
    pub(super) suppress_clipboard: Arc<AtomicBool>,
    pub(super) alive: Arc<AtomicBool>,
    pub(super) shutting_down: bool,
    pub(super) plugin_exec_in_flight: bool,
    pub(super) shown_at: Instant,
    pub(super) hibernate_source: u32,
    pub(super) everything_ok: bool,
    pub(super) tray_plugin_actions: Vec<ActivePluginTrayAction>,
    pub(super) hotkey_ctx: tomoyo_core::HotkeyContextState,
    pub(super) last_pointer_zone: i32,
}

impl AppCore {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_rc(
        config: Arc<RwLock<TomoyoConfig>>,
        router: Arc<QueryRouter>,
        plugin_host: Arc<PluginHost>,
        updater: Arc<UpdateManager>,
        font_regular: &'static str,
        install_tray: bool,
    ) -> Result<Rc<RefCell<Self>>, String> {
        let cfg = config.read().map(|c| c.clone()).unwrap_or_default();
        let (query_tx, query_rx) = mpsc::channel::<QueryJob>();
        let query_in_flight = Arc::new(AtomicUsize::new(0));
        let alive = Arc::new(AtomicBool::new(true));
        let theme = ThemePalette::from_name(&cfg.theme);

        let core = Rc::new(RefCell::new(AppCore {
            ui: std::ptr::null_mut(),
            config: Arc::clone(&config),
            router: Arc::clone(&router),
            plugin_host: Arc::clone(&plugin_host),
            last_clip_snapshot: None,
            last_rich_clip_at: None,
            wl_clip_active: false,
            updater,
            renderer: LinuxRenderer::new(font_regular),
            preview_loader: AsyncPreviewLoader::new(),
            hotkeys: if install_tray { HotkeyManager::new() } else { HotkeyManager::new_inactive() },
            lang: cfg.lang(),
            theme_name: cfg.theme.clone(),
            theme,
            current_query: String::new(),
            results: Vec::new(),
            selected: 0,
            scroll_offset: 0,
            hovered: None,
            filter_counts: None,
            counts_query: String::new(),
            cached_all_query: String::new(),
            cached_all_results: Vec::new(),
            active_filter: SearchFilter::All,
            hovered_filter: None,
            hovered_logo: false,
            sidebar: SidebarState::default(),
            show_filter_bar: cfg.show_filter_bar,
            typography: cfg.typography.clone(),
            preview_enabled: cfg.auto_preview,
            preview_width_dip: cfg.window.preview_width_dip.clamp(220, 620),
            list_width_dip: cfg.window.width_dip.clamp(MIN_WINDOW_WIDTH_DIP, MAX_WINDOW_WIDTH_DIP),
            max_visible_rows: cfg.window.max_visible_rows.clamp(4, 18),
            custom_height_dip: cfg.window.custom_height_dip.map(|v| v.clamp(92, 1080)),
            last_applied_height_dip: 0,
            last_geom_change_at: None,
            geom_save_source: 0,
            kwin_pos: std::ptr::null_mut(),
            dpi_scale: 1.0,
            custom_pos: cfg.window.custom_x.zip(cfg.window.custom_y),
            dragging_divider: false,
            scrollbar: Default::default(),
            action_menu_open: false,
            selected_action: 0,
            menu_open: false,
            menu_closed_at: None,
            menu_refocus: false,
            launching_row: None,
            toast: None,
            attached: None,
            cached_preview_id: None,
            cached_preview: None,
            query_tx,
            query_in_flight: Arc::clone(&query_in_flight),
            suppress_clipboard: Arc::new(AtomicBool::new(false)),
            alive: Arc::clone(&alive),
            shutting_down: false,
            plugin_exec_in_flight: false,
            shown_at: Instant::now(),
            hibernate_source: 0,
            everything_ok: is_linux_file_search_available(),
            tray_plugin_actions: Vec::new(),
            hotkey_ctx: tomoyo_core::HotkeyContextState::new(),
            last_pointer_zone: 0,
        }));

        CURRENT_CORE.with(|c| *c.borrow_mut() = Some(Rc::downgrade(&core)));
        spawn_query_worker(router, query_rx, query_in_flight);

        if install_tray {
            let core_ptr = Rc::as_ptr(&core) as *mut c_void;
            let ui = unsafe {
                tomoyo_linux_ui_create(
                    core_ptr,
                    shell_events::on_draw_cb,
                    shell_events::on_key_cb,
                    shell_events::on_mouse_cb,
                    shell_events::on_configure_cb,
                    shell_events::on_text_changed_cb,
                    shell_events::on_paste_cb,
                    shell_events::on_focus_out_cb,
                    shell_events::on_clip_change_cb,
                    shell_events::on_tray_cmd_cb,
                )
            };
            if ui.is_null() {
                return Err("GTK3 初始化失败 (无可用 Wayland/X11 显示服务器)".into());
            }
            {
                let mut c = core.borrow_mut();
                c.ui = ui;
                c.init_kwin_pos_bridge(core_ptr);
                crate::linux::compositor::log_compositor_capabilities();
                crate::linux::hotkey_avoid::sync_hotkey_avoidance(
                    cfg.suspend_hotkeys_in_fullscreen,
                    &cfg.hotkey_excluded_apps,
                    &cfg.super_panel.excluded_apps,
                );
                c.apply_entry_theme_and_placeholder();
                c.hotkeys.register_all(&cfg, &plugin_host);
                c.hotkeys.set_handler(|act| {
                    with_current_core(|st| {
                        if st.hotkeys.is_paused() {
                            return;
                        }
                        if matches!(act, HotkeyAction::ToggleLocalContext) {
                            st.toggle_local_context_override();
                            return;
                        }
                        let is_sp = matches!(act, HotkeyAction::SuperPanel);
                        let toggle_visible = matches!(act, HotkeyAction::ToggleMain) && st.is_visible();
                        if !toggle_visible
                            && !st.hotkey_ctx.is_local_override()
                            && (st.hotkeys.is_auto_yielded() || crate::linux::hotkey_avoid::should_avoid_hotkey(is_sp))
                        {
                            return;
                        }
                        match act {
                            HotkeyAction::ToggleMain => st.toggle_launcher(),
                            HotkeyAction::SuperPanel => st.open_super_panel(),
                            HotkeyAction::ToggleLocalContext => {}
                            HotkeyAction::Plugin(hk) => st.handle_plugin_hotkey(hk),
                            HotkeyAction::Flow(id) => st.execute_workflow(&id, ""),
                        }
                    });
                });
                if let Some(tray_icon) = ensure_tray_icon_png()
                    && let Ok(ip) = CString::new(tray_icon.to_string_lossy().as_ref())
                    && let Ok(hl) = CString::new(format!("Tomoyo ({})", c.hotkeys.active_label))
                {
                    unsafe { tomoyo_linux_tray_setup(ui, ip.as_ptr(), hl.as_ptr()); }
                    c.rebuild_tray_menu();
                }
                c.preview_loader.set_notify_callback(|| {
                    schedule_on_ui(|| with_current_core(|st| {
                        st.refresh_selected_preview(); st.resize_to_fit();
                        st.invalidate();
                    }));
                });
                if let Some(msg) = c.hotkeys.conflict_msg.clone() {
                    tracing::warn!("{msg}");
                }
            }
            start_ipc_listeners(alive, |line| {
                with_current_core(|st| st.handle_ipc_line(&line));
            });
            core.borrow_mut().sync_clipboard_watcher();
        }

        Ok(core)
    }

    pub(super) fn sync_clipboard_watcher(&mut self) {
        if unsafe { crate::linux::tomoyo_wl_clip_active() != 0 } {
            self.wl_clip_active = true;
            return;
        }
        self.wl_clip_active = unsafe { tomoyo_wl_clip_start(shell_events::on_wl_clip_cb) != 0 };
    }

    pub(super) fn is_visible(&self) -> bool {
        !self.ui.is_null() && unsafe { tomoyo_linux_ui_is_visible(self.ui) != 0 }
    }

    pub(super) fn show_launcher_with_query(&mut self, query: Option<&str>) {
        self.cancel_hibernate_timer();
        self.sync_clipboard_watcher();
        self.menu_open = false;
        self.menu_closed_at = None;
        self.menu_refocus = false;
        if let Some(q) = query {
            self.set_query_text(q);
        } else if !self.ui.is_null() {
            let ptr = unsafe { tomoyo_linux_ui_get_entry_text(self.ui) };
            if !ptr.is_null() {
                self.current_query = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
            }
        }
        self.dispatch_query();
        self.shown_at = Instant::now();
        if !self.ui.is_null() {
            let (x, y, w, h) = self.compute_show_geometry();
            unsafe { tomoyo_linux_ui_show(self.ui, x, y, w, h); }
            crate::linux::compositor::present_wayland_window("Tomoyo", Some((x, y)), false);
            self.layout_entry(w);
            self.invalidate();
        }
    }

    pub(super) fn toggle_launcher(&mut self) {
        if self.is_visible() { self.hide_launcher(); } else { self.show_launcher_with_query(None); }
    }

    pub(super) fn hide_launcher(&mut self) {
        self.flush_geometry_on_hide();
        self.action_menu_open = false;
        self.menu_open = false;
        self.menu_closed_at = None;
        self.menu_refocus = false;
        self.dragging_divider = false;
        self.scrollbar = Default::default();
        self.hovered = None;
        self.hovered_filter = None;
        self.hovered_logo = false;
        self.sidebar.drag = None;
        self.sidebar.hovered_add_tag = false;
        self.sidebar.modal_open = false;
        self.active_filter = SearchFilter::All;
        if !self.ui.is_null() {
            unsafe { tomoyo_linux_ui_hide(self.ui); }
        }
        self.schedule_hibernate_timer();
    }

    pub(super) fn layout_entry(&self, w_dip: i32) {
        if self.ui.is_null() { return; }
        let mut right_margin = 16;
        if self.active_mode_badge().is_some() { right_margin += 96; }
        if self.attached_capsule_label().is_some() { right_margin += 130; }
        let ew = (w_dip - 62 - right_margin).max(140);
        unsafe { tomoyo_linux_ui_set_entry_bounds(self.ui, 62, 14, ew, 34); }
    }

    pub(super) fn resize_to_fit(&mut self) {
        if !self.is_visible() { return; }
        let w = self.desired_width_dip();
        let h = self.desired_height_dip();
        self.last_applied_height_dip = h;
        unsafe { tomoyo_linux_ui_resize(self.ui, w, h); }
        self.layout_entry(w);
    }

    pub(super) fn set_query_text(&mut self, q: &str) {
        self.current_query = q.to_string();
        if !self.ui.is_null()
            && let Ok(cs) = CString::new(q)
        {
            unsafe { tomoyo_linux_ui_set_entry_text(self.ui, cs.as_ptr()); }
        }
        self.dispatch_query();
    }

    pub(super) fn invalidate(&self) {
        if !self.ui.is_null() { unsafe { tomoyo_linux_ui_queue_draw(self.ui); } }
    }

    pub(super) fn show_toast(&mut self, msg: &str) {
        self.toast = Some((msg.to_string(), Instant::now() + Duration::from_secs(3)));
        self.invalidate();
    }
}
