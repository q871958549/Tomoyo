//! Windows registry (`Run`, `RunOnce`, `StartupApproved`) & Startup folder enumerator.

use super::{
    decode_startup_approved, dedup_and_sort, encode_startup_approved, entry_exists_check,
    extract_exe_path, StartupEntry, StartupSource, StartupStatus,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_BINARY,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SAM_FLAGS, REG_SZ, REG_VALUE_TYPE,
};

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUNONCE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\RunOnce";
const WOW_RUN_SUBKEY: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPR_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\StartupApproved\Run";
const APPR_RUN32: &str = r"Software\Microsoft\Windows\CurrentVersion\StartupApproved\Run32";
const APPR_FOLDER: &str =
    r"Software\Microsoft\Windows\CurrentVersion\StartupApproved\StartupFolder";
const TOMOYO_TASK_CACHE: &str =
    r"Software\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree\TomoyoAutostart";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn resolve_user_startup_folder() -> String {
    std::env::var("APPDATA")
        .ok()
        .map(|d| {
            PathBuf::from(d)
                .join(r"Microsoft\Windows\Start Menu\Programs\Startup")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|| "shell:startup".into())
}

pub fn resolve_common_startup_folder() -> String {
    std::env::var("PROGRAMDATA")
        .ok()
        .map(|d| {
            PathBuf::from(d)
                .join(r"Microsoft\Windows\Start Menu\Programs\StartUp")
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|| "shell:common startup".into())
}

fn open_reg(root: HKEY, subkey: &str, access: REG_SAM_FLAGS) -> Result<HKEY, u32> {
    let kw = wide(subkey);
    let mut hkey = HKEY::default();
    let st = unsafe { RegOpenKeyExW(root, PCWSTR(kw.as_ptr()), Some(0), access, &mut hkey) };
    if st == ERROR_SUCCESS { Ok(hkey) } else { Err(st.0) }
}

fn enum_reg_values<F: FnMut(&str, u32, &[u8])>(root: HKEY, subkey: &str, mut cb: F) {
    let Ok(hkey) = open_reg(root, subkey, KEY_READ) else { return };
    let mut idx = 0u32;
    let mut name_buf = vec![0u16; 512];
    let mut data_buf = vec![0u8; 4096];
    loop {
        let mut nlen = name_buf.len() as u32;
        let mut dlen = data_buf.len() as u32;
        let mut ty = 0u32;
        let res = unsafe {
            RegEnumValueW(
                hkey,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut nlen,
                None,
                Some(&mut ty),
                Some(data_buf.as_mut_ptr()),
                Some(&mut dlen),
            )
        };
        idx += 1;
        if res == ERROR_NO_MORE_ITEMS {
            break;
        }
        if res == ERROR_SUCCESS {
            let name = String::from_utf16_lossy(&name_buf[..nlen as usize]);
            cb(name.trim(), ty, &data_buf[..dlen as usize]);
        }
    }
    unsafe { let _ = RegCloseKey(hkey); }
}

fn read_approved_map(root: HKEY, subkey: &str) -> HashMap<String, StartupStatus> {
    let mut map = HashMap::new();
    enum_reg_values(root, subkey, |name, ty, data| {
        if ty == REG_BINARY.0 && !name.is_empty() {
            map.insert(name.to_lowercase(), decode_startup_approved(data));
        }
    });
    map
}

fn read_run_key(
    root: HKEY,
    subkey: &str,
    source: StartupSource,
    approved: Option<&HashMap<String, StartupStatus>>,
    out: &mut Vec<StartupEntry>,
) {
    enum_reg_values(root, subkey, |name, ty, data| {
        if (ty != REG_SZ.0 && ty != REG_EXPAND_SZ.0) || data.len() < 2 || name.is_empty() {
            return;
        }
        let u16s: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        let command = String::from_utf16_lossy(&u16s).trim().to_string();
        if command.is_empty() {
            return;
        }
        let exe_path = extract_exe_path(&command);
        let exe_exists = entry_exists_check(exe_path.as_deref(), None);
        let status = approved
            .and_then(|m| m.get(&name.to_lowercase()).copied())
            .unwrap_or(StartupStatus::Enabled);
        let is_tomoyo = name.eq_ignore_ascii_case("Tomoyo")
            || exe_path
                .as_deref()
                .is_some_and(|p| p.to_ascii_lowercase().ends_with("tomoyo.exe"));
        out.push(StartupEntry {
            name: name.to_string(),
            command,
            exe_path,
            exe_exists,
            source,
            status,
            location: source.location(),
            is_tomoyo,
        });
    });
}

fn read_startup_folder(
    dir: &str,
    source: StartupSource,
    approved: &HashMap<String, StartupStatus>,
    out: &mut Vec<StartupEntry>,
) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for ent in rd.flatten() {
        let path = ent.path();
        if path.is_dir() {
            continue;
        }
        let fname = ent.file_name().to_string_lossy().into_owned();
        if fname.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let display = Path::new(&fname)
            .file_stem()
            .filter(|_| fname.to_ascii_lowercase().ends_with(".lnk"))
            .and_then(|s| s.to_str())
            .unwrap_or(&fname)
            .to_string();
        let full = path.to_string_lossy().into_owned();
        let status = approved
            .get(&fname.to_lowercase())
            .copied()
            .unwrap_or(StartupStatus::Enabled);
        let is_tomoyo = fname.to_ascii_lowercase().contains("tomoyo");
        out.push(StartupEntry {
            name: display,
            command: full.clone(),
            exe_path: Some(full.clone()),
            exe_exists: true,
            source,
            status,
            location: full,
            is_tomoyo,
        });
    }
}

fn has_tomoyo_autostart_task() -> bool {
    let Ok(hkey) = open_reg(HKEY_LOCAL_MACHINE, TOMOYO_TASK_CACHE, KEY_READ) else {
        return false;
    };
    let id_w = wide("Id");
    let mut ty = REG_VALUE_TYPE::default();
    let exists = unsafe {
        RegQueryValueExW(hkey, PCWSTR(id_w.as_ptr()), None, Some(&mut ty), None, None).is_ok()
    };
    unsafe { let _ = RegCloseKey(hkey); }
    exists
}

pub fn enumerate_startup_entries() -> Vec<StartupEntry> {
    let appr_hkcu = read_approved_map(HKEY_CURRENT_USER, APPR_RUN);
    let appr_hklm = read_approved_map(HKEY_LOCAL_MACHINE, APPR_RUN);
    let appr_hklm32 = read_approved_map(HKEY_LOCAL_MACHINE, APPR_RUN32);
    let appr_ufolder = read_approved_map(HKEY_CURRENT_USER, APPR_FOLDER);
    let appr_cfolder = read_approved_map(HKEY_LOCAL_MACHINE, APPR_FOLDER);

    let mut out = Vec::new();
    read_run_key(HKEY_CURRENT_USER, RUN_SUBKEY, StartupSource::HkcuRun, Some(&appr_hkcu), &mut out);
    read_run_key(HKEY_CURRENT_USER, RUNONCE_SUBKEY, StartupSource::HkcuRunOnce, None, &mut out);
    read_run_key(HKEY_LOCAL_MACHINE, RUN_SUBKEY, StartupSource::HklmRun, Some(&appr_hklm), &mut out);
    read_run_key(HKEY_LOCAL_MACHINE, WOW_RUN_SUBKEY, StartupSource::HklmRun32, Some(&appr_hklm32), &mut out);
    read_startup_folder(&resolve_user_startup_folder(), StartupSource::UserStartupFolder, &appr_ufolder, &mut out);
    read_startup_folder(&resolve_common_startup_folder(), StartupSource::CommonStartupFolder, &appr_cfolder, &mut out);

    if has_tomoyo_autostart_task() {
        let exe = std::env::current_exe()
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "tomoyo.exe".into());
        let exe_exists = Path::new(&exe).is_file();
        out.push(StartupEntry {
            name: "Tomoyo".into(),
            command: format!("\"{exe}\" --silent"),
            exe_path: Some(exe),
            exe_exists,
            source: StartupSource::TomoyoTask,
            status: StartupStatus::Enabled,
            location: StartupSource::TomoyoTask.location(),
            is_tomoyo: true,
        });
    }
    dedup_and_sort(&mut out);
    out
}

pub fn set_startup_item_enabled(source_code: &str, name: &str, enable: bool) -> Result<(), String> {
    let (root, subkey) = match source_code {
        "hkcu_run" => (HKEY_CURRENT_USER, APPR_RUN),
        "user_folder" => (HKEY_CURRENT_USER, APPR_FOLDER),
        "hklm_run" => (HKEY_LOCAL_MACHINE, APPR_RUN),
        "hklm_run32" => (HKEY_LOCAL_MACHINE, APPR_RUN32),
        "common_folder" => (HKEY_LOCAL_MACHINE, APPR_FOLDER),
        _ => return Err(format!("Unsupported startup source: {source_code}")),
    };
    let sub_w = wide(subkey);
    let name_w = wide(name);
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let payload = encode_startup_approved(enable, unix);

    let mut hkey = HKEY::default();
    let st = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(sub_w.as_ptr()),
            Some(0),
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if st != ERROR_SUCCESS {
        return Err(if st.0 == 5 {
            "权限不足（HKLM 系统级启动项需管理员权限，或点击「打开系统启动设置」修改）".into()
        } else {
            format!("打开 StartupApproved 失败 (code {})", st.0)
        });
    }
    let wr = unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), REG_BINARY, Some(&payload)) };
    unsafe { let _ = RegCloseKey(hkey); }
    if wr == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!("写入 StartupApproved 失败 (code {})", wr.0))
    }
}
