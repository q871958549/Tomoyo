//! Cross-platform bounded image decoder, fast dimension probe, EXIF orientation normalizer,
//! and box+bilinear resizer without adding external `image` crate dependencies.

#[cfg(windows)]
use crate::pixel_contract::{MAX_MASTER_EDGE, MAX_MASTER_PIXELS};
use crate::wic_thumb::{decode_png_rgba_bytes, scale_rgba_bilinear};
use std::io::Read;
use std::path::Path;

const MAX_IMAGE_FILE_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(windows)]
const MAX_PIXEL_COUNT: u64 = MAX_MASTER_PIXELS;

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn is_supported_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "gif" | "tif" | "tiff" | "ico"
    )
}

pub fn probe_image_dimensions(path: &Path) -> Option<(u32, u32)> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_IMAGE_FILE_BYTES {
        return None;
    }
    if let Some((w, h)) = probe_png_dimensions(path) {
        return Some((w, h));
    }
    let orient = read_jpeg_exif_orientation(path).unwrap_or(1);
    let raw = probe_platform_dimensions(path)?;
    Some(if orient >= 5 { (raw.1, raw.0) } else { raw })
}

fn probe_png_dimensions(path: &Path) -> Option<(u32, u32)> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut hdr = [0u8; 24];
    f.read_exact(&mut hdr).ok()?;
    if &hdr[..8] != b"\x89PNG\r\n\x1a\n" || &hdr[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(hdr[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(hdr[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(windows)]
fn probe_platform_dimensions(path: &Path) -> Option<(u32, u32)> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, IWICImagingFactory, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    let mut must_uninit = false;
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_ok() {
            must_uninit = true;
        }
        let res = (|| {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let path_w = HSTRING::from(path.to_string_lossy().as_ref());
            let dec = factory
                .CreateDecoderFromFilename(&path_w, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
                .ok()?;
            let frame = dec.GetFrame(0).ok()?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&mut w, &mut h).ok()?;
            (w > 0 && h > 0).then_some((w, h))
        })();
        if must_uninit {
            CoUninitialize();
        }
        res
    }
}

#[cfg(target_os = "linux")]
fn probe_platform_dimensions(path: &Path) -> Option<(u32, u32)> {
    let (sw, sh, _, _, _) = crate::linux_sys::decode_image_rgba(path, 16, 16)?;
    (sw > 0 && sh > 0).then_some((sw, sh))
}

#[cfg(not(any(windows, target_os = "linux")))]
fn probe_platform_dimensions(_path: &Path) -> Option<(u32, u32)> {
    None
}

pub fn decode_image_rgba_bounded(path: &Path, max_dim: u32) -> Result<DecodedImage, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("读取图片失败 {}: {e}", path.display()))?;
    if meta.len() == 0 || meta.len() > MAX_IMAGE_FILE_BYTES {
        return Err(format!("图片大小超出限制: {}", path.display()));
    }
    let max_dim = max_dim.max(1);
    if probe_png_dimensions(path).is_some() {
        let bytes = std::fs::read(path).map_err(|e| format!("读取 PNG 失败: {e}"))?;
        if let Some((w, h, rgba)) = decode_png_rgba_bytes(&bytes) {
            let img = DecodedImage { width: w, height: h, rgba };
            if w <= max_dim && h <= max_dim {
                return Ok(img);
            }
            let (dw, dh) = fit_within(w, h, max_dim, max_dim);
            return Ok(resize_rgba_bilinear(&img, dw, dh));
        }
    }
    let orient = read_jpeg_exif_orientation(path).unwrap_or(1);
    let raw = decode_platform_rgba(path, max_dim)?;
    Ok(apply_exif_orientation(raw, orient))
}

#[cfg(windows)]
fn decode_platform_rgba(path: &Path, max_dim: u32) -> Result<DecodedImage, String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
        WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    let mut must_uninit = false;
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        if hr.is_ok() {
            must_uninit = true;
        }
        let res = (|| -> Result<DecodedImage, String> {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WIC factory: {e}"))?;
            let path_w = HSTRING::from(path.to_string_lossy().as_ref());
            let decoder = factory
                .CreateDecoderFromFilename(&path_w, None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
                .map_err(|e| format!("解码图片失败 {}: {e}", path.display()))?;
            let frame = decoder.GetFrame(0).map_err(|e| format!("WIC GetFrame: {e}"))?;
            let (mut sw, mut sh) = (0u32, 0u32);
            frame.GetSize(&mut sw, &mut sh).map_err(|e| format!("WIC GetSize: {e}"))?;
            if sw == 0 || sh == 0 || sw > MAX_MASTER_EDGE || sh > MAX_MASTER_EDGE {
                return Err("图片尺寸无效或超过 24000px 上限".into());
            }
            let (mut dw, mut dh) = fit_within(sw, sh, max_dim, max_dim);
            if (dw as u64) * (dh as u64) > MAX_PIXEL_COUNT {
                let s = (MAX_PIXEL_COUNT as f64 / ((dw as f64) * (dh as f64))).sqrt();
                dw = ((dw as f64 * s).floor() as u32).max(1);
                dh = ((dh as f64 * s).floor() as u32).max(1);
            }
            let scaler = factory.CreateBitmapScaler().map_err(|e| format!("WIC scaler: {e}"))?;
            scaler
                .Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant)
                .map_err(|e| format!("WIC scaler init: {e}"))?;
            let conv = factory.CreateFormatConverter().map_err(|e| format!("WIC converter: {e}"))?;
            conv.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("WIC format init: {e}"))?;
            let stride = dw * 4;
            let mut rgba = vec![0u8; (stride as usize) * (dh as usize)];
            conv.CopyPixels(std::ptr::null(), stride, &mut rgba)
                .map_err(|e| format!("WIC CopyPixels: {e}"))?;
            Ok(DecodedImage { width: dw, height: dh, rgba })
        })();
        if must_uninit {
            CoUninitialize();
        }
        res
    }
}

#[cfg(target_os = "linux")]
fn decode_platform_rgba(path: &Path, max_dim: u32) -> Result<DecodedImage, String> {
    let (_, _, w, h, rgba) = crate::linux_sys::decode_image_rgba(path, max_dim, max_dim)
        .ok_or_else(|| format!("无法解码图片: {}", path.display()))?;
    Ok(DecodedImage { width: w, height: h, rgba })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn decode_platform_rgba(path: &Path, _max_dim: u32) -> Result<DecodedImage, String> {
    Err(format!("当前平台不支持非 PNG 图片解码: {}", path.display()))
}

pub fn fit_within(sw: u32, sh: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if sw == 0 || sh == 0 {
        return (1, 1);
    }
    let scale = ((max_w as f64) / (sw as f64))
        .min((max_h as f64) / (sh as f64))
        .min(1.0);
    (
        ((sw as f64 * scale).round() as u32).max(1),
        ((sh as f64 * scale).round() as u32).max(1),
    )
}

/// Box-downsamples progressively by 2x when shrinking significantly, then refines with bilinear.
pub fn resize_rgba_bilinear(src: &DecodedImage, dst_w: u32, dst_h: u32) -> DecodedImage {
    let dst_w = dst_w.max(1);
    let dst_h = dst_h.max(1);
    if src.width == dst_w && src.height == dst_h {
        return src.clone();
    }
    let mut cur_w = src.width.max(1);
    let mut cur_h = src.height.max(1);
    let mut cur = src.rgba.clone();
    while cur_w >= dst_w * 2 && cur_h >= dst_h * 2 && cur_w >= 4 && cur_h >= 4 {
        let nw = (cur_w / 2).max(1);
        let nh = (cur_h / 2).max(1);
        let mut half = vec![0u8; (nw as usize) * (nh as usize) * 4];
        for y in 0..nh {
            let sy0 = (y * 2) as usize;
            let sy1 = (sy0 + 1).min(cur_h as usize - 1);
            for x in 0..nw {
                let sx0 = (x * 2) as usize;
                let sx1 = (sx0 + 1).min(cur_w as usize - 1);
                let i00 = (sy0 * cur_w as usize + sx0) * 4;
                let i10 = (sy0 * cur_w as usize + sx1) * 4;
                let i01 = (sy1 * cur_w as usize + sx0) * 4;
                let i11 = (sy1 * cur_w as usize + sx1) * 4;
                let di = (y as usize * nw as usize + x as usize) * 4;
                for c in 0..4 {
                    half[di + c] = ((cur[i00 + c] as u16 + cur[i10 + c] as u16 + cur[i01 + c] as u16 + cur[i11 + c] as u16 + 2) / 4) as u8;
                }
            }
        }
        cur_w = nw;
        cur_h = nh;
        cur = half;
    }
    let rgba = scale_rgba_bilinear(&cur, cur_w, cur_h, dst_w, dst_h);
    DecodedImage { width: dst_w, height: dst_h, rgba }
}

pub fn apply_exif_orientation(img: DecodedImage, orient: u16) -> DecodedImage {
    if orient <= 1 || orient > 8 || img.width == 0 || img.height == 0 {
        return img;
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let (nw, nh) = if orient >= 5 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; nw * nh * 4];
    for sy in 0..h {
        for sx in 0..w {
            let (dx, dy) = match orient {
                2 => (w - 1 - sx, sy),
                3 => (w - 1 - sx, h - 1 - sy),
                4 => (sx, h - 1 - sy),
                5 => (sy, sx),
                6 => (h - 1 - sy, sx),
                7 => (h - 1 - sy, w - 1 - sx),
                8 => (sy, w - 1 - sx),
                _ => (sx, sy),
            };
            let si = (sy * w + sx) * 4;
            let di = (dy * nw + dx) * 4;
            out[di..di + 4].copy_from_slice(&img.rgba[si..si + 4]);
        }
    }
    DecodedImage { width: nw as u32, height: nh as u32, rgba: out }
}

fn read_jpeg_exif_orientation(path: &Path) -> Option<u16> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 65_536];
    let n = f.read(&mut buf).ok()?;
    let data = &buf[..n];
    if data.len() < 12 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 4 <= data.len() {
        if data[pos] != 0xFF {
            break;
        }
        let marker = data[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        if (0xD0..=0xD8).contains(&marker) || marker == 0x00 || marker == 0x01 {
            pos += 2;
            continue;
        }
        let seg_len = u16::from_be_bytes([data[pos + 2], data[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > data.len() {
            break;
        }
        let payload = &data[pos + 4..pos + 2 + seg_len];
        if marker == 0xE1 && payload.starts_with(b"Exif\0\0") && payload.len() > 14 {
            return parse_tiff_orientation(&payload[6..]);
        }
        pos += 2 + seg_len;
    }
    None
}

fn parse_tiff_orientation(tiff: &[u8]) -> Option<u16> {
    if tiff.len() < 8 {
        return None;
    }
    let le = match &tiff[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |o: usize| -> Option<u16> {
        let s: [u8; 2] = tiff.get(o..o + 2)?.try_into().ok()?;
        Some(if le { u16::from_le_bytes(s) } else { u16::from_be_bytes(s) })
    };
    let u32_at = |o: usize| -> Option<u32> {
        let s: [u8; 4] = tiff.get(o..o + 4)?.try_into().ok()?;
        Some(if le { u32::from_le_bytes(s) } else { u32::from_be_bytes(s) })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let ifd0 = u32_at(4)? as usize;
    let count = u16_at(ifd0)? as usize;
    for i in 0..count.min(128) {
        let off = ifd0 + 2 + i * 12;
        if u16_at(off)? == 0x0112 {
            let val = u16_at(off + 8)?;
            return (1..=8).contains(&val).then_some(val);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_extensions_and_resizes_rgba() {
        assert!(is_supported_image_path(Path::new("a/receipt.JPG")));
        assert!(is_supported_image_path(Path::new("shot.webp")));
        assert!(!is_supported_image_path(Path::new("notes.md")));

        let src = DecodedImage {
            width: 4,
            height: 2,
            rgba: [20u8, 100, 220, 255].repeat(8),
        };
        let dst = resize_rgba_bilinear(&src, 2, 1);
        assert_eq!((dst.width, dst.height), (2, 1));
        assert_eq!(&dst.rgba[..4], &[20, 100, 220, 255]);
    }

    #[test]
    fn rotates_exif_orientations_accurately() {
        // 2x1: left=red, right=blue
        let src = DecodedImage {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let rot90 = apply_exif_orientation(src, 6);
        assert_eq!((rot90.width, rot90.height), (1, 2));
        assert_eq!(&rot90.rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(&rot90.rgba[4..8], &[0, 0, 255, 255]);
    }
}
