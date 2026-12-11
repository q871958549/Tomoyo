//! Subprocess CLI runner for `--merge-spec`, `--merge-preview`, and `--merge-inspect`.

use crate::export::{copy_bgra_to_clipboard, default_save_dir, save_bgra_by_path};
use crate::image_merge::{compose_merged_image, ComposedImage, MergeSpec, SlotPlan};
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use tomoyo_core::image_decode::{
    decode_image_rgba_bounded, is_supported_image_path, probe_image_dimensions,
};
use tomoyo_core::pixel_contract::THUMB_MAX_EDGE;
use tomoyo_core::reveal_file_in_file_manager;

#[derive(Deserialize)]
struct InspectReq {
    paths: Vec<String>,
}

fn write_bgra_png_streaming<W: std::io::Write>(
    w: W,
    width: u32,
    height: u32,
    bgra: &[u8],
    preserve_alpha: bool,
) -> Result<(), String> {
    use std::io::Write;
    let mut enc = png::Encoder::new(w, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| format!("png header: {e}"))?;
    let mut stream = writer.stream_writer().map_err(|e| format!("png stream: {e}"))?;
    let row_bytes = (width as usize) * 4;
    let mut row = vec![0u8; row_bytes];
    for y in 0..(height as usize) {
        let src_row = &bgra[y * row_bytes..(y + 1) * row_bytes];
        for (src, dst) in src_row.as_chunks::<4>().0.iter().zip(row.as_chunks_mut::<4>().0.iter_mut()) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = if preserve_alpha { src[3] } else { 255 };
        }
        stream.write_all(&row).map_err(|e| format!("png row: {e}"))?;
    }
    stream.finish().map_err(|e| format!("png finish: {e}"))
}

fn encode_bgra_png_bytes(width: u32, height: u32, bgra: &[u8], preserve_alpha: bool) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    write_bgra_png_streaming(&mut out, width, height, bgra, preserve_alpha)?;
    Ok(out)
}

fn save_composed_image(dest: &Path, img: &ComposedImage) -> Result<(), String> {
    let ext = dest.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
    if ext == "png" {
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = std::fs::File::create(dest).map_err(|e| format!("创建 PNG 失败: {e}"))?;
        let mut buf = std::io::BufWriter::new(file);
        write_bgra_png_streaming(&mut buf, img.width, img.height, &img.bgra, img.transparent_bg)?;
        return std::io::Write::flush(&mut buf).map_err(|e| format!("写 PNG 失败: {e}"));
    }
    save_bgra_by_path(dest, img.width, img.height, &img.bgra)
}

fn build_merge_output_path(spec: &MergeSpec) -> PathBuf {
    let ext = if spec.format.eq_ignore_ascii_case("jpg") || spec.format.eq_ignore_ascii_case("jpeg") {
        "jpg"
    } else {
        "png"
    };
    let dir = default_save_dir(&spec.save_dir).join("Merged");
    let _ = std::fs::create_dir_all(&dir);
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let mut cand = dir.join(format!("Tomoyo_Merge_{ts}.{ext}"));
    if cand.exists() {
        let ms = chrono::Local::now().format("%3f");
        cand = dir.join(format!("Tomoyo_Merge_{ts}_{ms}.{ext}"));
    }
    cand
}

fn run_merge_spec(spec_path: &Path) -> serde_json::Value {
    let res = (|| -> Result<serde_json::Value, String> {
        let raw = std::fs::read_to_string(spec_path).map_err(|e| format!("读取配置失败: {e}"))?;
        let spec: MergeSpec = serde_json::from_str(&raw).map_err(|e| format!("解析拼图参数失败: {e}"))?;
        let composed = compose_merged_image(&spec)?;

        let mut saved_path: Option<PathBuf> = None;
        let mut saved_bytes: u64 = 0;
        if spec.save || spec.pin || spec.reveal {
            let out_path = build_merge_output_path(&spec);
            save_composed_image(&out_path, &composed)?;
            saved_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
            saved_path = Some(out_path);
        }

        let copied = if spec.copy {
            match copy_bgra_to_clipboard(composed.width, composed.height, &composed.bgra) {
                Ok(()) => true,
                Err(e) => {
                    eprintln!("[tomoyo-capture] clipboard copy warning: {e}");
                    false
                }
            }
        } else {
            false
        };
        if spec.reveal && let Some(p) = &saved_path {
            let _ = reveal_file_in_file_manager(&p.to_string_lossy());
        }

        Ok(json!({
            "ok": true,
            "width": composed.width,
            "height": composed.height,
            "full_width": composed.full_width,
            "full_height": composed.full_height,
            "scale": composed.scale,
            "downscaled": composed.downscaled,
            "bytes": saved_bytes,
            "path": saved_path.map(|p| p.to_string_lossy().into_owned()),
            "copied": copied,
            "count": composed.count,
        }))
    })();
    match res {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn run_merge_preview(spec_path: &Path) -> serde_json::Value {
    let res = (|| -> Result<serde_json::Value, String> {
        let raw = std::fs::read_to_string(spec_path).map_err(|e| format!("读取配置失败: {e}"))?;
        let mut spec: MergeSpec = serde_json::from_str(&raw).map_err(|e| format!("解析参数失败: {e}"))?;
        spec.max_dim = Some(spec.max_dim.unwrap_or(1120).min(1280));
        let composed = compose_merged_image(&spec)?;
        let png_bytes = encode_bgra_png_bytes(composed.width, composed.height, &composed.bgra, true)?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
        Ok(json!({
            "ok": true,
            "width": composed.width,
            "height": composed.height,
            "full_width": composed.full_width,
            "full_height": composed.full_height,
            "count": composed.count,
            "preview_data_url": format!("data:image/png;base64,{b64}"),
        }))
    })();
    match res {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

fn encode_rgba_png_data_url(w: u32, h: u32, rgba: &[u8]) -> Option<String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    let b64 = base64::engine::general_purpose::STANDARD.encode(&out);
    Some(format!("data:image/png;base64,{b64}"))
}

fn run_merge_inspect(req_path: &Path) -> serde_json::Value {
    let res = (|| -> Result<serde_json::Value, String> {
        let raw = std::fs::read_to_string(req_path).map_err(|e| format!("读取列表失败: {e}"))?;
        let req: InspectReq = serde_json::from_str(&raw).map_err(|e| format!("解析列表失败: {e}"))?;
        let mut items = Vec::new();
        for p_str in req.paths.into_iter().take(36) {
            let p = Path::new(&p_str);
            if !p.is_file() || !is_supported_image_path(p) {
                continue;
            }
            let meta = std::fs::metadata(p).ok();
            let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let mtime_secs = meta
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| p_str.clone());
            let (width, height) = probe_image_dimensions(p).unwrap_or((0, 0));
            let thumb = decode_image_rgba_bounded(p, THUMB_MAX_EDGE)
                .ok()
                .and_then(|d| encode_rgba_png_data_url(d.width, d.height, &d.rgba))
                .unwrap_or_default();
            items.push(json!({
                "path": p_str,
                "name": name,
                "width": width,
                "height": height,
                "bytes": bytes,
                "mtime_secs": mtime_secs,
                "thumb_data_url": thumb,
            }));
        }
        Ok(json!({ "ok": true, "items": items }))
    })();
    match res {
        Ok(v) => v,
        Err(e) => json!({ "ok": false, "error": e }),
    }
}

pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ia, mut ib) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ia.peek().copied(), ib.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let (mut na, mut nb) = (String::new(), String::new());
                while let Some(&c) = ia.peek() { if c.is_ascii_digit() { na.push(c); ia.next(); } else { break; } }
                while let Some(&c) = ib.peek() { if c.is_ascii_digit() { nb.push(c); ib.next(); } else { break; } }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let ord = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)).then_with(|| nb.len().cmp(&na.len()));
                if ord != Ordering::Equal { return ord; }
            }
            (Some(ca), Some(cb)) => {
                ia.next(); ib.next();
                let ord = ca.to_ascii_lowercase().cmp(&cb.to_ascii_lowercase());
                if ord != Ordering::Equal { return ord; }
            }
        }
    }
}

pub(crate) fn parse_bg_bgra(raw: &str) -> ([u8; 4], bool) {
    let t = raw.trim().to_ascii_lowercase();
    if t == "transparent" || t == "none" { return ([0, 0, 0, 0], true); }
    let hex = t.strip_prefix('#').unwrap_or(&t);
    if hex.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (u8::from_str_radix(&hex[0..2], 16), u8::from_str_radix(&hex[2..4], 16), u8::from_str_radix(&hex[4..6], 16))
    { return ([b, g, r, 255], false); }
    if hex.len() == 8
        && let (Ok(r), Ok(g), Ok(b), Ok(a)) = (u8::from_str_radix(&hex[0..2], 16), u8::from_str_radix(&hex[2..4], 16), u8::from_str_radix(&hex[4..6], 16), u8::from_str_radix(&hex[6..8], 16))
    { return ([b, g, r, a], a < 255); }
    ([255, 255, 255, 255], false)
}

fn rounded_coverage(px: u32, py: u32, w: u32, h: u32, radius: f32) -> f32 {
    if radius <= 0.5 || w < 2 || h < 2 { return 1.0; }
    let r = radius.min(w as f32 / 2.0).min(h as f32 / 2.0);
    let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
    let dx = if fx < r { r - fx } else if fx > w as f32 - r { fx - (w as f32 - r) } else { 0.0 };
    let dy = if fy < r { r - fy } else if fy > h as f32 - r { fy - (h as f32 - r) } else { 0.0 };
    if dx <= 0.0 || dy <= 0.0 { return 1.0; }
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

pub(crate) fn blit_rgba_onto_bgra(canvas: &mut [u8], cw: u32, ch: u32, slot: &SlotPlan, rgba: &[u8], radius: f32) {
    for py in 0..slot.h {
        let dy = slot.y + py;
        if dy >= ch { break; }
        for px in 0..slot.w {
            let dx = slot.x + px;
            if dx >= cw { break; }
            let cov = rounded_coverage(px, py, slot.w, slot.h, radius);
            if cov <= 0.001 { continue; }
            let si = ((py * slot.w + px) * 4) as usize;
            let di = ((dy * cw + dx) * 4) as usize;
            let sa = (rgba[si + 3] as f32 / 255.0) * cov;
            if sa >= 0.999 {
                canvas[di..di + 4].copy_from_slice(&[rgba[si + 2], rgba[si + 1], rgba[si], 255]);
            } else if sa > 0.001 {
                let da = canvas[di + 3] as f32 / 255.0;
                let out_a = sa + da * (1.0 - sa);
                if out_a > 0.001 {
                    let blend = |sc: u8, dc: u8| ((sc as f32 * sa + dc as f32 * da * (1.0 - sa)) / out_a).round().clamp(0.0, 255.0) as u8;
                    let px = [blend(rgba[si + 2], canvas[di]), blend(rgba[si + 1], canvas[di + 1]), blend(rgba[si], canvas[di + 2]), (out_a * 255.0).round().clamp(0.0, 255.0) as u8];
                    canvas[di..di + 4].copy_from_slice(&px);
                }
            }
        }
    }
}

pub fn try_run_merge_cli(args: &[String]) -> bool {
    if let Some(pos) = args.iter().position(|a| a == "--merge-spec")
        && let Some(p) = args.get(pos + 1)
    {
        println!("{}", run_merge_spec(Path::new(p)));
        return true;
    }
    if let Some(pos) = args.iter().position(|a| a == "--merge-preview")
        && let Some(p) = args.get(pos + 1)
    {
        println!("{}", run_merge_preview(Path::new(p)));
        return true;
    }
    if let Some(pos) = args.iter().position(|a| a == "--merge-inspect")
        && let Some(p) = args.get(pos + 1)
    {
        println!("{}", run_merge_inspect(Path::new(p)));
        return true;
    }
    false
}
