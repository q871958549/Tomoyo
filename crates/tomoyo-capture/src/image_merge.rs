//! Native multi-image layout planner and streaming RGBA->BGRA compositor (vertical, horizontal, grid).

use crate::image_merge_cli::{blit_rgba_onto_bgra, natural_cmp, parse_bg_bgra};
use std::cmp::Ordering;
use std::path::PathBuf;
use tomoyo_core::image_decode::{
    decode_image_rgba_bounded, is_supported_image_path, probe_image_dimensions,
    resize_rgba_bilinear,
};
use tomoyo_core::pixel_contract::{MAX_MASTER_PIXELS, PROBE_MAX_EDGE, audit_master_downscale};

const MAX_MERGE_INPUTS: usize = 36;

#[derive(Debug, Clone)]
pub struct MergeSpec {
    pub paths: Vec<String>,
    pub layout: String,
    pub align: String,
    pub sort: String,
    pub cols: u32,
    pub gap: u32,
    pub padding: u32,
    pub radius: u32,
    pub bg: String,
    pub format: String,
    pub max_dim: Option<u32>,
    pub copy: bool,
    pub save: bool,
    pub pin: bool,
    pub reveal: bool,
    pub save_dir: String,
}

impl MergeSpec {
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let v: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        let obj = v.as_object().ok_or_else(|| "expected JSON object".to_string())?;
        let paths = obj
            .get("paths")
            .and_then(|x| x.as_array())
            .ok_or_else(|| "missing `paths` array".to_string())?
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect();
        let gs = |k: &str, def: &str| obj.get(k).and_then(|x| x.as_str()).unwrap_or(def).to_string();
        let gu = |k: &str| obj.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let gb = |k: &str, def: bool| obj.get(k).and_then(|x| x.as_bool()).unwrap_or(def);
        Ok(Self {
            paths,
            layout: gs("layout", "vertical"),
            align: gs("align", "fit"),
            sort: gs("sort", "input"),
            cols: gu("cols"),
            gap: gu("gap"),
            padding: gu("padding"),
            radius: gu("radius"),
            bg: gs("bg", "#FFFFFF"),
            format: gs("format", "png"),
            max_dim: obj.get("max_dim").and_then(|x| x.as_u64()).map(|n| n as u32),
            copy: gb("copy", true),
            save: gb("save", true),
            pin: gb("pin", false),
            reveal: gb("reveal", false),
            save_dir: gs("save_dir", ""),
        })
    }
}

pub struct ComposedImage {
    pub width: u32,
    pub height: u32,
    pub full_width: u32,
    pub full_height: u32,
    /// Master-pixel contract: 1.0 means every source pixel survived.
    pub scale: f64,
    pub downscaled: bool,
    pub bgra: Vec<u8>,
    pub count: usize,
    pub transparent_bg: bool,
}

#[derive(Clone)]
pub(crate) struct SlotPlan {
    pub path: PathBuf,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

fn stable_sort_small_by<T>(items: &mut [T], mut cmp: impl FnMut(&T, &T) -> Ordering) {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 && cmp(&items[j - 1], &items[j]) == Ordering::Greater {
            items.swap(j - 1, j);
            j -= 1;
        }
    }
}

fn median_u32(vals: &[u32], ceiling: u32) -> u32 {
    if vals.is_empty() { return 1; }
    let mut sorted = vals.to_vec();
    stable_sort_small_by(&mut sorted, u32::cmp);
    sorted[sorted.len() / 2].clamp(1, ceiling)
}

fn collect_sorted_inputs(spec: &MergeSpec) -> Result<Vec<(PathBuf, u32, u32)>, String> {
    let mut paths: Vec<PathBuf> = spec
        .paths
        .iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file() && is_supported_image_path(p))
        .take(MAX_MERGE_INPUTS)
        .collect();
    if paths.len() < 2 {
        return Err("至少需要 2 张有效图片才能合并".into());
    }
    match spec.sort.as_str() {
        "natural" => stable_sort_small_by(&mut paths, |a, b| {
            let fa = a.file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
            let fb = b.file_name().map(|s| s.to_string_lossy()).unwrap_or_default();
            natural_cmp(&fa, &fb)
        }),
        "mtime" => {
            let mtime = |p: &PathBuf| {
                std::fs::metadata(p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH)
            };
            stable_sort_small_by(&mut paths, |a, b| mtime(a).cmp(&mtime(b)));
        }
        _ => {}
    }
    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let (w, h) = probe_image_dimensions(&p)
            .or_else(|| decode_image_rgba_bounded(&p, PROBE_MAX_EDGE).ok().map(|d| (d.width, d.height)))
            .ok_or_else(|| format!("无法读取图片尺寸: {}", p.display()))?;
        out.push((p, w.max(1), h.max(1)));
    }
    Ok(out)
}

fn plan_layout(spec: &MergeSpec, inputs: &[(PathBuf, u32, u32)]) -> (u32, u32, Vec<SlotPlan>) {
    let gap = spec.gap.min(240);
    let pad = spec.padding.min(240);
    let fit = spec.align != "center";
    let mut slots = Vec::with_capacity(inputs.len());

    match spec.layout.as_str() {
        "horizontal" => {
            let heights: Vec<u32> = inputs.iter().map(|i| i.2).collect();
            let target_h = if fit {
                median_u32(&heights, 2160)
            } else {
                heights.into_iter().max().unwrap_or(1).min(3840)
            };
            let mut x = pad;
            let mut max_h = 0u32;
            for (p, sw, sh) in inputs {
                let (w, h) = if fit {
                    let nw = ((*sw as f64) * (target_h as f64) / (*sh as f64)).round().max(1.0) as u32;
                    (nw, target_h)
                } else {
                    (*sw, *sh)
                };
                max_h = max_h.max(h);
                slots.push(SlotPlan { path: p.clone(), x, y: pad, w, h });
                x = x.saturating_add(w).saturating_add(gap);
            }
            if !fit {
                for s in &mut slots { s.y = pad + (max_h.saturating_sub(s.h)) / 2; }
            }
            let total_w = x.saturating_sub(gap).saturating_add(pad).max(1);
            let total_h = pad.saturating_mul(2).saturating_add(max_h).max(1);
            (total_w, total_h, slots)
        }
        "grid" => {
            let n = inputs.len();
            let cols = if spec.cols > 0 {
                spec.cols.clamp(1, 6) as usize
            } else if n <= 4 { 2 } else if n <= 9 { 3 } else { 4 };
            let widths: Vec<u32> = inputs.iter().map(|i| i.1).collect();
            let cell_w = median_u32(&widths, 1280);
            let mut y = pad;
            let mut row_idx = 0usize;
            while row_idx < n {
                let row_end = (row_idx + cols).min(n);
                let mut row_items = Vec::new();
                let mut row_h = 0u32;
                for (c_off, (p, sw, sh)) in inputs[row_idx..row_end].iter().enumerate() {
                    let (w, h) = if fit {
                        let nh = ((*sh as f64) * (cell_w as f64) / (*sw as f64)).round().max(1.0) as u32;
                        (cell_w, nh)
                    } else {
                        let scale = (cell_w as f64 / *sw as f64).min(1.0);
                        (((*sw as f64 * scale).round() as u32).max(1), ((*sh as f64 * scale).round() as u32).max(1))
                    };
                    row_h = row_h.max(h);
                    let x = pad + (c_off as u32) * (cell_w + gap) + (cell_w.saturating_sub(w)) / 2;
                    row_items.push((p.clone(), x, w, h));
                }
                for (p, x, w, h) in row_items {
                    let cy = y + (row_h.saturating_sub(h)) / 2;
                    slots.push(SlotPlan { path: p, x, y: cy, w, h });
                }
                y = y.saturating_add(row_h).saturating_add(gap);
                row_idx = row_end;
            }
            let total_w = pad.saturating_mul(2) + (cols as u32) * cell_w + ((cols as u32).saturating_sub(1)) * gap;
            let total_h = y.saturating_sub(gap).saturating_add(pad).max(1);
            (total_w, total_h, slots)
        }
        _ => {
            let widths: Vec<u32> = inputs.iter().map(|i| i.1).collect();
            let target_w = if fit {
                median_u32(&widths, 2560)
            } else {
                widths.into_iter().max().unwrap_or(1).min(3840)
            };
            let mut y = pad;
            let mut max_w = 0u32;
            for (p, sw, sh) in inputs {
                let (w, h) = if fit {
                    let nh = ((*sh as f64) * (target_w as f64) / (*sw as f64)).round().max(1.0) as u32;
                    (target_w, nh)
                } else {
                    (*sw, *sh)
                };
                max_w = max_w.max(w);
                slots.push(SlotPlan { path: p.clone(), x: pad, y, w, h });
                y = y.saturating_add(h).saturating_add(gap);
            }
            if !fit {
                for s in &mut slots { s.x = pad + (max_w.saturating_sub(s.w)) / 2; }
            }
            let total_w = pad.saturating_mul(2).saturating_add(max_w).max(1);
            let total_h = y.saturating_sub(gap).saturating_add(pad).max(1);
            (total_w, total_h, slots)
        }
    }
}

pub fn compose_merged_image(spec: &MergeSpec) -> Result<ComposedImage, String> {
    let inputs = collect_sorted_inputs(spec)?;
    let (full_w, full_h, mut slots) = plan_layout(spec, &inputs);

    let mut scale = 1.0f64;
    let mut budget_limited = false;
    let total_px = (full_w as u64) * (full_h as u64);
    if total_px > MAX_MASTER_PIXELS {
        scale = scale.min((MAX_MASTER_PIXELS as f64 / total_px as f64).sqrt());
        budget_limited = true;
    }
    if let Some(lim) = spec.max_dim.filter(|&m| m > 0)
        && (full_w > lim || full_h > lim)
    {
        scale = scale.min((lim as f64) / (full_w as f64)).min((lim as f64) / (full_h as f64));
    }
    let out_w = ((full_w as f64 * scale).round() as u32).max(1);
    let out_h = ((full_h as f64 * scale).round() as u32).max(1);
    let downscaled = scale < 0.9999;
    if budget_limited {
        audit_master_downscale("image_merge::compose_merged_image", (full_w, full_h), (out_w, out_h));
    }
    let eff_radius = (spec.radius.min(240) as f64 * scale) as f32;
    if scale < 0.9999 {
        for s in &mut slots {
            s.x = (s.x as f64 * scale).round() as u32;
            s.y = (s.y as f64 * scale).round() as u32;
            s.w = ((s.w as f64 * scale).round() as u32).max(1);
            s.h = ((s.h as f64 * scale).round() as u32).max(1);
        }
    }

    let (bg_px, transparent_bg) = parse_bg_bgra(&spec.bg);
    let mut canvas = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    for px in canvas.as_chunks_mut::<4>().0 {
        *px = bg_px;
    }

    for s in &slots {
        let dec_max = s.w.max(s.h).max(64);
        let decoded = decode_image_rgba_bounded(&s.path, dec_max)?;
        if decoded.width == s.w && decoded.height == s.h {
            blit_rgba_onto_bgra(&mut canvas, out_w, out_h, s, &decoded.rgba, eff_radius);
        } else {
            let fitted = resize_rgba_bilinear(&decoded, s.w, s.h);
            blit_rgba_onto_bgra(&mut canvas, out_w, out_h, s, &fitted.rgba, eff_radius);
        }
    }

    Ok(ComposedImage {
        width: out_w,
        height: out_h,
        full_width: full_w,
        full_height: full_h,
        scale,
        downscaled,
        bgra: canvas,
        count: slots.len(),
        transparent_bg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::save_bgra_as_png;
    use std::cmp::Ordering;

    #[test]
    fn vertical_horizontal_and_grid_stitch_preserve_dimensions_and_natural_sort() {
        assert_eq!(natural_cmp("img2.png", "img10.png"), Ordering::Less);
        assert!(parse_bg_bgra("transparent").1);

        let dir = std::env::temp_dir().join(format!("tomoyo_merge_unit_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p1 = dir.join("img2.png");
        let p2 = dir.join("img10.png");
        save_bgra_as_png(&p1, 100, 50, &[0, 0, 255, 255].repeat(5000)).unwrap();
        save_bgra_as_png(&p2, 200, 100, &[0, 255, 0, 255].repeat(20_000)).unwrap();

        let mut spec = MergeSpec {
            paths: vec![p2.to_string_lossy().into(), p1.to_string_lossy().into()],
            layout: "vertical".into(), align: "fit".into(), sort: "natural".into(),
            cols: 0, gap: 10, padding: 5, radius: 6, bg: "#FFFFFF".into(),
            format: "png".into(), max_dim: None, copy: false, save: false, pin: false, reveal: false, save_dir: String::new(),
        };
        let v = compose_merged_image(&spec).unwrap();
        assert_eq!((v.width, v.height, v.count), (210, 220, 2)); // pad 5*2 + w 200; h1=100 + gap 10 + h2=100 + pad 10

        spec.layout = "horizontal".into();
        let h = compose_merged_image(&spec).unwrap();
        assert_eq!((h.height, h.count), (110, 2));

        spec.layout = "grid".into();
        let g = compose_merged_image(&spec).unwrap();
        assert_eq!((g.width, g.height, g.count), (420, 110, 2));

        let parsed = MergeSpec::from_json_str(r#"{"paths":["a.png","b.png"],"max_dim":960}"#).unwrap();
        assert_eq!((parsed.layout.as_str(), parsed.copy, parsed.save, parsed.max_dim), ("vertical", true, true, Some(960)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
