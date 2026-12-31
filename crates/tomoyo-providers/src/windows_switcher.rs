use std::sync::{Arc, RwLock};
use tomoyo_core::{score_match, IndexedText, Lang, Provider, TomoyoConfig};
use tomoyo_protocol::{ActionKind, ActionSpec, IconSpec, QueryContext, ResultCategory, ResultItem, SearchFilter};

/// Live desktop window switcher (`w <query>` or global match).
pub struct WindowsSwitcherProvider {
    config: Option<Arc<RwLock<TomoyoConfig>>>,
}

impl WindowsSwitcherProvider {
    pub fn new() -> Self {
        Self { config: None }
    }

    pub fn with_config(config: Arc<RwLock<TomoyoConfig>>) -> Self {
        Self { config: Some(config) }
    }
}

impl Default for WindowsSwitcherProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl Provider for WindowsSwitcherProvider {
    fn id(&self) -> &'static str {
        "builtin.windows"
    }

    fn name(&self) -> &'static str {
        "Window Switcher"
    }

    fn prefixes(&self) -> &'static [&'static str] {
        &["w"]
    }

    fn query(&self, ctx: &QueryContext) -> Vec<ResultItem> {
        let dedicated = ctx.keyword.is_some();
        let q = if dedicated {
            ctx.args.trim()
        } else {
            ctx.trimmed.as_str()
        };

        if !dedicated && (ctx.filter != SearchFilter::All || q.chars().count() < 2) {
            return Vec::new();
        }

        let lang = self
            .config
            .as_ref()
            .and_then(|c| c.read().ok().map(|g| g.lang()))
            .unwrap_or(Lang::Zh);
        let windows = enumerate_desktop_windows();
        let mut results = Vec::new();
        for (idx, (hwnd, title, exe_stem)) in windows.into_iter().enumerate() {
            let score = if q.is_empty() {
                7_500 - idx as i64 * 15
            } else {
                let s_title = score_match(q, &IndexedText::new(&title));
                let s_exe = (!exe_stem.is_empty())
                    .then(|| score_match(q, &IndexedText::new(&exe_stem)))
                    .flatten();
                let Some(s) = [s_title, s_exe].into_iter().flatten().max() else {
                    continue;
                };
                if dedicated {
                    s
                } else {
                    (s - 1_500).max(2_500)
                }
            };

            let base_sub = lang.pick("打开中的窗口 · 回车切换焦点", "Open Window · Enter to switch focus");
            let subtitle = if exe_stem.is_empty() {
                base_sub.into()
            } else {
                format!("{exe_stem} · {base_sub}")
            };

            results.push(ResultItem {
                id: format!("win:{hwnd}"),
                provider_id: self.id().into(),
                title: title.clone(),
                subtitle,
                category: ResultCategory::Window,
                score,
                icon: IconSpec::Monogram("W".into()),
                badge: Some("WIN".into()),
                copy_text: Some(title),
                actions: vec![ActionSpec {
                    id: "focus".into(),
                    label: lang.pick("切换到此窗口", "Switch to Window").into(),
                    shortcut: Some("Enter".into()),
                    kind: ActionKind::FocusWindow { hwnd },
                }],
                preview: None,
            });
        }

        results.sort_by_key(|a| std::cmp::Reverse(a.score));
        results.truncate(if dedicated { ctx.limit.min(20) } else { 4 });
        results
    }
}

#[cfg(windows)]
fn enumerate_desktop_windows() -> Vec<(isize, String, String)> {
    use windows::core::{BOOL, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOOLWINDOW,
    };

    unsafe fn read_window_exe_stem(hwnd: HWND) -> String {
        let mut pid: u32 = 0;
        let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 {
            return String::new();
        }
        let Ok(proc_h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            return String::new();
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let stem = if unsafe {
            QueryFullProcessImageNameW(proc_h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
        }
        .is_ok()
            && len > 0
        {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            std::path::Path::new(&full)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            String::new()
        };
        unsafe { let _ = CloseHandle(proc_h); }
        stem
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
                return BOOL(1);
            }
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
            {
                return BOOL(1);
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 || len > 512 {
                return BOOL(1);
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = GetWindowTextW(hwnd, &mut buf);
            if copied > 0 {
                let title = String::from_utf16_lossy(&buf[..copied as usize]);
                if title != "Program Manager" && title != "Tomoyo" {
                    let exe_stem = read_window_exe_stem(hwnd);
                    let list = &mut *(lparam.0 as *mut Vec<(isize, String, String)>);
                    list.push((hwnd.0 as isize, title, exe_stem));
                }
            }
            BOOL(1)
        }
    }

    let mut list: Vec<(isize, String, String)> = Vec::with_capacity(32);
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

#[cfg(target_os = "linux")]
mod linux_win {
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};
    use std::sync::{OnceLock, RwLock};

    static WINDOW_IDS: OnceLock<RwLock<HashMap<isize, String>>> = OnceLock::new();

    fn registry() -> &'static RwLock<HashMap<isize, String>> {
        WINDOW_IDS.get_or_init(|| RwLock::new(HashMap::new()))
    }

    pub fn enumerate_desktop_windows() -> Vec<(isize, String, String)> {
        let Some(rows) = tomoyo_core::linux_sys::dbus_krunner_windows() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(rows.len());
        let mut map = HashMap::with_capacity(rows.len());
        for (match_id, title, app_id) in rows {
            if title == "Tomoyo" || title.trim().is_empty() {
                continue;
            }
            let mut h = std::collections::hash_map::DefaultHasher::new();
            match_id.hash(&mut h);
            let token = ((h.finish() & (isize::MAX as u64)) as isize).max(1);
            let display = if app_id.is_empty() || title.to_lowercase().contains(&app_id.to_lowercase()) {
                title
            } else {
                format!("{title} ({app_id})")
            };
            map.insert(token, match_id);
            out.push((token, display, app_id));
        }
        if let Ok(mut guard) = registry().write() {
            *guard = map;
        }
        out
    }

    pub fn resolve_linux_window_id(token: isize) -> Option<String> {
        registry().read().ok()?.get(&token).cloned()
    }
}

#[cfg(target_os = "linux")]
pub use linux_win::resolve_linux_window_id;

#[cfg(target_os = "linux")]
fn enumerate_desktop_windows() -> Vec<(isize, String, String)> {
    linux_win::enumerate_desktop_windows()
}

#[cfg(all(not(windows), not(target_os = "linux")))]
fn enumerate_desktop_windows() -> Vec<(isize, String, String)> {
    Vec::new()
}
