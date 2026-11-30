//! IEC 61966-2-1 linear-light sRGB LUTs & physical-gamma alpha/ClearType pixel compositing.

use std::sync::OnceLock;

struct ColorTables {
    srgb_to_lin: [f32; 256],
    lin_to_srgb: [u8; 4096],
}

fn tables() -> &'static ColorTables {
    static TABLES: OnceLock<ColorTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut srgb_to_lin = [0.0f32; 256];
        for (i, slot) in srgb_to_lin.iter_mut().enumerate() {
            let s = i as f32 / 255.0;
            *slot = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        }
        let mut lin_to_srgb = [0u8; 4096];
        for (i, slot) in lin_to_srgb.iter_mut().enumerate() {
            let l = i as f32 / 4095.0;
            let s = if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            *slot = (s * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        ColorTables { srgb_to_lin, lin_to_srgb }
    })
}

#[inline(always)]
pub fn srgb_to_linear(v: u8) -> f32 {
    tables().srgb_to_lin[v as usize]
}

#[inline(always)]
pub fn linear_to_srgb(v: f32) -> u8 {
    let idx = (v.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize;
    tables().lin_to_srgb[idx.min(4095)]
}

#[inline(always)]
pub fn blend_bgra_linear(dst: &mut [u8], src_rgb: (u8, u8, u8), alpha: f32) {
    if alpha >= 0.998 {
        dst[0] = src_rgb.2;
        dst[1] = src_rgb.1;
        dst[2] = src_rgb.0;
        dst[3] = 255;
        return;
    }
    if alpha <= 0.002 {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let tbl = tables();
    let lb = tbl.srgb_to_lin[src_rgb.2 as usize] * a + tbl.srgb_to_lin[dst[0] as usize] * inv;
    let lg = tbl.srgb_to_lin[src_rgb.1 as usize] * a + tbl.srgb_to_lin[dst[1] as usize] * inv;
    let lr = tbl.srgb_to_lin[src_rgb.0 as usize] * a + tbl.srgb_to_lin[dst[2] as usize] * inv;
    dst[0] = tbl.lin_to_srgb[((lb.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize).min(4095)];
    dst[1] = tbl.lin_to_srgb[((lg.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize).min(4095)];
    dst[2] = tbl.lin_to_srgb[((lr.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize).min(4095)];
    dst[3] = 255;
}

/// Physical-gamma per-subpixel ClearType RGB compositing onto 32-bit BGRA `[B, G, R, A]`.
#[inline(always)]
pub fn blend_bgra_cleartype_linear(dst: &mut [u8], src_rgb: (u8, u8, u8), ar: u8, ag: u8, ab: u8) {
    if (ar | ag | ab) == 0 {
        return;
    }
    if (ar & ag & ab) == 255 {
        dst[0] = src_rgb.2;
        dst[1] = src_rgb.1;
        dst[2] = src_rgb.0;
        dst[3] = 255;
        return;
    }
    let tbl = tables();
    let mix_ch = |d: u8, s: u8, a_u8: u8| -> u8 {
        let a = a_u8 as f32 / 255.0;
        let lin = tbl.srgb_to_lin[s as usize] * a + tbl.srgb_to_lin[d as usize] * (1.0 - a);
        tbl.lin_to_srgb[((lin.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize).min(4095)]
    };
    dst[0] = mix_ch(dst[0], src_rgb.2, ab);
    dst[1] = mix_ch(dst[1], src_rgb.1, ag);
    dst[2] = mix_ch(dst[2], src_rgb.0, ar);
    dst[3] = 255;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_luts_roundtrip_and_cleartype_blend_accurately() {
        for v in 0..=255u8 {
            let rt = linear_to_srgb(srgb_to_linear(v));
            assert!((v as i16 - rt as i16).abs() <= 1, "roundtrip drift at {v} -> {rt}");
        }
        let mut px = [0u8, 0, 0, 255];
        blend_bgra_linear(&mut px, (255, 255, 255), 0.5);
        assert!((185..=190).contains(&px[0]), "physical 50% linear midtone should be ~188, got {}", px[0]);

        let mut ct = [0u8, 0, 0, 255];
        blend_bgra_cleartype_linear(&mut ct, (255, 255, 255), 255, 128, 0);
        assert_eq!((ct[2], ct[0]), (255, 0));
        assert!((185..=192).contains(&ct[1]));
    }
}
