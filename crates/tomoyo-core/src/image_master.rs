//! Master-pixel ingestion: decode at native resolution, never at preview scale.
//!
//! Every path that feeds the clipboard, a pin window, a merge canvas or a saved file
//! must come through here. Preview-only call sites keep using the bounded decoders.

use crate::image_decode::{DecodedImage, decode_image_rgba_bounded, probe_image_dimensions};
use crate::pixel_contract::{MAX_MASTER_EDGE, audit_master_downscale};
use std::path::Path;

/// Decodes a source image 1:1; downscales only when the master budget is exceeded.
pub fn decode_master_rgba(path: &Path) -> Result<DecodedImage, String> {
    let source = probe_image_dimensions(path);
    let image = decode_image_rgba_bounded(path, MAX_MASTER_EDGE)?;
    if let Some((sw, sh)) = source
        && (sw, sh) != (image.width, image.height)
    {
        audit_master_downscale("image_master::decode_master_rgba", (sw, sh), (image.width, image.height));
    }
    Ok(image)
}

/// Master decode straight into the BGRA layout the capture compositor uses.
pub fn decode_master_bgra(path: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    let image = decode_master_rgba(path)?;
    let (width, height, mut pixels) = (image.width, image.height, image.rgba);
    for px in pixels.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Ok((width, height, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixel_contract::PREVIEW_MAX_EDGE;

    fn write_tall_png(path: &Path, w: u32, h: u32) {
        let file = std::fs::File::create(path).expect("create png");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        let mut pixels = vec![0x7Fu8; (w as usize) * (h as usize) * 4];
        for px in pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        writer.write_image_data(&pixels).expect("png data");
    }

    #[test]
    fn tall_png_keeps_every_source_row() {
        let dir = std::env::temp_dir().join(format!("tomoyo_master_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("tall.png");
        write_tall_png(&path, 120, 5_000);

        let (w, h, pixels) = decode_master_bgra(&path).expect("master decode");
        assert_eq!((w, h), (120, 5_000), "master ingest must stay 1:1");
        assert_eq!(pixels.len(), 120 * 5_000 * 4);

        // The legacy preview bound is what used to squash long screenshots.
        let preview = decode_image_rgba_bounded(&path, PREVIEW_MAX_EDGE).expect("preview decode");
        assert_eq!(preview.height, PREVIEW_MAX_EDGE);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
