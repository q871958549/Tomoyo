//! Keyboard navigation, filter shortcuts, and launcher action hotkeys.

use super::{AppShell, EM_GETSEL};
use crate::actions::set_clipboard_text;
use tomoyo_protocol::SearchFilter;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

impl AppShell {
    pub(super) fn handle_nav_key(
        &mut self,
        vk: u16,
        ctrl_down: bool,
        alt_down: bool,
        shift_down: bool,
    ) {
        if alt_down && (b'1' as u16..=b'8' as u16).contains(&vk) {
            let idx = self.scroll_offset + (vk - b'1' as u16) as usize;
            if idx < self.results.len() {
                self.selected = idx;
                self.execute_selected(0);
            }
            return;
        }

        if ctrl_down && (b'1' as u16..=b'9' as u16).contains(&vk) {
            let idx = (vk - b'1' as u16) as usize;
            let tabs = self.visible_filter_tabs();
            if let Some(t) = tabs.get(idx) {
                self.set_active_filter(t.filter);
            }
            return;
        }

        if ctrl_down && vk == VK_TAB.0 {
            let tabs = self.visible_filter_tabs();
            let next = self.active_filter.cycle_visible(&tabs, !shift_down);
            self.set_active_filter(next);
            return;
        }

        if ctrl_down && shift_down && !alt_down && vk == b'P' as u16
            && (self.trigger_selected_action_by_id("pin") || self.trigger_selected_action_by_id("toggle_pin"))
        {
            return;
        }

        if ctrl_down && !shift_down && !alt_down && vk == b'K' as u16 {
            if self.results.get(self.selected).is_some_and(|i| !i.actions.is_empty()) {
                self.action_menu_open = !self.action_menu_open;
                self.selected_action = 0;
                self.invalidate();
            }
            return;
        }

        if ctrl_down && !shift_down && !alt_down && vk == b'E' as u16 {
            self.open_selected_or_clipboard_workbench();
            return;
        }

        if ctrl_down && vk == b'D' as u16
            && self.trigger_selected_action_by_id("delete") {
                return;
            }

        if ctrl_down && vk == b'P' as u16 {
            self.preview_enabled = !self.preview_enabled;
            self.cached_preview_id = None;
            self.refresh_selected_preview();
            self.resize_to_fit_results();
            self.show_toast(if self.preview_enabled {
                self.lang.pick("已开启右侧实时预览 (Ctrl+P)", "Live Preview enabled (Ctrl+P)")
            } else {
                self.lang.pick("已关闭右侧实时预览 (Ctrl+P)", "Live Preview hidden (Ctrl+P)")
            });
            return;
        }

        if ctrl_down && vk == 0xBC {
            self.open_settings_center();
            return;
        }

        if ctrl_down && vk == b'C' as u16 {
            let (mut start, mut end) = (0u32, 0u32);
            unsafe {
                SendMessageW(
                    self.edit_hwnd,
                    EM_GETSEL,
                    Some(WPARAM(&mut start as *mut _ as usize)),
                    Some(LPARAM(&mut end as *mut _ as isize)),
                );
            }
            if start == end
                && let Some(txt) = self.results.get(self.selected).and_then(|i| i.copy_text.as_deref())
                    && set_clipboard_text(txt) {
                        self.show_toast(self.lang.pick("已复制选中项内容", "Copied selected result"));
                    }
            return;
        }

        match vk {
            x if x == VK_BACK.0 => {
                if self.attached.is_some() && self.current_query.is_empty() {
                    self.attached = None;
                    self.show_toast(self.lang.pick("已清除粘贴胶囊", "Cleared attached capsule"));
                    self.dispatch_query();
                    self.invalidate();
                }
            }
            x if x == VK_ESCAPE.0 => {
                if self.inter.inline_dock_pid.is_some() {
                    self.close_inline_dock();
                    self.resize_to_fit_results();
                    unsafe {
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.edit_hwnd));
                    }
                    self.show_toast(self.lang.pick("已关闭内嵌插件，返回搜索框", "Closed inline plugin"));
                    self.invalidate();
                } else if self.action_menu_open {
                    self.action_menu_open = false;
                    self.selected_action = 0;
                    self.invalidate();
                } else if !self.current_query.is_empty() {
                    self.cancel_pending_launch_hide();
                    self.set_query_text("");
                    self.invalidate();
                } else if self.attached.is_some() {
                    self.attached = None;
                    self.dispatch_query();
                    self.invalidate();
                } else if self.active_filter != SearchFilter::All {
                    self.set_active_filter(SearchFilter::All);
                } else {
                    self.hide_launcher();
                }
            }
            x if x == VK_TAB.0 => {
                if self.results.get(self.selected).is_some_and(|i| !i.actions.is_empty()) {
                    self.action_menu_open = !self.action_menu_open;
                    self.selected_action = 0;
                    self.invalidate();
                }
            }
            x if x == VK_DOWN.0 => self.move_selection(1),
            x if x == VK_UP.0 => self.move_selection(-1),
            x if x == VK_RETURN.0 => {
                if self.action_menu_open {
                    self.execute_selected(self.selected_action);
                } else if ctrl_down && shift_down {
                    if let Some(admin_idx) = self
                        .results
                        .get(self.selected)
                        .and_then(|it| it.actions.iter().position(|a| a.id == "run_admin"))
                    {
                        self.execute_selected(admin_idx);
                    } else {
                        self.execute_selected(0);
                    }
                } else if ctrl_down {
                    self.execute_selected(1);
                } else if shift_down {
                    self.execute_selected(2);
                } else {
                    self.execute_selected(0);
                }
            }
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: i32) {
        if self.action_menu_open {
            if let Some(item) = self.results.get(self.selected) {
                let len = item.actions.len();
                if len > 0 {
                    self.selected_action = if delta > 0 {
                        (self.selected_action + 1) % len
                    } else if self.selected_action == 0 {
                        len - 1
                    } else {
                        self.selected_action - 1
                    };
                    self.invalidate();
                }
            }
            return;
        }
        let len = self.results.len();
        if len == 0 {
            return;
        }
        self.selected = if delta > 0 {
            (self.selected + 1) % len
        } else if self.selected == 0 {
            len - 1
        } else {
            self.selected - 1
        };
        self.ensure_selected_visible();
        self.refresh_selected_preview();
        self.resize_to_fit_results();
        self.invalidate();
    }
}
