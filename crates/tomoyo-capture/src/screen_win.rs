//! Windows virtual desktop BitBlt capture, DWM cloaked/fullscreen enumeration, and GDI test surface.

#![cfg(windows)]

use crate::screen::{DesktopSnapshot, ScreenRect};

/// Captures the entire Windows virtual desktop across all monitors in native physical pixels.
pub fn capture_virtual_desktop() -> Result<DesktopSnapshot, String> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };

    unsafe {
        let origin_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let origin_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return Err("GetDC(screen) failed".into());
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        if mem_dc.is_invalid() {
            let _ = ReleaseDC(None, screen_dc);
            return Err("CreateCompatibleDC failed".into());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(h) if !h.is_invalid() && !bits.is_null() => h,
            _ => {
                let _ = DeleteDC(mem_dc);
                let _ = ReleaseDC(None, screen_dc);
                return Err("CreateDIBSection failed".into());
            }
        };

        let old = SelectObject(mem_dc, hbmp.into());
        let mut blit_res = BitBlt(
            mem_dc,
            0,
            0,
            width,
            height,
            Some(screen_dc),
            origin_x,
            origin_y,
            SRCCOPY | CAPTUREBLT,
        );
        if blit_res.is_err() {
            blit_res = BitBlt(
                mem_dc,
                0,
                0,
                width,
                height,
                Some(screen_dc),
                origin_x,
                origin_y,
                SRCCOPY,
            );
        }
        let blit_ok = blit_res.is_ok();

        let byte_len = (width as usize) * (height as usize) * 4;
        let bgra = if blit_ok {
            let mut buf = std::slice::from_raw_parts(bits as *const u8, byte_len).to_vec();
            for px in buf.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            buf
        } else {
            Vec::new()
        };

        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);

        if let Err(e) = blit_res {
            return Err(format!(
                "BitBlt virtual desktop ({origin_x},{origin_y} {width}x{height}) failed: {e}"
            ));
        }
        Ok(DesktopSnapshot {
            origin_x,
            origin_y,
            width,
            height,
            bgra,
        })
    }
}

/// Allocates and exercises a real 32-bit GDI `CreateDIBSection` offscreen surface and returns
/// a deterministic gradient snapshot for headless/locked-desktop CI self-tests.
pub fn synthetic_dib_snapshot(width: i32, height: i32) -> Result<DesktopSnapshot, String> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    unsafe {
        let mem_dc = CreateCompatibleDC(None);
        if mem_dc.is_invalid() {
            return Err("CreateCompatibleDC failed".into());
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hbmp = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(h) if !h.is_invalid() && !bits.is_null() => h,
            _ => {
                let _ = DeleteDC(mem_dc);
                return Err("CreateDIBSection failed".into());
            }
        };
        let old = SelectObject(mem_dc, hbmp.into());
        let len = (width as usize) * (height as usize) * 4;
        let slice = std::slice::from_raw_parts_mut(bits as *mut u8, len);
        for y in 0..height as usize {
            for x in 0..width as usize {
                let off = (y * width as usize + x) * 4;
                slice[off] = (x & 0xFF) as u8;
                slice[off + 1] = (y & 0xFF) as u8;
                slice[off + 2] = ((x + y) & 0xFF) as u8;
                slice[off + 3] = 255;
            }
        }
        let bgra = slice.to_vec();
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(mem_dc);
        Ok(DesktopSnapshot { origin_x: 0, origin_y: 0, width, height, bgra })
    }
}

pub struct WinSnapInfo {
    pub windows: Vec<ScreenRect>,
    pub fullscreen: Vec<ScreenRect>,
    pub monitors: Vec<ScreenRect>,
}

/// Enumerates visible top-level windows, borderless/fullscreen windows, and monitors.
pub fn enumerate_snap_windows(origin_x: i32, origin_y: i32, max_w: i32, max_h: i32) -> WinSnapInfo {
    use std::ffi::c_void;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongW, GetWindowRect, IsIconic, IsWindowVisible,
        GWL_EXSTYLE, GWL_STYLE, WS_CAPTION, WS_EX_TOOLWINDOW,
    };

    struct CollectCtx { origin_x: i32, origin_y: i32, max_w: i32, max_h: i32, out: WinSnapInfo }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() { return BOOL(1); }
            let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
            if (ex & WS_EX_TOOLWINDOW.0) != 0 {
                let mut cls = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls) as usize;
                let name = String::from_utf16_lossy(&cls[..n]);
                if name != "TomoyoLauncherWindowClass" {
                    return BOOL(1);
                }
            }
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut c_void, 4).is_ok() && cloaked != 0 {
                return BOOL(1);
            }
            let mut rc = RECT::default();
            let dwm_ok = DwmGetWindowAttribute(
                hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut rc as *mut _ as *mut c_void, std::mem::size_of::<RECT>() as u32,
            ).is_ok();
            if !dwm_ok && GetWindowRect(hwnd, &mut rc).is_err() { return BOOL(1); }
            let ctx = &mut *(lparam.0 as *mut CollectCtx);
            let sr = ScreenRect { x: rc.left - ctx.origin_x, y: rc.top - ctx.origin_y, w: rc.right - rc.left, h: rc.bottom - rc.top }
                .clamp_to(ctx.max_w, ctx.max_h);
            if sr.w < 48 || sr.h < 24 || ctx.out.windows.len() >= 64 { return BOOL(1); }
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                let mr = mi.rcMonitor;
                let mon_sr = ScreenRect { x: mr.left - ctx.origin_x, y: mr.top - ctx.origin_y, w: mr.right - mr.left, h: mr.bottom - mr.top }
                    .clamp_to(ctx.max_w, ctx.max_h);
                if mon_sr.is_valid() && !ctx.out.monitors.contains(&mon_sr) { ctx.out.monitors.push(mon_sr); }
                let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
                if (style & WS_CAPTION.0) == 0 && rc.left <= mr.left && rc.top <= mr.top && rc.right >= mr.right && rc.bottom >= mr.bottom {
                    ctx.out.fullscreen.push(sr);
                }
            }
            ctx.out.windows.push(sr);
            BOOL(1)
        }
    }

    let mut ctx = CollectCtx {
        origin_x, origin_y, max_w, max_h,
        out: WinSnapInfo { windows: Vec::with_capacity(32), fullscreen: Vec::new(), monitors: Vec::new() },
    };
    unsafe { let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut _ as isize)); }
    ctx.out
}
