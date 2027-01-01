//! Zero-dependency pure-Rust GIF89a animated encoder for Windows screen recording.
//!
//! Uses a 255-color Median-Cut adaptive palette (with index 255 reserved as transparent delta
//! mask), 5-bit RGB lookup table for O(1) per-pixel quantization, dirty-rectangle bounding-box
//! cropping, static frame coalescing, and standard variable-width 9..12-bit GIF LZW compression.

#![cfg(windows)]

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

const TRANSPARENT_IDX: u8 = 255;

pub struct GifEncoder {
    path: PathBuf,
    width: u16,
    height: u16,
    out: BufWriter<File>,
    header_written: bool,
    lut: Vec<u8>,
    prev_idx: Vec<u8>,
    pending_frame: Option<PendingFrame>,
    bytes_written: u64,
}

struct PendingFrame {
    left: u16,
    top: u16,
    w: u16,
    h: u16,
    indices: Vec<u8>,
    transparent: bool,
    delay_cs: u16,
}

impl GifEncoder {
    pub fn create(path: &Path, width: u32, height: u32) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let w = u16::try_from(width.clamp(2, 4096)).map_err(|_| "GIF width too large")?;
        let h = u16::try_from(height.clamp(2, 4096)).map_err(|_| "GIF height too large")?;
        let file = File::create(path).map_err(|e| format!("创建 GIF 文件失败: {e}"))?;
        Ok(Self {
            path: path.to_path_buf(),
            width: w,
            height: h,
            out: BufWriter::with_capacity(64 * 1024, file),
            header_written: false,
            lut: Vec::new(),
            prev_idx: Vec::new(),
            pending_frame: None,
            bytes_written: 0,
        })
    }

    pub fn push_bgra_frame(&mut self, bgra: &[u8], delay_cs: u16) -> Result<(), String> {
        let w = self.width as usize;
        let h = self.height as usize;
        let delay = delay_cs.max(2);
        if bgra.len() < w * h * 4 {
            return Err("GIF frame buffer too small".into());
        }

        if !self.header_written {
            let (palette, lut) = build_median_cut_palette(bgra);
            self.write_header(&palette)?;
            self.lut = lut;
            self.header_written = true;
            let mut cur = vec![0u8; w * h];
            map_bgra_to_indices(bgra, &self.lut, &mut cur);
            self.prev_idx = cur.clone();
            self.pending_frame = Some(PendingFrame {
                left: 0,
                top: 0,
                w: self.width,
                h: self.height,
                indices: cur,
                transparent: false,
                delay_cs: delay,
            });
            return Ok(());
        }

        let mut cur = vec![0u8; w * h];
        map_bgra_to_indices(bgra, &self.lut, &mut cur);

        let mut min_x = w;
        let mut min_y = h;
        let mut max_x = 0usize;
        let mut max_y = 0usize;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                if cur[row + x] != self.prev_idx[row + x] {
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }

        // Identical frame: coalesce delay into pending frame instead of emitting redundant bytes.
        if min_x > max_x {
            if let Some(pf) = self.pending_frame.as_mut() {
                pf.delay_cs = pf.delay_cs.saturating_add(delay).min(6000);
            }
            return Ok(());
        }

        self.flush_pending()?;

        let dw = max_x - min_x + 1;
        let dh = max_y - min_y + 1;
        let mut sub = Vec::with_capacity(dw * dh);
        for y in min_y..=max_y {
            let row = y * w;
            for x in min_x..=max_x {
                let c = cur[row + x];
                sub.push(if c == self.prev_idx[row + x] { TRANSPARENT_IDX } else { c });
            }
        }
        self.prev_idx = cur;
        self.pending_frame = Some(PendingFrame {
            left: min_x as u16,
            top: min_y as u16,
            w: dw as u16,
            h: dh as u16,
            indices: sub,
            transparent: true,
            delay_cs: delay,
        });
        Ok(())
    }

    pub fn bytes_written(&self) -> u64 {
        self.bytes_written
    }

    pub fn finish(mut self) -> Result<u64, String> {
        if !self.header_written {
            return Err("未捕获到有效 GIF 帧".into());
        }
        self.flush_pending()?;
        self.write_raw(&[0x3B])?; // GIF trailer
        self.out.flush().map_err(|e| format!("写入 GIF 失败: {e}"))?;
        drop(self.out);
        let sz = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(self.bytes_written);
        Ok(sz)
    }

    fn write_raw(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.out.write_all(bytes).map_err(|e| format!("写入 GIF 失败: {e}"))?;
        self.bytes_written += bytes.len() as u64;
        Ok(())
    }

    fn write_header(&mut self, palette: &[[u8; 3]; 256]) -> Result<(), String> {
        let mut hdr = Vec::with_capacity(13 + 768 + 19);
        hdr.extend_from_slice(b"GIF89a");
        hdr.extend_from_slice(&self.width.to_le_bytes());
        hdr.extend_from_slice(&self.height.to_le_bytes());
        hdr.push(0xF7); // Global color table flag + 8-bit color + 256 entries
        hdr.push(TRANSPARENT_IDX);
        hdr.push(0);
        for rgb in palette {
            hdr.extend_from_slice(rgb);
        }
        // NETSCAPE2.0 infinite loop extension
        hdr.extend_from_slice(&[
            0x21, 0xFF, 0x0B, b'N', b'E', b'T', b'S', b'C', b'A', b'P', b'E', b'2', b'.', b'0',
            0x03, 0x01, 0x00, 0x00, 0x00,
        ]);
        self.write_raw(&hdr)
    }

    fn flush_pending(&mut self) -> Result<(), String> {
        let Some(pf) = self.pending_frame.take() else { return Ok(()); };
        let packed = if pf.transparent { 0x05 } else { 0x04 }; // disposal=1 (do not dispose)
        let mut gce = [0x21, 0xF9, 0x04, packed, 0, 0, TRANSPARENT_IDX, 0x00];
        let d = pf.delay_cs.to_le_bytes();
        gce[4] = d[0];
        gce[5] = d[1];
        self.write_raw(&gce)?;

        let mut desc = [0u8; 10];
        desc[0] = 0x2C;
        desc[1..3].copy_from_slice(&pf.left.to_le_bytes());
        desc[3..5].copy_from_slice(&pf.top.to_le_bytes());
        desc[5..7].copy_from_slice(&pf.w.to_le_bytes());
        desc[7..9].copy_from_slice(&pf.h.to_le_bytes());
        desc[9] = 0x00;
        self.write_raw(&desc)?;

        let lzw = lzw_encode_8bit(&pf.indices);
        self.write_raw(&[8])?; // LZW minimum code size = 8
        for chunk in lzw.chunks(255) {
            self.write_raw(&[chunk.len() as u8])?;
            self.write_raw(chunk)?;
        }
        self.write_raw(&[0x00])
    }
}

#[path = "win_record_gif_codec.rs"]
mod codec;

use codec::{build_median_cut_palette, lzw_encode_8bit, map_bgra_to_indices};
