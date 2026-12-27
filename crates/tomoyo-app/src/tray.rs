//! System tray icon & theme-matched context menu with RAII cleanup.

use crate::brand::generate_icon_bgra;
use crate::popup_menu::{show_themed_popup_menu, PopupEntry, PopupMenuStyle};
use crate::renderer::ThemePalette;
use tomoyo_core::Lang;
use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_REALTIME, NIF_TIP,
    NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, DestroyIcon, LoadImageW, SendMessageW, HICON, ICONINFO, ICON_BIG,
    ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE, WM_APP, WM_SETICON,
};

pub const WM_TRAY_CALLBACK: u32 = WM_APP + 10;

pub const MENU_ID_SHOW: u32 = 2001;
pub const MENU_ID_SETTINGS: u32 = 2002;
pub const MENU_ID_QUIT: u32 = 2007;
pub const MENU_ID_UPDATE: u32 = 2008;
pub const MENU_ID_TOGGLE_HOTKEYS: u32 = 2009;
pub const MENU_ID_SUPER_PANEL: u32 = 2010;
pub const MENU_ID_PLUGIN_TRAY_BASE: u32 = 2200;

pub struct TrayIcon {
    hwnd: HWND,
    hicon: HICON,
    owns_icon: bool,
    installed: bool,
    hotkey_label: String,
}

impl TrayIcon {
    pub fn install(hwnd: HWND, hotkey_label: &str) -> Self {
        let (hicon, owns_icon) = load_embedded_hicon()
            .map(|h| (h, false))
            .unwrap_or_else(|| (create_modern_white_hicon(32).unwrap_or_default(), true));

        if !hicon.is_invalid() {
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(windows::Win32::Foundation::WPARAM(ICON_SMALL as usize)),
                    Some(windows::Win32::Foundation::LPARAM(hicon.0 as isize)),
                );
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(windows::Win32::Foundation::WPARAM(ICON_BIG as usize)),
                    Some(windows::Win32::Foundation::LPARAM(hicon.0 as isize)),
                );
            }
        }

        let installed = apply_nid_icon(hwnd, hicon, hotkey_label, NIM_ADD);
        if !installed {
            tracing::warn!("Initial Shell_NotifyIconW(NIM_ADD) failed; will retry on TaskbarCreated");
        }
        Self {
            hwnd,
            hicon,
            owns_icon,
            installed,
            hotkey_label: hotkey_label.to_string(),
        }
    }

    /// Re-registers the tray icon after Explorer restarts (`TaskbarCreated` broadcast).
    pub fn reinstall(&mut self) {
        self.installed = apply_nid_icon(self.hwnd, self.hicon, &self.hotkey_label, NIM_ADD);
        tracing::info!(
            "Re-registered system tray icon after taskbar rebuild: ok={}",
            self.installed
        );
    }

    pub fn update_tooltip(&mut self, hotkey_label: &str) {
        self.hotkey_label = hotkey_label.to_string();
        if self.installed {
            let _ = apply_nid_icon(self.hwnd, self.hicon, &self.hotkey_label, NIM_MODIFY);
        } else {
            self.reinstall();
        }
    }

    /// Realtime only: a stale switch hint should never queue up after quiet
    /// hours. Empty text dismisses our previous hint before a screenshot.
    pub fn show_context_hint(&self, status: &str) {
        if !self.installed { return; }
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_INFO | NIF_REALTIME,
            dwInfoFlags: NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME,
            ..Default::default()
        };
        for (dst, ch) in data.szInfoTitle.iter_mut().zip("Tomoyo".encode_utf16()) { *dst = ch; }
        for (dst, ch) in data.szInfo.iter_mut().zip(status.encode_utf16().take(255)) { *dst = ch; }
        unsafe { let _ = Shell_NotifyIconW(NIM_MODIFY, &data); }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_context_menu(
        &self,
        lang: Lang,
        pal: ThemePalette,
        dpi_scale: f32,
        font_regular: &str,
        font_medium: &str,
        hotkeys_paused: bool,
        context: &str,
        main_hk: Option<&str>,
        super_panel_hotkey: Option<&str>,
        update_info: Option<(&str, bool)>,
        plugin_actions: &[tomoyo_plugin_host::ActivePluginTrayAction],
    ) -> Option<u32> {
        let hk_label = crate::renderer::format_tray_hotkey_toggle_label(lang, hotkeys_paused);
        let upd_label = crate::renderer::format_tray_update_label(lang, update_info);
        let mut entries = vec![
            PopupEntry::item(MENU_ID_SHOW, lang.pick("显示 Tomoyo", "Show Tomoyo"), main_hk, false),
            PopupEntry::item(
                MENU_ID_SUPER_PANEL,
                lang.pick("打开超级面板", "Open Super Panel"),
                super_panel_hotkey,
                false,
            ),
        ];
        if !plugin_actions.is_empty() {
            entries.push(PopupEntry::Separator);
            for (idx, act) in plugin_actions.iter().enumerate() {
                let label = if act.plugin_id == tomoyo_core::PLUGIN_CAPTURE && act.action_id == "run_region" {
                    lang.pick("区域截图 · 仅这一次截本机", "Region · Capture this PC once")
                } else { act.label.as_str() };
                entries.push(PopupEntry::item(
                    MENU_ID_PLUGIN_TRAY_BASE + idx as u32,
                    label,
                    None,
                    false,
                ));
            }
        }
        entries.extend([
            PopupEntry::Separator,
            PopupEntry::item_disabled(0, context, None, true),
            PopupEntry::item(MENU_ID_TOGGLE_HOTKEYS, hk_label, None, hotkeys_paused),
            PopupEntry::item(
                MENU_ID_SETTINGS,
                lang.pick("设置中心...", "Settings..."),
                Some("Ctrl+,"),
                false,
            ),
            PopupEntry::item(MENU_ID_UPDATE, upd_label, None, false),
            PopupEntry::Separator,
            PopupEntry::danger_item(MENU_ID_QUIT, lang.pick("退出 Tomoyo", "Exit Tomoyo"), None),
        ]);
        show_themed_popup_menu(
            PopupMenuStyle {
                pal,
                dpi_scale,
                font_regular,
                font_medium,
                align_bottom: true,
                owner: None,
            },
            &entries,
        )
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            if self.installed {
                let nid = NOTIFYICONDATAW {
                    cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                    hWnd: self.hwnd,
                    uID: 1,
                    ..Default::default()
                };
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            if self.owns_icon && !self.hicon.is_invalid() {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}

fn apply_nid_icon(
    hwnd: HWND,
    hicon: HICON,
    hotkey_label: &str,
    msg: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE,
) -> bool {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: hicon,
        ..Default::default()
    };

    let tip: Vec<u16> = format!("Tomoyo 效率启动器 ({hotkey_label})")
        .encode_utf16()
        .collect();
    for (dst, &src) in nid.szTip.iter_mut().zip(tip.iter()) {
        *dst = src;
    }

    unsafe { Shell_NotifyIconW(msg, &nid).as_bool() }
}

fn load_embedded_hicon() -> Option<HICON> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let h = LoadImageW(
            Some(hinst.into()),
            PCWSTR(std::ptr::without_provenance::<u16>(1)),
            IMAGE_ICON,
            32,
            32,
            LR_DEFAULTSIZE,
        )
        .ok()?;
        Some(HICON(h.0))
    }
}

pub fn create_modern_white_hicon(size: i32) -> Option<HICON> {
    let bgra = generate_icon_bgra(size);
    unsafe {
        let color_bmp: HBITMAP = CreateBitmap(size, size, 1, 32, Some(bgra.as_ptr() as *const _));
        let mask_bytes = vec![0u8; ((size * size) / 8) as usize];
        let mask_bmp: HBITMAP =
            CreateBitmap(size, size, 1, 1, Some(mask_bytes.as_ptr() as *const _));

        let info = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(color_bmp.into());
        let _ = DeleteObject(mask_bmp.into());
        icon
    }
}
