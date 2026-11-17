//! PCX images.
//!
//! Reads 256 color images (palette at the end of the file), 16 color images (one plane
//! of 4 bits or four planes of 1 bit, palette in the header), black and white images,
//! and 24 and 32 bit images stored as 3 or 4 planes of 8 bits. Writes indexed rasters as
//! 256 color images and the rest as 24 bit, since most PCX readers ignore a fourth
//! plane; alpha is lost there, and Studio says so before saving.

use super::{Pixels, Raster, Rd, check};
use crate::container::Limits;
use crate::{Error, Result};

fn bad(why: &str) -> Error {
    Error::Format(format!("pcx: {why}"))
}

/// Whether `bytes` look like a PCX file.
#[must_use]
pub fn is_pcx(bytes: &[u8]) -> bool {
    bytes.len() >= 128 && bytes[0] == 0x0a && bytes[1] <= 5 && bytes[2] <= 1
}

/// Reads a PCX file.
///
/// # Errors
///
/// Not a PCX, a kind this reader does not know, damaged, or over the limits.
#[allow(clippy::too_many_lines)] // the header, then one branch per pixel layout
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    let mut r = Rd::new(bytes, "pcx");
    let head = r.take(128)?;
    if head[0] != 0x0a {
        return Err(bad("not a pcx file"));
    }
    let encoded = head[2] == 1;
    let bits = head[3];
    let word = |i: usize| u32::from(u16::from_le_bytes([head[i], head[i + 1]]));
    let (x0, y0, x1, y1) = (word(4), word(6), word(8), word(10));
    if x1 < x0 || y1 < y0 {
        return Err(bad("bad image box"));
    }
    let (width, height) = (x1 - x0 + 1, y1 - y0 + 1);
    check(width, height, limits)?;
    let planes = usize::from(head[65]);
    let line = word(66) as usize;
    let (w, h) = (width as usize, height as usize);
    if line * 8 < w * usize::from(bits) || planes == 0 {
        return Err(bad("bad line length"));
    }
    // Decode every scan line: `planes` runs of `line` bytes each.
    let total = line * planes * h;
    if total > limits.bytes {
        return Err(Error::TooLarge);
    }
    let mut raw = Vec::with_capacity(total);
    while raw.len() < total {
        let b = r.u8()?;
        if encoded && b & 0xc0 == 0xc0 {
            let v = r.u8()?;
            raw.resize(raw.len() + usize::from(b & 0x3f), v);
        } else {
            raw.push(b);
        }
    }
    raw.truncate(total);
    let row = |y: usize, p: usize| &raw[(y * planes + p) * line..(y * planes + p + 1) * line];
    let header_palette: Vec<[u8; 4]> = head[16..64]
        .chunks_exact(3)
        .map(|c| [c[0], c[1], c[2], 255])
        .collect();
    match (bits, planes) {
        (8, 1) => {
            let end = bytes
                .len()
                .checked_sub(769)
                .ok_or_else(|| bad("no palette"))?;
            if bytes[end] != 0x0c {
                return Err(bad("no 256 color palette at the end"));
            }
            let palette = bytes[end + 1..]
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2], 255])
                .collect();
            let index = (0..h).flat_map(|y| row(y, 0)[..w].to_vec()).collect();
            Ok(Raster {
                width,
                height,
                pixels: Pixels::Indexed { palette, index },
            })
        }
        (8, 3 | 4) => {
            let mut out = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let a = if planes == 4 { row(y, 3)[x] } else { 255 };
                    out.push([row(y, 0)[x], row(y, 1)[x], row(y, 2)[x], a]);
                }
            }
            Ok(Raster {
                width,
                height,
                pixels: Pixels::Rgba(out),
            })
        }
        (1 | 4, 1) | (1, 4) => {
            let mut index = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let v = if bits == 4 {
                        let b = row(y, 0)[x / 2];
                        if x % 2 == 0 { b >> 4 } else { b & 15 }
                    } else {
                        (0..planes)
                            .fold(0u8, |v, p| v | ((row(y, p)[x / 8] >> (7 - x % 8)) & 1) << p)
                    };
                    index.push(v);
                }
            }
            let palette = if bits == 1 && planes == 1 {
                vec![[0, 0, 0, 255], [255, 255, 255, 255]]
            } else {
                header_palette
            };
            Ok(Raster {
                width,
                height,
                pixels: Pixels::Indexed { palette, index },
            })
        }
        _ => Err(bad("this kind of pcx is not supported")),
    }
}

/// Run length encodes one scan line run of a plane.
fn encode(line: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    while i < line.len() {
        let v = line[i];
        let mut n = 1;
        while i + n < line.len() && n < 63 && line[i + n] == v {
            n += 1;
        }
        if n > 1 || v & 0xc0 == 0xc0 {
            out.push(0xc0 | n as u8);
        }
        out.push(v);
        i += n;
    }
}

/// Writes a raster as a PCX file (256 colors or 24 bit, see the module notes).
#[must_use]
pub fn write(img: &Raster) -> Vec<u8> {
    let (w, h) = (img.width as usize, img.height as usize);
    let line = w + w % 2;
    let (planes, palette) = match &img.pixels {
        Pixels::Indexed { palette, .. } if palette.len() <= 256 => (1, Some(palette)),
        _ => (3, None),
    };
    let mut out = vec![0u8; 128];
    out[0] = 0x0a;
    out[1] = 5;
    out[2] = 1;
    out[3] = 8;
    out[8..10].copy_from_slice(&((w - 1) as u16).to_le_bytes());
    out[10..12].copy_from_slice(&((h - 1) as u16).to_le_bytes());
    out[12..14].copy_from_slice(&72u16.to_le_bytes());
    out[14..16].copy_from_slice(&72u16.to_le_bytes());
    out[65] = planes;
    out[66..68].copy_from_slice(&(line as u16).to_le_bytes());
    out[68] = 1;
    let mut buf = vec![0u8; line];
    if let (Pixels::Indexed { index, .. }, Some(palette)) = (&img.pixels, palette) {
        {
            for y in 0..h {
                buf[..w].copy_from_slice(&index[y * w..y * w + w]);
                encode(&buf, &mut out);
            }
            out.push(0x0c);
            for i in 0..256 {
                let c = palette.get(i).copied().unwrap_or([0; 4]);
                out.extend_from_slice(&c[..3]);
            }
        }
    } else {
        {
            let rgba = img.rgba();
            for y in 0..h {
                for p in 0..3 {
                    for (b, c) in buf.iter_mut().zip(&rgba[y * w..y * w + w]) {
                        *b = c[p];
                    }
                    encode(&buf, &mut out);
                }
            }
        }
    }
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
    fn indexed_round_trips() {
        let img = indexed();
        let back = read_default(&write(&img)).unwrap();
        let (
            Pixels::Indexed { index, palette },
            Pixels::Indexed {
                index: want,
                palette: p0,
            },
        ) = (back.pixels, img.pixels)
        else {
            panic!("indexed")
        };
        assert_eq!(index, want);
        assert_eq!(palette[2], p0[2]);
        assert_eq!(palette.len(), 256, "pcx palettes always have 256 entries");
    }

    #[test]
    fn rgb_round_trips_without_alpha() {
        let img = sample();
        let back = read_default(&write(&img)).unwrap();
        let want: Vec<[u8; 4]> = img.rgba().iter().map(|p| [p[0], p[1], p[2], 255]).collect();
        assert_eq!(back.rgba(), want);
    }

    #[test]
    fn reads_four_one_bit_planes() {
        // 8x1, 16 colors in four bit planes: pixel x gets color x.
        let mut b = vec![0u8; 128];
        b[0] = 0x0a;
        b[1] = 5;
        b[3] = 1;
        b[8] = 7;
        b[65] = 4;
        b[66] = 1;
        for i in 0..16 {
            b[16 + i * 3] = i as u8 * 16;
        }
        // Plane p holds bit p of each pixel's index, pixels 0..8 from the high bit.
        for p in 0..4 {
            let mut v = 0u8;
            for x in 0..8u8 {
                v |= ((x >> p) & 1) << (7 - x);
            }
            b.push(v);
        }
        let r = read_default(&b).unwrap();
        let Pixels::Indexed { index, .. } = r.pixels else {
            panic!("indexed")
        };
        assert_eq!(index, (0..8).collect::<Vec<u8>>());
    }

    #[test]
    fn damaged_files_are_errors() {
        every_cut(&write(&sample()), read_default);
        every_cut(&write(&indexed()), read_default);
    }
}
