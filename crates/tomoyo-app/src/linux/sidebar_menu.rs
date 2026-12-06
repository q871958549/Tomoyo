//! Linux filter sidebar context menu actions & custom-tab visibility commands.

use crate::linux::shell_state::{with_current_core, AppCore};
use crate::linux::{tomoyo_linux_show_popup, tomoyo_linux_ui_focus_entry, LinuxTrayMenuItem};
use crate::renderer::is_clipboard_mode_query;
use std::ffi::{c_void, CString};
use std::time::Instant;
use tomoyo_core::Lang;
use tomoyo_protocol::SearchFilter;

const CMD_SB_ADD: u32 = 8501;
const CMD_SB_HIDE_BUILTIN: u32 = 8502;
const CMD_SB_EDIT_CUSTOM: u32 = 8503;
const CMD_SB_DEL_CUSTOM: u32 = 8504;
const CMD_SB_SETTINGS_FILTERS: u32 = 8505;
const CMD_SB_RESTORE_ALL: u32 = 8506;
const CMD_SB_RESET_ORDER: u32 = 8507;
const CMD_SB_RESTORE_BASE: u32 = 8600;

unsafe extern "C" fn on_sidebar_menu_picked(_ctx: *mut c_void, id: u32) {
    with_current_core(|st| match id {
        0 => {
            st.menu_open = false;
            st.menu_closed_at = Some(Instant::now());
            if st.is_visible() && !st.ui.is_null() && !st.sidebar.modal_open {
                unsafe { tomoyo_linux_ui_focus_entry(st.ui); }
            }
        }
        0xFFFFFFFE => {
            st.menu_open = false;
            st.menu_closed_at = Some(Instant::now());
            if !st.sidebar.modal_open && st.menu_refocus && st.is_visible() && !st.ui.is_null() {
                st.menu_refocus = false;
                unsafe { tomoyo_linux_ui_focus_entry(st.ui); }
            }
        }
        _ => st.apply_sidebar_menu_command(id),
    });
}

impl AppCore {
    pub(super) fn show_sidebar_context_menu(&mut self, hit: crate::renderer::SidebarHit) {
        if is_clipboard_mode_query(&self.current_query) {
            return;
        }
        let l = self.lang;
        let tabs = self.visible_filter_tabs();
        let (hidden_list, has_custom_order) = self
            .config
            .read()
            .map(|c| (c.hidden_builtin_filters.clone(), !c.filter_tab_order.is_empty()))
            .unwrap_or_default();
        let target_tab = match hit {
            crate::renderer::SidebarHit::Tab(f) => Some(f),
            crate::renderer::SidebarHit::AddTag | crate::renderer::SidebarHit::Empty => None,
        };
        self.sidebar.menu_target = target_tab;
        let label_for = |f: SearchFilter| -> String {
            tabs.iter().find(|t| t.filter == f).map(|t| t.label.clone()).unwrap_or_else(|| f.label(l == Lang::Zh).into())
        };

        let mut owned: Vec<(CString, u32, i32, bool, bool)> = Vec::new();
        let mut push = |lbl: String, cmd: u32| {
            owned.push((CString::new(lbl).unwrap_or_default(), cmd, -1, false, false));
        };
        if let Some(f) = target_tab {
            let lbl = label_for(f);
            match f {
                SearchFilter::Custom(_) => {
                    push(format!("{}「{lbl}」…", l.pick("编辑标签", "Edit Tag")), CMD_SB_EDIT_CUSTOM);
                    push(format!("{}「{lbl}」", l.pick("删除标签", "Delete Tag")), CMD_SB_DEL_CUSTOM);
                    push("---".into(), 0);
                }
                SearchFilter::All => {}
                _ => {
                    push(format!("{}「{lbl}」", l.pick("隐藏内置标签", "Hide Built-in Tag")), CMD_SB_HIDE_BUILTIN);
                    push("---".into(), 0);
                }
            }
        }
        push(l.pick("新建自定义标签…", "New Custom Tag…").into(), CMD_SB_ADD);
        push(l.pick("打开设置管理全部标签…", "Manage Tags in Settings…").into(), CMD_SB_SETTINGS_FILTERS);
        if has_custom_order {
            push(l.pick("重置标签排序", "Reset Tab Order").into(), CMD_SB_RESET_ORDER);
        }
        if !hidden_list.is_empty() {
            push("---".into(), 0);
            for (i, hk) in hidden_list.iter().enumerate() {
                let b_lbl = SearchFilter::ALL
                    .iter()
                    .find(|f| f.id_key().eq_ignore_ascii_case(hk))
                    .map(|f| f.label(l == Lang::Zh).to_string())
                    .unwrap_or_else(|| hk.clone());
                push(format!("{}「{b_lbl}」", l.pick("恢复显示", "Restore")), CMD_SB_RESTORE_BASE + i as u32);
            }
            push(l.pick("恢复全部隐藏的内置标签", "Restore All Built-in Tags").into(), CMD_SB_RESTORE_ALL);
        }
        let items: Vec<LinuxTrayMenuItem> = owned
            .iter()
            .map(|(cs, cmd, p, ch, dis)| LinuxTrayMenuItem {
                label: cs.as_ptr(), cmd: *cmd, parent_idx: *p, checked: i32::from(*ch), disabled: i32::from(*dis),
            })
            .collect();
        self.menu_open = true;
        self.menu_closed_at = None;
        self.menu_refocus = true;
        unsafe { tomoyo_linux_show_popup(self.ui, items.as_ptr(), items.len(), on_sidebar_menu_picked, std::ptr::null_mut()); }
    }

    pub(super) fn apply_sidebar_menu_command(&mut self, cmd: u32) {
        let target_tab = self.sidebar.menu_target.take();
        let zh = self.lang == Lang::Zh;
        match cmd {
            CMD_SB_ADD => { self.menu_refocus = false; self.schedule_tag_dialog(None); }
            CMD_SB_EDIT_CUSTOM => {
                self.menu_refocus = false;
                if let Some(SearchFilter::Custom(idx)) = target_tab { self.schedule_tag_dialog(Some(idx as usize)); }
            }
            CMD_SB_DEL_CUSTOM => {
                if let Some(SearchFilter::Custom(idx)) = target_tab {
                    let i = idx as usize;
                    let removed = self.config.write().ok().and_then(|mut cfg| {
                        (i < cfg.custom_filters.len()).then(|| {
                            let lbl = cfg.custom_filters.remove(i).label;
                            let _ = cfg.sanitize();
                            let _ = cfg.save();
                            lbl
                        })
                    });
                    if let Some(lbl) = removed {
                        match self.active_filter {
                            SearchFilter::Custom(cur) if cur as usize == i => self.active_filter = SearchFilter::All,
                            SearchFilter::Custom(cur) if (cur as usize) > i => self.active_filter = SearchFilter::Custom(cur - 1),
                            _ => {}
                        }
                        self.dispatch_query();
                        self.show_toast(&format!("{}「{lbl}」", if zh { "已删除标签：" } else { "Deleted tag: " }));
                    }
                }
            }
            CMD_SB_HIDE_BUILTIN => {
                if let Some(f) = target_tab && f != SearchFilter::All {
                    if let Ok(mut cfg) = self.config.write() {
                        let key = f.id_key().to_string();
                        if !cfg.hidden_builtin_filters.iter().any(|k| k.eq_ignore_ascii_case(&key)) {
                            cfg.hidden_builtin_filters.push(key);
                            let _ = cfg.sanitize();
                            let _ = cfg.save();
                        }
                    }
                    if self.active_filter == f { self.active_filter = SearchFilter::All; }
                    self.dispatch_query();
                }
            }
            CMD_SB_SETTINGS_FILTERS => { self.menu_refocus = false; self.open_settings_center_at(Some("search:filters")); }
            CMD_SB_RESET_ORDER => {
                if let Ok(mut cfg) = self.config.write() { cfg.filter_tab_order.clear(); let _ = cfg.save(); }
                self.invalidate();
                self.show_toast(if zh { "已恢复默认标签顺序" } else { "Restored default tab order" });
            }
            CMD_SB_RESTORE_ALL => {
                if let Ok(mut cfg) = self.config.write() { cfg.hidden_builtin_filters.clear(); let _ = cfg.save(); }
                self.dispatch_query();
            }
            c if c >= CMD_SB_RESTORE_BASE => {
                let idx = (c - CMD_SB_RESTORE_BASE) as usize;
                let removed = if let Ok(mut cfg) = self.config.write() && idx < cfg.hidden_builtin_filters.len() {
                    cfg.hidden_builtin_filters.remove(idx);
                    let _ = cfg.save();
                    true
                } else {
                    false
                };
                if removed {
                    self.dispatch_query();
                }
            }
            _ => {}
        }
    }
}
