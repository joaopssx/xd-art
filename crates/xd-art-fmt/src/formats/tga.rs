//! Truevision TGA.
//!
//! Reads color mapped, true color and gray images, plain or run length encoded, at 8,
//! 15, 16, 24 and 32 bits, from either corner. TGA has no signature at the start, so
//! [`is_tga`] can only check that the header is plausible. Writes indexed rasters as
//! color mapped images with a 32 bit map (alpha kept) and the rest as 32 bit true
//! color, top row first, both run length encoded.

use super::{Pixels, Raster, Rd, check};
use crate::container::Limits;
use crate::{Error, Result};

fn bad(why: &str) -> Error {
    Error::Format(format!("tga: {why}"))
}

/// Whether `bytes` have a plausible TGA header (the format has no magic number).
#[must_use]
pub fn is_tga(bytes: &[u8]) -> bool {
    bytes.len() >= 18
        && bytes[1] <= 1
        && matches!(bytes[2], 1 | 2 | 3 | 9 | 10 | 11)
        && matches!(bytes[16], 8 | 15 | 16 | 24 | 32)
        && u16::from_le_bytes([bytes[12], bytes[13]]) > 0
        && u16::from_le_bytes([bytes[14], bytes[15]]) > 0
}

fn color(p: &[u8], bits: u8, alpha_bits: u8) -> [u8; 4] {
    match bits {
        8 => [p[0], p[0], p[0], 255],
        15 | 16 => {
            let v = u16::from_le_bytes([p[0], p[1]]);
            let c = |s: u16| {
                let x = (v >> s) & 31;
                ((x << 3) | (x >> 2)) as u8
            };
            let a = if bits == 16 && alpha_bits > 0 && v & 0x8000 == 0 {
                0
            } else {
                255
            };
            [c(10), c(5), c(0), a]
        }
        24 => [p[2], p[1], p[0], 255],
        _ => [p[2], p[1], p[0], p[3]],
    }
}

/// Reads a TGA file.
///
/// # Errors
///
/// Not a TGA, a kind this reader does not know, damaged, or over the limits.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    let mut r = Rd::new(bytes, "tga");
    let id_len = r.u8()?;
    let map_type = r.u8()?;
    let kind = r.u8()?;
    let map_first = r.u16()?;
    let map_len = r.u16()?;
    let map_bits = r.u8()?;
    r.take(4)?;
    let (width, height) = (u32::from(r.u16()?), u32::from(r.u16()?));
    let bits = r.u8()?;
    let desc = r.u8()?;
    if map_type > 1 || !matches!(kind, 1 | 2 | 3 | 9 | 10 | 11) {
        return Err(bad("not a tga image"));
    }
    check(width, height, limits)?;
    r.take(usize::from(id_len))?;
    let mapped = kind == 1 || kind == 9;
    let mut palette = Vec::new();
    if map_type == 1 {
        let n = usize::from(map_bits).div_ceil(8);
        if !matches!(map_bits, 15 | 16 | 24 | 32) {
            return Err(bad("unknown color map entry size"));
        }
        for _ in 0..map_len {
            palette.push(color(r.take(n)?, map_bits, 0));
        }
    }
    let alpha_bits = desc & 0x0f;
    let pixel_bytes = usize::from(bits).div_ceil(8);
    if (mapped && bits != 8) || (!mapped && !matches!(bits, 8 | 15 | 16 | 24 | 32)) {
        return Err(bad("unknown pixel size"));
    }
    let count = width as usize * height as usize;
    let mut raw = Vec::with_capacity(count * pixel_bytes);
    if kind >= 9 {
        while raw.len() < count * pixel_bytes {
            let head = r.u8()?;
            let n = usize::from(head & 0x7f) + 1;
            if head & 0x80 != 0 {
                let p = r.take(pixel_bytes)?;
                for _ in 0..n {
                    raw.extend_from_slice(p);
                }
            } else {
                raw.extend_from_slice(r.take(n * pixel_bytes)?);
            }
        }
        raw.truncate(count * pixel_bytes);
    } else {
        raw.extend_from_slice(r.take(count * pixel_bytes)?);
    }
    // Rows are stored bottom first unless bit 5 says top; bit 4 flips columns.
    let (w, h) = (width as usize, height as usize);
    let src = |x: usize, y: usize| {
        let sy = if desc & 0x20 != 0 { y } else { h - 1 - y };
        let sx = if desc & 0x10 != 0 { w - 1 - x } else { x };
        (sy * w + sx) * pixel_bytes
    };
    if mapped {
        let mut index = Vec::with_capacity(count);
        for y in 0..h {
            for x in 0..w {
                let i = usize::from(raw[src(x, y)]).wrapping_sub(usize::from(map_first));
                if i >= palette.len() {
                    return Err(bad("a pixel points past the color map"));
                }
                index.push(i as u8);
            }
        }
        if palette.len() > 256 {
            return Err(bad("color map larger than 256 entries"));
        }
        return Ok(Raster {
            width,
            height,
            pixels: Pixels::Indexed { palette, index },
        });
    }
    let mut out = Vec::with_capacity(count);
    for y in 0..h {
        for x in 0..w {
            let at = src(x, y);
            out.push(color(&raw[at..at + pixel_bytes], bits, alpha_bits));
        }
    }
    if bits == 32 && alpha_bits == 0 && out.iter().all(|p| p[3] == 0) {
        for p in &mut out {
            p[3] = 255;
        }
    }
    Ok(Raster {
        width,
        height,
        pixels: Pixels::Rgba(out),
    })
}

/// Run length encodes `pixels` (each `n` bytes) as TGA packets.
fn pack(pixels: &[u8], n: usize, out: &mut Vec<u8>) {
    let px: Vec<&[u8]> = pixels.chunks_exact(n).collect();
    let mut i = 0;
    while i < px.len() {
        let mut run = 1;
        while i + run < px.len() && run < 128 && px[i + run] == px[i] {
            run += 1;
        }
        if run > 1 {
            out.push(0x80 | (run - 1) as u8);
            out.extend_from_slice(px[i]);
            i += run;
            continue;
        }
        let mut raw = 1;
        while i + raw < px.len()
            && raw < 128
            && (i + raw + 1 >= px.len() || px[i + raw] != px[i + raw + 1])
        {
            raw += 1;
        }
        out.push((raw - 1) as u8);
        for p in &px[i..i + raw] {
            out.extend_from_slice(p);
        }
        i += raw;
    }
}

/// Writes a raster as a run length encoded TGA, top row first.
#[must_use]
pub fn write(img: &Raster) -> Vec<u8> {
    let mut out = vec![0u8; 18];
    out[12..14].copy_from_slice(&(img.width as u16).to_le_bytes());
    out[14..16].copy_from_slice(&(img.height as u16).to_le_bytes());
    match &img.pixels {
        Pixels::Indexed { palette, index } if palette.len() <= 256 => {
            out[1] = 1;
            out[2] = 9;
            out[5..7].copy_from_slice(&(palette.len() as u16).to_le_bytes());
            out[7] = 32;
            out[16] = 8;
            out[17] = 0x20 | 8;
            for c in palette {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
            pack(index, 1, &mut out);
        }
        _ => {
            out[2] = 10;
            out[16] = 32;
            out[17] = 0x20 | 8;
            let bgra: Vec<u8> = img
                .rgba()
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]])
                .collect();
            pack(&bgra, 4, &mut out);
        }
    }
    out.extend_from_slice(&[0; 8]);
    out.extend_from_slice(b"TRUEVISION-XFILE.\0");
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::{every_cut, indexed, sample};
    use super::*;

    fn read_default(b: &[u8]) -> Result<Raster> {
        read(b, &Limits::default())
    }

    #[test]
    fn rgba_and_indexed_round_trip() {
        for img in [sample(), indexed()] {
            let bytes = write(&img);
            assert!(is_tga(&bytes));
            assert_eq!(read_default(&bytes).unwrap(), img);
        }
    }

    #[test]
    fn runs_compress_flat_images() {
        let img = Raster {
            width: 64,
            height: 64,
            pixels: Pixels::Rgba(vec![[1, 2, 3, 255]; 64 * 64]),
        };
        let bytes = write(&img);
        assert!(bytes.len() < 64 * 64 / 10, "{}", bytes.len());
        assert_eq!(read_default(&bytes).unwrap(), img);
    }

    #[test]
    fn reads_bottom_up_uncompressed_gray() {
        let mut b = vec![0u8; 18];
        b[2] = 3;
        b[12] = 2;
        b[14] = 2;
        b[16] = 8;
        b.extend_from_slice(&[10, 20, 30, 40]); // bottom row first
        let r = read_default(&b).unwrap();
        assert_eq!(r.rgba()[0], [30, 30, 30, 255]);
        assert_eq!(r.rgba()[3], [20, 20, 20, 255]);
    }

    #[test]
    fn damaged_files_are_errors() {
        every_cut(&write(&sample()), read_default);
        every_cut(&write(&indexed()), read_default);
    }
}
