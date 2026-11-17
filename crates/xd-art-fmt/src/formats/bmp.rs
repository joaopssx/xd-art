//! Windows bitmaps.
//!
//! Reads 1, 4 and 8 bit palette images (plain or RLE compressed), 16, 24 and 32 bit
//! images with or without bit field masks, bottom-up or top-down, and the old OS/2
//! header. Writes indexed rasters as 8 bit palette bitmaps and the rest as 32 bit
//! bitmaps with an alpha mask (a version 4 header), which keeps transparency for the
//! programs that read it and looks opaque to the ones that do not.

use super::{Pixels, Raster, Rd, channel, check};
use crate::container::Limits;
use crate::{Error, Result};

fn bad(why: &str) -> Error {
    Error::Format(format!("bmp: {why}"))
}

/// Whether `bytes` look like a bitmap.
#[must_use]
pub fn is_bmp(bytes: &[u8]) -> bool {
    bytes.starts_with(b"BM")
}

/// Reads a bitmap file.
///
/// # Errors
///
/// Not a bitmap, a kind of bitmap this reader does not know, damaged, or over the
/// limits.
#[allow(clippy::too_many_lines)] // one header, then one branch per pixel layout
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    let mut r = Rd::new(bytes, "bmp");
    if r.take(2)? != b"BM" {
        return Err(bad("not a bitmap"));
    }
    r.take(8)?;
    let offset = r.u32()? as usize;
    let header = r.u32()? as usize;
    let (w, h, bpp, compression, colors_used);
    if header == 12 {
        w = i32::from(r.u16()?);
        h = i32::from(r.u16()?);
        r.u16()?;
        bpp = r.u16()?;
        compression = 0;
        colors_used = 0;
    } else if header >= 40 {
        w = r.i32()?;
        h = r.i32()?;
        r.u16()?;
        bpp = r.u16()?;
        compression = r.u32()?;
        r.take(12)?;
        colors_used = r.u32()? as usize;
        r.u32()?;
    } else {
        return Err(bad("unknown header"));
    }
    let top_down = h < 0;
    let (width, height) = (w.unsigned_abs(), h.unsigned_abs());
    if w <= 0 {
        return Err(bad("bad width"));
    }
    check(width, height, limits)?;
    // Masks: inside a version 2+ header, or right after a 40 byte one.
    let mut masks = match bpp {
        16 => [0x7c00, 0x03e0, 0x001f, 0],
        _ => [0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0],
    };
    if compression == 3 || compression == 6 {
        let mut m = Rd::at(bytes, 14 + 40, "bmp");
        for (i, slot) in masks.iter_mut().enumerate() {
            let has = i < 3 || compression == 6 || header >= 56;
            *slot = if has { m.u32()? } else { 0 };
        }
    } else if header >= 56 && bpp == 32 {
        // A version 3+ header can name an alpha mask even for plain 32 bit data.
        let mut m = Rd::at(bytes, 14 + 52, "bmp");
        masks[3] = m.u32()?;
    }
    let palette_at = 14
        + header
        + if header == 40 && compression == 3 {
            12
        } else {
            0
        };
    let palette_at = palette_at
        + if header == 40 && compression == 6 {
            16
        } else {
            0
        };
    let entry = if header == 12 { 3 } else { 4 };
    let mut palette = Vec::new();
    if bpp <= 8 {
        let n = if colors_used == 0 || colors_used > 256 {
            1usize << bpp
        } else {
            colors_used
        };
        let mut p = Rd::at(bytes, palette_at, "bmp");
        for _ in 0..n {
            let c = p.take(entry)?;
            palette.push([c[2], c[1], c[0], 255]);
        }
    }
    let data = bytes
        .get(offset..)
        .ok_or_else(|| bad("pixel data is missing"))?;
    let (wu, hu) = (width as usize, height as usize);
    let row_of = |y: usize| if top_down { y } else { hu - 1 - y };
    match (bpp, compression) {
        (1 | 4 | 8, 0) => {
            let stride = (wu * usize::from(bpp)).div_ceil(32) * 4;
            if data.len() < stride * hu {
                return Err(bad("the file is cut short"));
            }
            let mut index = vec![0u8; wu * hu];
            for y in 0..hu {
                let row = &data[row_of(y) * stride..];
                for x in 0..wu {
                    let bit = x * usize::from(bpp);
                    let byte = row[bit / 8];
                    let shift = 8 - usize::from(bpp) - bit % 8;
                    index[y * wu + x] = (byte >> shift) & ((1u16 << bpp) - 1) as u8;
                }
            }
            indexed(width, height, palette, index)
        }
        (8, 1) | (4, 2) => {
            let index = rle(data, wu, hu, bpp == 4)?;
            let index = if top_down {
                index
            } else {
                index.chunks(wu).rev().flatten().copied().collect()
            };
            indexed(width, height, palette, index)
        }
        (16 | 24 | 32, 0 | 3 | 6) => {
            let n = usize::from(bpp) / 8;
            let stride = (wu * n).div_ceil(4) * 4;
            if data.len() < stride * hu {
                return Err(bad("the file is cut short"));
            }
            let mut out = Vec::with_capacity(wu * hu);
            for y in 0..hu {
                let row = &data[row_of(y) * stride..];
                for x in 0..wu {
                    let p = &row[x * n..x * n + n];
                    out.push(if n == 3 {
                        [p[2], p[1], p[0], 255]
                    } else {
                        {
                            let v = if n == 2 {
                                u32::from(u16::from_le_bytes([p[0], p[1]]))
                            } else {
                                u32::from_le_bytes([p[0], p[1], p[2], p[3]])
                            };
                            let a = if masks[3] == 0 {
                                255
                            } else {
                                channel(v, masks[3])
                            };
                            [
                                channel(v, masks[0]),
                                channel(v, masks[1]),
                                channel(v, masks[2]),
                                a,
                            ]
                        }
                    });
                }
            }
            // Many programs write zeros in the alpha bits of 32 bit files: read that as
            // "no alpha" rather than as an invisible image.
            if masks[3] != 0 && out.iter().all(|p| p[3] == 0) {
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
        _ => Err(bad("this kind of bitmap is not supported")),
    }
}

fn indexed(width: u32, height: u32, palette: Vec<[u8; 4]>, index: Vec<u8>) -> Result<Raster> {
    if palette.is_empty() || index.iter().any(|&i| usize::from(i) >= palette.len()) {
        return Err(bad("a pixel points past the palette"));
    }
    Ok(Raster {
        width,
        height,
        pixels: Pixels::Indexed { palette, index },
    })
}

/// Decodes RLE8 or RLE4 data into indices, rows in file order (bottom first).
fn rle(data: &[u8], w: usize, h: usize, four: bool) -> Result<Vec<u8>> {
    let mut out = vec![0u8; w * h];
    let (mut x, mut y) = (0usize, 0usize);
    let mut r = Rd::new(data, "bmp");
    let mut put = |x: &mut usize, y: usize, v: u8| {
        if *x < w && y < h {
            out[y * w + *x] = v;
        }
        *x += 1;
    };
    loop {
        let n = r.u8()?;
        let v = r.u8()?;
        if n > 0 {
            for i in 0..usize::from(n) {
                let c = if four {
                    if i % 2 == 0 { v >> 4 } else { v & 15 }
                } else {
                    v
                };
                put(&mut x, y, c);
            }
            continue;
        }
        match v {
            0 => {
                x = 0;
                y += 1;
            }
            1 => break,
            2 => {
                x += usize::from(r.u8()?);
                y += usize::from(r.u8()?);
            }
            n => {
                let n = usize::from(n);
                let len = if four { n.div_ceil(2) } else { n };
                let run = r.take(len)?;
                for i in 0..n {
                    let c = if four {
                        let b = run[i / 2];
                        if i % 2 == 0 { b >> 4 } else { b & 15 }
                    } else {
                        run[i]
                    };
                    put(&mut x, y, c);
                }
                if len % 2 == 1 {
                    r.u8()?;
                }
            }
        }
        if y >= h {
            break;
        }
    }
    Ok(out)
}

/// Writes a raster as a bitmap.
#[must_use]
pub fn write(img: &Raster) -> Vec<u8> {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut out = Vec::new();
    match &img.pixels {
        Pixels::Indexed { palette, index } if palette.len() <= 256 => {
            let stride = w.div_ceil(4) * 4;
            let colors = palette.len().max(1);
            let offset = 14 + 40 + colors * 4;
            head(&mut out, offset + stride * h, offset);
            info(&mut out, 40, img, 8, 0, stride * h, colors as u32);
            for c in palette {
                out.extend_from_slice(&[c[2], c[1], c[0], 0]);
            }
            if palette.is_empty() {
                out.extend_from_slice(&[0; 4]);
            }
            for y in (0..h).rev() {
                out.extend_from_slice(&index[y * w..y * w + w]);
                out.resize(out.len() + stride - w, 0);
            }
        }
        _ => {
            let rgba = img.rgba();
            let offset = 14 + 108;
            head(&mut out, offset + w * h * 4, offset);
            info(&mut out, 108, img, 32, 3, w * h * 4, 0);
            for m in [0x00ff_0000u32, 0x0000_ff00, 0x0000_00ff, 0xff00_0000] {
                out.extend_from_slice(&m.to_le_bytes());
            }
            out.extend_from_slice(b"BGRs");
            out.resize(out.len() + 36 + 12, 0);
            for y in (0..h).rev() {
                for p in &rgba[y * w..y * w + w] {
                    out.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
                }
            }
        }
    }
    out
}

fn head(out: &mut Vec<u8>, size: usize, offset: usize) {
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(offset as u32).to_le_bytes());
}

fn info(out: &mut Vec<u8>, size: u32, img: &Raster, bpp: u16, comp: u32, data: usize, used: u32) {
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(img.width as i32).to_le_bytes());
    out.extend_from_slice(&(img.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&bpp.to_le_bytes());
    out.extend_from_slice(&comp.to_le_bytes());
    out.extend_from_slice(&(data as u32).to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&used.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::super::tests::{every_cut, indexed, sample};
    use super::*;

    fn read_default(b: &[u8]) -> Result<Raster> {
        read(b, &Limits::default())
    }

    #[test]
    fn rgba_round_trips_with_alpha() {
        let img = sample();
        let bytes = write(&img);
        assert!(is_bmp(&bytes));
        assert_eq!(read_default(&bytes).unwrap(), img);
    }

    #[test]
    fn indexed_round_trips_with_row_padding() {
        let img = indexed();
        let back = read_default(&write(&img)).unwrap();
        let Pixels::Indexed { palette, index } = back.pixels else {
            panic!("indexed")
        };
        let Pixels::Indexed { index: want, .. } = img.pixels else {
            unreachable!()
        };
        assert_eq!(index, want);
        // Bitmap palettes carry no alpha.
        assert_eq!(palette[1], [255, 0, 0, 255]);
        assert_eq!(palette.len(), 4);
    }

    #[test]
    fn reads_24_bit_bottom_up_and_rle8() {
        // A 2x2 24 bit image written by hand: rows are bottom-up and padded to 4 bytes.
        let mut b = Vec::new();
        head(&mut b, 54 + 16, 54);
        let img = Raster {
            width: 2,
            height: 2,
            pixels: Pixels::Rgba(vec![]),
        };
        info(&mut b, 40, &img, 24, 0, 16, 0);
        b.extend_from_slice(&[0, 0, 255, 0, 255, 0, 0, 0]); // bottom: red, green
        b.extend_from_slice(&[255, 0, 0, 1, 2, 3, 0, 0]); // top: blue, (3,2,1)
        let r = read_default(&b).unwrap();
        assert_eq!(
            r.rgba(),
            vec![
                [0, 0, 255, 255],
                [3, 2, 1, 255],
                [255, 0, 0, 255],
                [0, 255, 0, 255]
            ]
        );
        // RLE8: one row "1 1 1", end of line, "0 0 0", end of bitmap.
        let mut b = Vec::new();
        let rle = [3, 1, 0, 0, 3, 0, 0, 1];
        head(&mut b, 54 + 8 + rle.len(), 54 + 8);
        let img = Raster {
            width: 3,
            height: 2,
            pixels: Pixels::Rgba(vec![]),
        };
        info(&mut b, 40, &img, 8, 1, rle.len(), 2);
        b.extend_from_slice(&[0, 0, 0, 0, 255, 255, 255, 0]);
        b.extend_from_slice(&rle);
        let r = read_default(&b).unwrap();
        let Pixels::Indexed { index, .. } = r.pixels else {
            panic!("indexed")
        };
        assert_eq!(
            index,
            vec![0, 0, 0, 1, 1, 1],
            "bottom row first in the file"
        );
    }

    #[test]
    fn damaged_files_are_errors() {
        every_cut(&write(&sample()), read_default);
        every_cut(&write(&indexed()), read_default);
        assert!(read_default(b"PK").is_err());
    }
}
