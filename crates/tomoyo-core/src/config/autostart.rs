//! Cross-platform login autostart management with Windows Task Scheduler elevation support.

#[cfg(any(windows, test))]
use std::path::Path;
use std::path::PathBuf;

/// Resolves the `tomoyo` / `tomoyo.exe` launcher path beside the current executable.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn resolve_tomoyo_exe() -> Result<PathBuf, String> {
    let cur = std::env::current_exe().map_err(|e| e.to_string())?;
    let target = if cfg!(windows) { "tomoyo.exe" } else { "tomoyo" };
    let sibling = cur.with_file_name(target);
    Ok(if sibling.is_file() { sibling } else { cur })
}

#[cfg(any(windows, test))]
pub(crate) fn is_runasadmin_flag_value(raw: &str) -> bool {
    raw.split_ascii_whitespace()
        .any(|token| token.eq_ignore_ascii_case("RUNASADMIN"))
}

#[cfg(any(windows, test))]
pub(crate) fn xml_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(any(windows, test))]
pub(crate) fn encode_utf16le_bom(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

#[cfg(any(windows, test))]
pub(crate) fn build_autostart_task_xml(
    exe: &Path,
    working_dir: &Path,
    user_id: Option<&str>,
) -> String {
    let user_tag = user_id
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(|u| format!("      <UserId>{}</UserId>\n", xml_escape(u)))
        .unwrap_or_default();
    let exe_esc = xml_escape(&exe.to_string_lossy());
    let dir_esc = xml_escape(&working_dir.to_string_lossy());
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\n\
           <RegistrationInfo><Description>Tomoyo desktop launcher autostart (--silent)</Description></RegistrationInfo>\n\
           <Triggers><LogonTrigger><Enabled>true</Enabled>\n{user_tag}    </LogonTrigger></Triggers>\n\
           <Principals><Principal id=\"Author\">\n{user_tag}      <LogonType>InteractiveToken</LogonType><RunLevel>HighestAvailable</RunLevel></Principal></Principals>\n\
           <Settings>\n\
             <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\n\
             <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\n\
             <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\n\
             <AllowHardTerminate>false</AllowHardTerminate>\n\
             <StartWhenAvailable>true</StartWhenAvailable>\n\
             <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>\n\
             <IdleSettings><StopOnIdleEnd>false</StopOnIdleEnd><RestartOnIdle>false</RestartOnIdle></IdleSettings>\n\
             <AllowStartOnDemand>true</AllowStartOnDemand><Enabled>true</Enabled><Hidden>false</Hidden>\n\
             <RunOnlyIfIdle>false</RunOnlyIfIdle><WakeToRun>false</WakeToRun>\n\
             <ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>5</Priority>\n\
           </Settings>\n\
           <Actions Context=\"Author\"><Exec><Command>{exe_esc}</Command><Arguments>--silent</Arguments><WorkingDirectory>{dir_esc}</WorkingDirectory></Exec></Actions>\n\
         </Task>\n"
    )
}

#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    super::autostart_win::is_autostart_enabled()
}

#[cfg(windows)]
pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    super::autostart_win::set_autostart_enabled(enable)
}

/// Automatically heals legacy `HKCU\...\Run\Tomoyo` entries into Task Scheduler `TomoyoAutostart`
/// (`HighestAvailable`) so Windows `RUNASADMIN` compat layers never cause silent `PID 0` boot skips.
#[cfg(windows)]
pub fn heal_windows_autostart_if_blocked() {
    super::autostart_win::heal_windows_autostart_if_blocked();
}

#[cfg(not(windows))]
pub fn heal_windows_autostart_if_blocked() {}

#[cfg(target_os = "linux")]
fn linux_autostart_file() -> Option<PathBuf> {
    if let Ok(cfg) = std::env::var("XDG_CONFIG_HOME")
        && !cfg.trim().is_empty()
    {
        return Some(PathBuf::from(cfg.trim()).join("autostart").join("tomoyo.desktop"));
    }
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join(".config").join("autostart").join("tomoyo.desktop"))
}

#[cfg(target_os = "linux")]
pub fn is_autostart_enabled() -> bool {
    let Some(path) = linux_autostart_file() else { return false; };
    let Ok(raw) = std::fs::read_to_string(path) else { return false; };
    !raw.lines().any(|l| {
        l.trim().eq_ignore_ascii_case("Hidden=true")
            || l.trim().eq_ignore_ascii_case("X-GNOME-Autostart-enabled=false")
    })
}

#[cfg(target_os = "linux")]
pub fn set_autostart_enabled(enable: bool) -> Result<(), String> {
    let Some(path) = linux_autostart_file() else {
        return Err("HOME 未设置，无法写入自启动项".into());
    };
    if !enable {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| format!("remove autostart: {e}"))?;
        }
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create autostart dir: {e}"))?;
    }
    let exe = resolve_tomoyo_exe()?;
    let desktop = format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=Tomoyo\n\
         Comment=Low-memory open desktop launcher\nExec=\"{}\" --silent\nIcon=tomoyo\n\
         Terminal=false\nCategories=Utility;\nX-KDE-autostart-after=panel\n\
         X-GNOME-Autostart-enabled=true\n",
        exe.display()
    );
    std::fs::write(&path, desktop).map_err(|e| format!("write autostart: {e}"))
}

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn is_autostart_enabled() -> bool { false }

#[cfg(all(not(windows), not(target_os = "linux")))]
pub fn set_autostart_enabled(_enable: bool) -> Result<(), String> {
    let _ = resolve_tomoyo_exe();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_runasadmin_token_accurately() {
        assert!(is_runasadmin_flag_value("~ RUNASADMIN"));
        assert!(is_runasadmin_flag_value("HIGHDPIAWARE runasadmin"));
        assert!(!is_runasadmin_flag_value("~ HIGHDPIAWARE"));
        assert!(!is_runasadmin_flag_value("MY_RUNASADMIN_NOTE"));
    }

    #[test]
    fn builds_escaped_highest_available_task_xml() {
        let xml = build_autostart_task_xml(
            Path::new(r"C:\Apps\Tomoyo & Tools\tomoyo.exe"),
            Path::new(r"C:\Apps\Tomoyo & Tools"),
            Some(r"PC\User<1>"),
        );
        assert!(xml.contains("encoding=\"UTF-16\""));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<Arguments>--silent</Arguments>"));
        assert!(xml.contains("<Command>C:\\Apps\\Tomoyo &amp; Tools\\tomoyo.exe</Command>"));
        assert!(xml.contains("<UserId>PC\\User&lt;1&gt;</UserId>"));
        let bytes = encode_utf16le_bom(&xml);
        assert!(bytes.starts_with(&[0xFF, 0xFE]));
    }
}
