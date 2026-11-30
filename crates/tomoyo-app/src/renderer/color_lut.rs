//! Thin adapter forwarding linear-light LUT & ClearType blending to `tomoyo_core::color_lut`.

use super::theme::Rgb;
#[cfg_attr(not(windows), allow(unused_imports))]
pub use tomoyo_core::color_lut::{linear_to_srgb, srgb_to_linear};

#[inline(always)]
pub fn blend_bgra_linear(dst: &mut [u8], src: Rgb, alpha: f32) {
    tomoyo_core::color_lut::blend_bgra_linear(dst, (src.0, src.1, src.2), alpha);
}
