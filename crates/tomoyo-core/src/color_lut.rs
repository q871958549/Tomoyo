//! IEC 61966-2-1 linear-light sRGB LUTs & Windows DirectWrite gamma-1.8 ClearType compositing.

use std::sync::OnceLock;

struct ColorTables {
    srgb_to_lin: [f32; 256],
    lin_to_srgb: [u8; 4096],
    ct_to_lin: [f32; 256],
    ct_from_lin: [u8; 4096],
}

fn tables() -> &'static ColorTables {
    static TABLES: OnceLock<ColorTables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut srgb_to_lin = [0.0f32; 256];
        let mut ct_to_lin = [0.0f32; 256];
        for i in 0..256 {
            let s = i as f32 / 255.0;
            srgb_to_lin[i] = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
            ct_to_lin[i] = s.powf(1.8);
        }
        let mut lin_to_srgb = [0u8; 4096];
        let mut ct_from_lin = [0u8; 4096];
        for i in 0..4096 {
            let l = i as f32 / 4095.0;
            let s = if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            lin_to_srgb[i] = (s * 255.0).round().clamp(0.0, 255.0) as u8;
            ct_from_lin[i] = (l.powf(1.0 / 1.8) * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        ColorTables { srgb_to_lin, lin_to_srgb, ct_to_lin, ct_from_lin }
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

/// ClearType RGB compositing onto 32-bit BGRA using Windows standard gamma 1.8 plus
/// dark-on-light enhanced contrast so thin CJK strokes remain crisp rather than washed out.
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
    let src_lum = (77 * src_rgb.0 as u32 + 150 * src_rgb.1 as u32 + 29 * src_rgb.2 as u32) as f32 / 65280.0;
    let dst_lum = (77 * dst[2] as u32 + 150 * dst[1] as u32 + 29 * dst[0] as u32) as f32 / 65280.0;
    let boost = if dst_lum > src_lum { ((dst_lum - src_lum).clamp(0.0, 1.0)) * 0.42 } else { 0.0 };

    let mix_ch = |d: u8, s: u8, a_u8: u8| -> u8 {
        let raw = a_u8 as f32 / 255.0;
        let a = if boost > 0.0 { (raw + boost * raw * (1.0 - raw)).min(1.0) } else { raw };
        let lin = tbl.ct_to_lin[s as usize] * a + tbl.ct_to_lin[d as usize] * (1.0 - a);
        tbl.ct_from_lin[((lin.clamp(0.0, 1.0) * 4095.0 + 0.5) as usize).min(4095)]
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
        assert!((170..=178).contains(&ct[1]), "gamma 1.8 light-on-dark 50% got {}", ct[1]);
    }

    #[test]
    fn cleartype_dark_on_light_enhances_contrast_without_bloating_dark_mode() {
        let mut light_px = [255u8, 255, 255, 255];
        blend_bgra_cleartype_linear(&mut light_px, (20, 24, 32), 128, 128, 128);
        assert!(light_px[1] <= 165, "dark-on-light 50% coverage should look crisp (<=165), got {}", light_px[1]);

        let mut untouched = [255u8, 255, 255, 255];
        blend_bgra_cleartype_linear(&mut untouched, (20, 24, 32), 0, 0, 0);
        assert_eq!(untouched, [255, 255, 255, 255]);

        let mut solid = [255u8, 255, 255, 255];
        blend_bgra_cleartype_linear(&mut solid, (20, 24, 32), 255, 255, 255);
        assert_eq!(solid, [32, 24, 20, 255]);

        let mut dark_px = [27u8, 22, 22, 255];
        blend_bgra_cleartype_linear(&mut dark_px, (226, 232, 240), 128, 128, 128);
        assert!(dark_px[1] >= 150 && dark_px[1] <= 170, "dark-mode light text should stay balanced, got {}", dark_px[1]);
    }
}
