#![cfg_attr(not(windows), allow(dead_code))]

//! Native OS multi-format Save-As dialog (`PNG / JPEG / BMP`) for screenshots & Pin windows.

use crate::export::default_save_dir;
use std::path::{Path, PathBuf};

fn last_save_dir_file() -> PathBuf {
    tomoyo_core::data_dir().join("capture_last_save_dir.txt")
}

pub fn load_last_save_dir_from(state_file: &Path) -> Option<PathBuf> {
    let raw = std::fs::read_to_string(state_file).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let dir = PathBuf::from(trimmed);
    dir.is_dir().then_some(dir)
}

pub fn save_last_save_dir_to(state_file: &Path, dir: &Path) {
    if !dir.is_dir() {
        return;
    }
    if let Some(parent) = state_file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(state_file, dir.to_string_lossy().as_bytes());
}

pub fn preferred_save_dir(configured_dir: &str) -> PathBuf {
    load_last_save_dir_from(&last_save_dir_file()).unwrap_or_else(|| default_save_dir(configured_dir))
}

pub fn ensure_image_extension(path: PathBuf, filter_idx: u32) -> PathBuf {
    if path.extension().is_some() {
        return path;
    }
    let ext = match filter_idx {
        2 => "jpg",
        3 => "bmp",
        _ => "png",
    };
    path.with_extension(ext)
}

#[cfg(windows)]
struct ComApartmentGuard(bool);

#[cfg(windows)]
impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize(); }
        }
    }
}

/// Opens the native Windows Save-As file dialog (`IFileSaveDialog`) supporting PNG/JPEG/BMP,
/// remembering the last chosen folder, and returns `None` if cancelled.
#[cfg(windows)]
pub fn prompt_save_image_path(
    owner: Option<windows::Win32::Foundation::HWND>,
    configured_dir: &str,
) -> Option<PathBuf> {
    use std::ffi::c_void;
    use windows::core::{w, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileSaveDialog, IFileSaveDialog, IShellItem, SHCreateItemFromParsingName,
        FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST,
        SIGDN_FILESYSPATH,
    };

    let init_dir = preferred_save_dir(configured_dir);
    let default_name = format!("Tomoyo_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));

    unsafe {
        let _com = ComApartmentGuard(CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok());
        let dialog: IFileSaveDialog =
            CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let cur_opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(
            cur_opts | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
        );
        let _ = dialog.SetTitle(w!("保存截图"));
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("PNG 无损图片 (*.png)"), pszSpec: w!("*.png") },
            COMDLG_FILTERSPEC { pszName: w!("JPEG 图片 (*.jpg)"), pszSpec: w!("*.jpg;*.jpeg") },
            COMDLG_FILTERSPEC { pszName: w!("BMP 位图 (*.bmp)"), pszSpec: w!("*.bmp") },
        ];
        let _ = dialog.SetFileTypes(&filters);
        let _ = dialog.SetFileTypeIndex(1);
        let _ = dialog.SetDefaultExtension(w!("png"));
        let _ = dialog.SetFileName(&HSTRING::from(&default_name));
        let dir_w = HSTRING::from(&init_dir.to_string_lossy().replace('/', "\\"));
        if let Ok(folder_item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&dir_w, None) {
            let _ = dialog.SetFolder(&folder_item);
        }
        if dialog.Show(owner).is_err() {
            return None;
        }
        let filter_idx = dialog.GetFileTypeIndex().unwrap_or(1);
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let picked = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const c_void));
        let final_path = ensure_image_extension(PathBuf::from(picked?), filter_idx);
        if let Some(parent) = final_path.parent() {
            save_last_save_dir_to(&last_save_dir_file(), parent);
        }
        Some(final_path)
    }
}

#[cfg(target_os = "linux")]
pub fn prompt_save_image_path(configured_dir: &str) -> Option<PathBuf> {
    use std::ffi::{c_char, c_int, c_void, CStr, CString};
    unsafe extern "C" {
        fn tomoyo_cap_save_dialog(
            init_dir: *const c_char,
            default_name: *const c_char,
            out_filter_idx: *mut c_int,
        ) -> *mut c_char;
        fn tomoyo_cap_free(p: *mut c_void);
    }

    let init_dir = preferred_save_dir(configured_dir);
    let _ = std::fs::create_dir_all(&init_dir);
    let default_name = format!("Tomoyo_{}.png", chrono::Local::now().format("%Y%m%d_%H%M%S"));
    let c_dir = CString::new(init_dir.to_string_lossy().as_ref()).ok()?;
    let c_name = CString::new(default_name).ok()?;
    let mut filter_idx: c_int = 1;
    let raw = unsafe { tomoyo_cap_save_dialog(c_dir.as_ptr(), c_name.as_ptr(), &mut filter_idx) };
    if raw.is_null() {
        return None;
    }
    let picked = unsafe { CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { tomoyo_cap_free(raw.cast()); }
    let final_path = ensure_image_extension(PathBuf::from(picked), filter_idx.max(1) as u32);
    if let Some(parent) = final_path.parent() {
        save_last_save_dir_to(&last_save_dir_file(), parent);
    }
    Some(final_path)
}

#[cfg(not(any(windows, target_os = "linux")))]
#[allow(dead_code)]
pub fn prompt_save_image_path(configured_dir: &str) -> Option<PathBuf> {
    Some(crate::export::default_save_path(configured_dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ensures_image_extension_and_roundtrips_last_save_dir() {
        assert_eq!(
            ensure_image_extension(PathBuf::from(r"C:\shot\demo"), 1),
            PathBuf::from(r"C:\shot\demo.png")
        );
        assert_eq!(
            ensure_image_extension(PathBuf::from(r"C:\shot\demo"), 2),
            PathBuf::from(r"C:\shot\demo.jpg")
        );
        assert_eq!(
            ensure_image_extension(PathBuf::from(r"C:\shot\demo"), 3),
            PathBuf::from(r"C:\shot\demo.bmp")
        );
        assert_eq!(
            ensure_image_extension(PathBuf::from(r"C:\shot\demo.jpg"), 1),
            PathBuf::from(r"C:\shot\demo.jpg")
        );

        let dir = std::env::temp_dir().join(format!("tomoyo_save_dir_{}", std::process::id()));
        let state = dir.join("last.txt");
        let _ = std::fs::create_dir_all(&dir);
        save_last_save_dir_to(&state, &dir);
        assert_eq!(load_last_save_dir_from(&state), Some(dir.clone()));
        save_last_save_dir_to(&state, &dir.join("missing_subdir"));
        assert_eq!(load_last_save_dir_from(&state), Some(dir.clone()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
