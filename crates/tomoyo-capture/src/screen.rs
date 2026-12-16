//! Per-Monitor V2 DPI-aware virtual desktop snapshot (`BitBlt` BGRA DIB) & window snap geometry.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl ScreenRect {
    pub fn from_points(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        let left = x0.min(x1);
        let top = y0.min(y1);
        let right = x0.max(x1);
        let bottom = y0.max(y1);
        Self {
            x: left,
            y: top,
            w: (right - left).max(0),
            h: (bottom - top).max(0),
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    pub fn clamp_to(self, max_w: i32, max_h: i32) -> Self {
        let x0 = self.x.clamp(0, max_w);
        let y0 = self.y.clamp(0, max_h);
        let x1 = self.right().clamp(0, max_w);
        let y1 = self.bottom().clamp(0, max_h);
        Self {
            x: x0,
            y: y0,
            w: (x1 - x0).max(0),
            h: (y1 - y0).max(0),
        }
    }

    pub fn is_valid(self) -> bool {
        self.w >= 4 && self.h >= 4
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct DesktopSnapshot {
    pub origin_x: i32,
    pub origin_y: i32,
    pub width: i32,
    pub height: i32,
    /// Top-down 32-bit BGRA pixel buffer (`width * height * 4` bytes).
    pub bgra: Vec<u8>,
}

impl DesktopSnapshot {
    pub fn pixel_rgb(&self, x: i32, y: i32) -> (u8, u8, u8) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return (0, 0, 0);
        }
        let off = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        if off + 2 < self.bgra.len() {
            (self.bgra[off + 2], self.bgra[off + 1], self.bgra[off])
        } else {
            (0, 0, 0)
        }
    }

    pub fn crop_bgra(&self, rect: ScreenRect) -> Option<(u32, u32, Vec<u8>)> {
        let r = rect.clamp_to(self.width, self.height);
        if r.w <= 0 || r.h <= 0 {
            return None;
        }
        let mut out = vec![0u8; (r.w as usize) * (r.h as usize) * 4];
        let src_stride = (self.width as usize) * 4;
        let dst_stride = (r.w as usize) * 4;
        for row in 0..(r.h as usize) {
            let sy = (r.y as usize) + row;
            let src_off = sy * src_stride + (r.x as usize) * 4;
            let dst_off = row * dst_stride;
            out[dst_off..dst_off + dst_stride].copy_from_slice(&self.bgra[src_off..src_off + dst_stride]);
        }
        Some((r.w as u32, r.h as u32, out))
    }
}

#[cfg(windows)]
pub use crate::screen_win::{
    capture_virtual_desktop, enumerate_snap_windows, synthetic_dib_snapshot,
};

#[cfg(target_os = "linux")]
pub fn capture_virtual_desktop() -> Result<DesktopSnapshot, String> {
    unsafe extern "C" {
        fn tomoyo_cap_kwin_grab(ow: *mut i32, oh: *mut i32, olen: *mut usize) -> *mut u8;
        fn tomoyo_cap_x11_grab(ow: *mut i32, oh: *mut i32, olen: *mut usize) -> *mut u8;
        fn tomoyo_cap_free(p: *mut std::ffi::c_void);
    }
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if has_wayland {
        let (mut kw, mut kh, mut klen) = (0i32, 0i32, 0usize);
        let kptr = unsafe { tomoyo_cap_kwin_grab(&mut kw, &mut kh, &mut klen) };
        if !kptr.is_null() && kw > 0 && kh > 0 && klen > 0 {
            let bgra = unsafe { std::slice::from_raw_parts(kptr, klen) }.to_vec();
            unsafe { tomoyo_cap_free(kptr.cast()); }
            return Ok(DesktopSnapshot { origin_x: 0, origin_y: 0, width: kw, height: kh, bgra });
        }
    }

    let tmp = std::env::temp_dir().join(format!("tomoyo_cap_grab_{}.png", std::process::id()));
    let grabbed = has_wayland
        && (std::process::Command::new("grim")
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success())
            && tmp.is_file()
            || std::process::Command::new("spectacle")
                .args(["--fullscreen", "--background", "--nonotify", "--output"])
                .arg(&tmp)
                .status()
                .is_ok_and(|s| s.success())
                && tmp.is_file());
    if grabbed {
        let loaded = crate::export::load_png_as_bgra(&tmp);
        let _ = std::fs::remove_file(&tmp);
        if let Ok((w, h, bgra)) = loaded {
            return Ok(DesktopSnapshot { origin_x: 0, origin_y: 0, width: w as i32, height: h as i32, bgra });
        }
    }
    let _ = std::fs::remove_file(&tmp);

    let (mut w, mut h, mut len) = (0i32, 0i32, 0usize);
    let ptr = unsafe { tomoyo_cap_x11_grab(&mut w, &mut h, &mut len) };
    if ptr.is_null() || w <= 0 || h <= 0 || len == 0 {
        return Err("Linux 桌面抓屏失败（未检测到 KWin / grim / spectacle / X11）".into());
    }
    let bgra = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    unsafe { tomoyo_cap_free(ptr.cast()); }
    Ok(DesktopSnapshot { origin_x: 0, origin_y: 0, width: w, height: h, bgra })
}

#[cfg(not(windows))]
pub fn synthetic_dib_snapshot(width: i32, height: i32) -> Result<DesktopSnapshot, String> {
    if width <= 0 || height <= 0 {
        return Err("invalid synthetic dimensions".into());
    }
    let mut bgra = vec![0u8; (width as usize) * (height as usize) * 4];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let off = (y * (width as usize) + x) * 4;
            bgra[off] = (x & 0xFF) as u8;
            bgra[off + 1] = (y & 0xFF) as u8;
            bgra[off + 2] = ((x + y) & 0xFF) as u8;
            bgra[off + 3] = 255;
        }
    }
    Ok(DesktopSnapshot { origin_x: 0, origin_y: 0, width, height, bgra })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_bgra_snapshot_accurately_with_bounds_clamping() {
        let mut bgra = vec![0u8; 4 * 4 * 4];
        // Mark pixel (2, 1) as RGB(10, 20, 30) -> BGRA(30, 20, 10, 255)
        let off = (4 + 2) * 4;
        bgra[off..off + 4].copy_from_slice(&[30, 20, 10, 255]);
        let snap = DesktopSnapshot {
            origin_x: -1920,
            origin_y: 0,
            width: 4,
            height: 4,
            bgra,
        };
        assert_eq!(snap.pixel_rgb(2, 1), (10, 20, 30));
        let (cw, ch, cropped) = snap.crop_bgra(ScreenRect { x: 1, y: 1, w: 5, h: 2 }).unwrap();
        assert_eq!((cw, ch), (3, 2));
        // (2, 1) becomes (1, 0) in cropped buffer
        assert_eq!(&cropped[4..8], &[30, 20, 10, 255]);
    }
}
