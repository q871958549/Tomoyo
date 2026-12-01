//! High-DPI native Windows Shell icon extraction & premultiplied-alpha HQ resampling.
//!
//! Replaces legacy 32x32 `SHGFI_LARGEICON` + nearest-neighbor `DrawIconEx` with:
//! 1. `IShellItemImageFactory::GetImage` at 2x supersampled resolution (`64..=128 px`) for
//!    crisp Hi-DPI `.exe`, `.lnk`, `.ico`, folders, documents, and `shell:AppsFolder\*` UWP icons.
//! 2. `SHGetImageList(SHIL_EXTRALARGE)` (48x48) -> `SHGFI_LARGEICON` (32x32) `HICON` fallback
//!    with proper `hbmColor` + `hbmMask` alpha recovery.
//! 3. Tight bounding-box un-padding (fixes Windows Shell's legacy top-left corner padding quirk).
//! 4. Premultiplied Lanczos-2 / box-area downsampling to the exact physical pixel grid so icons
//!    blit 1:1 on our 32-bit BGRA surface with zero jaggies, zero dark halos, and zero `HICON` leaks.

use crate::icon_resample::{
    resample_rgba_premul, soften_binary_silhouette_edges, unpad_corner_anchored,
};
pub use crate::icon_resample::DecodedRgba;
use std::ffi::c_void;
use windows::core::PCWSTR;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::UI::Controls::IImageList;
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetImageList,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES,
    SHIL_EXTRALARGE, SHIL_JUMBO, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};

#[allow(dead_code)]
const _: fn(&[u8], u32, u32, u32, u32) -> DecodedRgba = resample_rgba_premul;

struct OwnedHBitmap(HBITMAP);
impl Drop for OwnedHBitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }
}

struct OwnedHIcon(HICON);
impl Drop for OwnedHIcon {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

#[inline]
fn has_per_file_icon(path: &str) -> bool {
    std::path::Path::new(path).extension().and_then(|s| s.to_str()).is_some_and(|e| {
        ["exe", "lnk", "ico", "cur", "url", "appref-ms", "msc", "cpl"]
            .iter()
            .any(|k| e.eq_ignore_ascii_case(k))
    })
}

/// Extracts a razor-sharp straight-alpha RGBA icon resampled to exact `target_px x target_px`.
pub fn extract_shell_icon_rgba(path: &str, target_px: u32) -> Option<DecodedRgba> {
    let dst = target_px.clamp(16, 128);
    let need_hidpi = dst > 48;
    let req = (dst * 2).clamp(64, 128) as i32;
    let raw = if path.starts_with("shell:") {
        extract_via_image_factory(path, req)?
    } else if need_hidpi && (has_per_file_icon(path) || std::path::Path::new(path).is_dir()) {
        extract_via_image_factory(path, req)
            .or_else(|| extract_via_shell_image_list(path, false, true))
            .or_else(|| extract_via_shgetfileinfo(path))?
    } else {
        let attr_fast = !has_per_file_icon(path) && !std::path::Path::new(path).is_dir();
        extract_via_shell_image_list(path, attr_fast, need_hidpi)
            .or_else(|| extract_via_shgetfileinfo(path))?
    };

    let (sw, sh, rgba) = unpad_corner_anchored(raw.0, raw.1, raw.2);
    if sw == dst && sh == dst {
        return Some((sw, sh, rgba));
    }
    Some(resample_rgba_premul(&rgba, sw, sh, dst, dst))
}

fn extract_via_image_factory(path: &str, req_px: i32) -> Option<DecodedRgba> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let hbmp = factory
            .GetImage(SIZE { cx: req_px, cy: req_px }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;
        let _guard = OwnedHBitmap(hbmp);
        let (w, h, mut bgra) = read_bitmap_bgra(hbmp)?;
        let (has_alpha, has_rgb) = scan_alpha_and_rgb(&bgra);
        if !has_alpha {
            if !has_rgb {
                return None;
            }
            if path.starts_with("shell:") {
                for px in bgra.as_chunks_mut::<4>().0 {
                    px[3] = 255;
                }
            } else {
                // Rare legacy 24-bit bitmap with zero alpha channel: defer to HICON mask path.
                return None;
            }
        }
        Some((w, h, bgra_to_straight_rgba(&bgra)))
    }
}

fn extract_via_shell_image_list(path: &str, use_attr_fastpath: bool, prefer_jumbo: bool) -> Option<DecodedRgba> {
    if path.starts_with("shell:") { return None; }
    let p = std::path::Path::new(path);
    let attr_fast = use_attr_fastpath && p.extension().is_some() && !p.is_dir();
    let (attrs, flags) = if attr_fast {
        (FILE_ATTRIBUTE_NORMAL, SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES)
    } else {
        (Default::default(), SHGFI_SYSICONINDEX)
    };
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        if SHGetFileInfoW(PCWSTR(wide.as_ptr()), attrs, Some(&mut shfi), std::mem::size_of::<SHFILEINFOW>() as u32, flags) == 0 {
            return None;
        }
        let lists = if prefer_jumbo { [SHIL_JUMBO as i32, SHIL_EXTRALARGE as i32] } else { [SHIL_EXTRALARGE as i32, SHIL_EXTRALARGE as i32] };
        for list_id in lists {
            if let Ok(img_list) = SHGetImageList::<IImageList>(list_id)
                && let Ok(hicon) = img_list.GetIcon(shfi.iIcon, 0)
            {
                let _guard = OwnedHIcon(hicon);
                if let Some(res) = hicon_to_rgba(hicon) { return Some(res); }
            }
        }
        None
    }
}

fn extract_via_shgetfileinfo(path: &str) -> Option<DecodedRgba> {
    if path.starts_with("shell:") {
        return None;
    }
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            Default::default(),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if res == 0 || shfi.hIcon.is_invalid() {
            return None;
        }
        let _guard = OwnedHIcon(shfi.hIcon);
        hicon_to_rgba(shfi.hIcon)
    }
}

unsafe fn hicon_to_rgba(hicon: HICON) -> Option<DecodedRgba> {
    let mut info = ICONINFO::default();
    if unsafe { GetIconInfo(hicon, &mut info) }.is_err() {
        return None;
    }
    let _color_guard = OwnedHBitmap(info.hbmColor);
    let _mask_guard = OwnedHBitmap(info.hbmMask);
    if info.hbmColor.is_invalid() {
        return None;
    }
    let (w, h, mut bgra) = unsafe { read_bitmap_bgra(info.hbmColor)? };
    let (has_alpha, _) = scan_alpha_and_rgb(&bgra);
    if !has_alpha && !info.hbmMask.is_invalid() {
        if let Some((mw, mh, mask)) = unsafe { read_bitmap_bgra(info.hbmMask) }
            && mw == w && mh >= h
        {
            for i in 0..(w as usize * h as usize) {
                bgra[i * 4 + 3] = if mask[i * 4] == 0 { 255 } else { 0 };
            }
            soften_binary_silhouette_edges(&mut bgra, w as usize, h as usize);
        } else {
            for px in bgra.as_chunks_mut::<4>().0 { px[3] = 255; }
        }
    }
    Some((w, h, bgra_to_straight_rgba(&bgra)))
}

unsafe fn read_bitmap_bgra(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            hbmp.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bm as *mut _ as *mut c_void),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight == 0 {
        return None;
    }
    let w = bm.bmWidth as u32;
    let h = bm.bmHeight.unsigned_abs();
    if w > 512 || h > 512 {
        return None;
    }
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return None;
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    let lines = unsafe {
        GetDIBits(
            hdc,
            hbmp,
            0,
            h,
            Some(buf.as_mut_ptr() as *mut c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };
    unsafe {
        let _ = DeleteDC(hdc);
    }
    (lines > 0).then_some((w, h, buf))
}

fn scan_alpha_and_rgb(bgra: &[u8]) -> (bool, bool) {
    let mut has_alpha = false;
    let mut has_rgb = false;
    for px in bgra.as_chunks::<4>().0 {
        if px[3] != 0 {
            has_alpha = true;
        }
        if px[0] != 0 || px[1] != 0 || px[2] != 0 {
            has_rgb = true;
        }
        if has_alpha && has_rgb {
            break;
        }
    }
    (has_alpha, has_rgb)
}

/// Converts BGRA (either straight or Windows premultiplied ARGB) into clean straight RGBA.
fn bgra_to_straight_rgba(bgra: &[u8]) -> Vec<u8> {
    // Detect premultiplied vs straight: in premultiplied ARGB, R/G/B never exceed A.
    let mut is_premul = true;
    for px in bgra.as_chunks::<4>().0 {
        let a = px[3];
        if px[0] > a || px[1] > a || px[2] > a {
            is_premul = false;
            break;
        }
    }
    let mut out = vec![0u8; bgra.len()];
    for (src, dst) in bgra.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        let a = src[3];
        if a == 0 {
            continue;
        }
        if is_premul && a < 255 {
            let af = a as f32;
            dst[0] = ((src[2] as f32 * 255.0 / af).round()).clamp(0.0, 255.0) as u8;
            dst[1] = ((src[1] as f32 * 255.0 / af).round()).clamp(0.0, 255.0) as u8;
            dst[2] = ((src[0] as f32 * 255.0 / af).round()).clamp(0.0, 255.0) as u8;
            dst[3] = a;
        } else {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = a;
        }
    }
    out
}
