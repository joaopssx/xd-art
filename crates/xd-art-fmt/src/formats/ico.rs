//! Windows icons and cursors.
//!
//! An icon file holds several images of different sizes. Reading picks the largest one
//! (then the deepest), whether it is stored as a PNG or as a bitmap without its file
//! header followed by a 1 bit transparency mask. Writing stores one image as PNG, which
//! every Windows since Vista reads; icons are at most 256 pixels on a side.

use std::io::Cursor;

use super::{Pixels, Raster, Rd, bmp};
use crate::container::Limits;
use crate::{Error, Result};

fn bad(why: &str) -> Error {
    Error::Format(format!("ico: {why}"))
}

/// Whether `bytes` start like an icon or cursor file.
#[must_use]
pub fn is_ico(bytes: &[u8]) -> bool {
    bytes.len() >= 6
        && bytes[..2] == [0, 0]
        && matches!(bytes[2..4], [1 | 2, 0])
        && u16::from_le_bytes([bytes[4], bytes[5]]) > 0
}

struct Entry {
    w: u32,
    h: u32,
    bits: u16,
    size: usize,
    offset: usize,
}

/// Reads the largest image of an icon or cursor file.
///
/// # Errors
///
/// Not an icon, damaged, or over the limits.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    if !is_ico(bytes) {
        return Err(bad("not an icon file"));
    }
    let mut r = Rd::at(bytes, 4, "ico");
    let n = r.u16()?;
    let mut entries = Vec::new();
    for _ in 0..n {
        let e = r.take(16)?;
        let side = |b: u8| if b == 0 { 256 } else { u32::from(b) };
        let word = |i: usize| u32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]);
        entries.push(Entry {
            w: side(e[0]),
            h: side(e[1]),
            bits: u16::from_le_bytes([e[6], e[7]]),
            size: word(8) as usize,
            offset: word(12) as usize,
        });
    }
    let best = entries
        .iter()
        .max_by_key(|e| (e.w * e.h, e.bits))
        .ok_or_else(|| bad("no images"))?;
    let end = best
        .offset
        .checked_add(best.size)
        .ok_or_else(|| bad("bad entry"))?;
    let data = bytes
        .get(best.offset..end)
        .ok_or_else(|| bad("the file is cut short"))?;
    if data.starts_with(b"\x89PNG") {
        let d = crate::png::decode(data, limits)?;
        return Raster::from_image(&d.image, &d.palette);
    }
    dib(data, limits)
}

/// A bitmap stored without its file header, twice as tall as the image because the
/// transparency mask follows the colors.
fn dib(data: &[u8], limits: &Limits) -> Result<Raster> {
    let mut r = Rd::new(data, "ico");
    let header = r.u32()? as usize;
    if header < 40 {
        return Err(bad("unknown bitmap header"));
    }
    let w = r.i32()?;
    let h2 = r.i32()?;
    r.u16()?;
    let bits = r.u16()?;
    let compression = r.u32()?;
    r.take(12)?;
    let used = r.u32()? as usize;
    if w <= 0 || h2 <= 0 || h2 % 2 != 0 {
        return Err(bad("bad image size"));
    }
    let (wu, hu) = (w as usize, h2 as usize / 2);
    let colors = if bits <= 8 {
        if used == 0 { 1 << bits } else { used }
    } else {
        0
    };
    let masks = if compression == 3 { 12 } else { 0 };
    let offset = 14 + header + masks + colors * 4;
    // Give the colors a file header and the real height, then read them as a bitmap.
    let mut file = Vec::with_capacity(14 + data.len());
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&((14 + data.len()) as u32).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&(offset as u32).to_le_bytes());
    file.extend_from_slice(data);
    file[14 + 8..14 + 12].copy_from_slice(&(hu as i32).to_le_bytes());
    let mut img = bmp::read(&file, limits)?;
    let stride = (wu * usize::from(bits)).div_ceil(32) * 4;
    // 32 bit icons keep alpha in the fourth byte even without a mask saying so.
    if bits == 32 {
        let colors = data.get(offset - 14..).unwrap_or(&[]);
        let alpha = |x: usize, y: usize| colors.get((hu - 1 - y) * stride + x * 4 + 3).copied();
        if (0..hu).any(|y| (0..wu).any(|x| alpha(x, y).is_some_and(|a| a != 0))) {
            let mut rgba = img.rgba();
            for y in 0..hu {
                for x in 0..wu {
                    rgba[y * wu + x][3] = alpha(x, y).unwrap_or(255);
                }
            }
            img.pixels = Pixels::Rgba(rgba);
        }
    }
    // The mask: 1 bit per pixel, rows bottom first, padded to 4 bytes; 1 is clear.
    let mask_at = offset - 14 + stride * hu;
    let mask_stride = wu.div_ceil(32) * 4;
    if let Some(mask) = data.get(mask_at..mask_at + mask_stride * hu) {
        let mut rgba = img.rgba();
        for y in 0..hu {
            let row = &mask[(hu - 1 - y) * mask_stride..];
            for x in 0..wu {
                if row[x / 8] >> (7 - x % 8) & 1 == 1 {
                    rgba[y * wu + x][3] = 0;
                }
            }
        }
        img.pixels = Pixels::Rgba(rgba);
    }
    Ok(img)
}

/// Writes a raster as a one image icon, stored as PNG.
///
/// # Errors
///
/// The image is larger than 256 pixels on a side, which icons cannot hold.
pub fn write(img: &Raster) -> Result<Vec<u8>> {
    if img.width > 256 || img.height > 256 {
        return Err(bad("icons are at most 256 pixels on a side"));
    }
    let mut png = Vec::new();
    {
        let mut enc = ::png::Encoder::new(Cursor::new(&mut png), img.width, img.height);
        enc.set_color(::png::ColorType::Rgba);
        enc.set_depth(::png::BitDepth::Eight);
        let mut w = enc
            .write_header()
            .map_err(|e| Error::Format(format!("ico: {e}")))?;
        let data: Vec<u8> = img.rgba().into_iter().flatten().collect();
        w.write_image_data(&data)
            .map_err(|e| Error::Format(format!("ico: {e}")))?;
    }
    let side = |v: u32| if v == 256 { 0 } else { v as u8 };
    let mut out = vec![0, 0, 1, 0, 1, 0];
    out.extend_from_slice(&[side(img.width), side(img.height), 0, 0]);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&(png.len() as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(&png);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{every_cut, sample};
    use super::*;

    fn read_default(b: &[u8]) -> Result<Raster> {
        read(b, &Limits::default())
    }

    #[test]
    fn png_icons_round_trip() {
        let img = sample();
        let bytes = write(&img).unwrap();
        assert!(is_ico(&bytes));
        assert_eq!(read_default(&bytes).unwrap().rgba(), img.rgba());
    }

    #[test]
    fn bitmap_icons_use_the_mask() {
        // 2x2, 32 bit with zero alpha (old style), mask clears the top left pixel.
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&2i32.to_le_bytes());
        dib.extend_from_slice(&4i32.to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&32u16.to_le_bytes());
        dib.extend_from_slice(&[0; 24]);
        for b in [10u8, 20, 30, 40] {
            dib.extend_from_slice(&[b, b, b, 0]); // bottom row first
        }
        dib.extend_from_slice(&[0, 0, 0, 0]); // bottom mask row: both kept
        dib.extend_from_slice(&[0x80, 0, 0, 0]); // top mask row: first pixel clear
        let mut file = vec![0, 0, 1, 0, 1, 0, 2, 2, 0, 0, 1, 0, 32, 0];
        file.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        file.extend_from_slice(&22u32.to_le_bytes());
        file.extend_from_slice(&dib);
        let r = read_default(&file).unwrap().rgba();
        assert_eq!(r[0], [30, 30, 30, 0]);
        assert_eq!(r[1], [40, 40, 40, 255]);
        assert_eq!(r[2], [10, 10, 10, 255]);
    }

    #[test]
    fn large_images_are_refused() {
        let img = Raster {
            width: 257,
            height: 1,
            pixels: Pixels::Rgba(vec![[0; 4]; 257]),
        };
        assert!(write(&img).is_err());
    }

    #[test]
    fn damaged_files_are_errors() {
        every_cut(&write(&sample()).unwrap(), read_default);
    }
}
