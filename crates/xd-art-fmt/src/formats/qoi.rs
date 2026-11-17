//! QOI, the "quite OK image" format: a short header and a byte stream of six simple
//! operations against the previous pixel and a 64 entry color table. Written from the
//! published specification (version 1.0).

use super::{Pixels, Raster, Rd, check};
use crate::container::Limits;
use crate::{Error, Result};

const END: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];

fn bad(why: &str) -> Error {
    Error::Format(format!("qoi: {why}"))
}

/// Whether `bytes` start like a QOI file.
#[must_use]
pub fn is_qoi(bytes: &[u8]) -> bool {
    bytes.starts_with(b"qoif")
}

fn slot(p: [u8; 4]) -> usize {
    (usize::from(p[0]) * 3 + usize::from(p[1]) * 5 + usize::from(p[2]) * 7 + usize::from(p[3]) * 11)
        % 64
}

/// Reads a QOI file.
///
/// # Errors
///
/// Not QOI, damaged, or over the limits.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    let mut r = Rd::new(bytes, "qoi");
    if r.take(4)? != b"qoif" {
        return Err(bad("not a qoi file"));
    }
    let be = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    let width = be(r.take(4)?);
    let height = be(r.take(4)?);
    let channels = r.u8()?;
    r.u8()?;
    if !matches!(channels, 3 | 4) {
        return Err(bad("channels must be 3 or 4"));
    }
    check(width, height, limits)?;
    let count = width as usize * height as usize;
    let mut out = Vec::with_capacity(count);
    let mut table = [[0u8; 4]; 64];
    let mut p = [0u8, 0, 0, 255];
    while out.len() < count {
        let b = r.u8()?;
        match b {
            0xfe => {
                let c = r.take(3)?;
                p = [c[0], c[1], c[2], p[3]];
            }
            0xff => {
                let c = r.take(4)?;
                p = [c[0], c[1], c[2], c[3]];
            }
            _ => match b >> 6 {
                0 => p = table[usize::from(b)],
                1 => {
                    let d = |s: u8| ((b >> s) & 3).wrapping_sub(2);
                    p = [
                        p[0].wrapping_add(d(4)),
                        p[1].wrapping_add(d(2)),
                        p[2].wrapping_add(d(0)),
                        p[3],
                    ];
                }
                2 => {
                    let g = (b & 63).wrapping_sub(32);
                    let n = r.u8()?;
                    let rg = (n >> 4).wrapping_sub(8);
                    let bg = (n & 15).wrapping_sub(8);
                    p = [
                        p[0].wrapping_add(g.wrapping_add(rg)),
                        p[1].wrapping_add(g),
                        p[2].wrapping_add(g.wrapping_add(bg)),
                        p[3],
                    ];
                }
                _ => {
                    let n = usize::from(b & 63) + 1;
                    for _ in 1..n.min(count - out.len()) {
                        out.push(p);
                    }
                }
            },
        }
        table[slot(p)] = p;
        out.push(p);
    }
    out.truncate(count);
    Ok(Raster {
        width,
        height,
        pixels: Pixels::Rgba(out),
    })
}

/// Writes a raster as QOI, with four channels when any pixel is not opaque.
#[must_use]
pub fn write(img: &Raster) -> Vec<u8> {
    let rgba = img.rgba();
    let channels = if rgba.iter().any(|p| p[3] < 255) {
        4
    } else {
        3
    };
    let mut out = b"qoif".to_vec();
    out.extend_from_slice(&img.width.to_be_bytes());
    out.extend_from_slice(&img.height.to_be_bytes());
    out.extend_from_slice(&[channels, 0]);
    let mut table = [[0u8; 4]; 64];
    let mut prev = [0u8, 0, 0, 255];
    let mut run = 0u8;
    for (i, &p) in rgba.iter().enumerate() {
        if p == prev {
            run += 1;
            if run == 62 || i + 1 == rgba.len() {
                out.push(0xc0 | (run - 1));
                run = 0;
            }
            continue;
        }
        if run > 0 {
            out.push(0xc0 | (run - 1));
            run = 0;
        }
        let s = slot(p);
        if table[s] == p {
            out.push(s as u8);
        } else {
            table[s] = p;
            if p[3] == prev[3] {
                let dr = p[0].wrapping_sub(prev[0]) as i8;
                let dg = p[1].wrapping_sub(prev[1]) as i8;
                let db = p[2].wrapping_sub(prev[2]) as i8;
                let (rg, bg) = (dr.wrapping_sub(dg), db.wrapping_sub(dg));
                if (-2..2).contains(&dr) && (-2..2).contains(&dg) && (-2..2).contains(&db) {
                    out.push(0x40 | ((dr + 2) as u8) << 4 | ((dg + 2) as u8) << 2 | (db + 2) as u8);
                } else if (-32..32).contains(&dg) && (-8..8).contains(&rg) && (-8..8).contains(&bg)
                {
                    out.push(0x80 | (dg + 32) as u8);
                    out.push(((rg + 8) as u8) << 4 | (bg + 8) as u8);
                } else {
                    out.extend_from_slice(&[0xfe, p[0], p[1], p[2]]);
                }
            } else {
                out.extend_from_slice(&[0xff, p[0], p[1], p[2], p[3]]);
            }
        }
        prev = p;
    }
    out.extend_from_slice(&END);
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
    fn round_trips() {
        let img = sample();
        assert_eq!(read_default(&write(&img)).unwrap(), img);
        let ix = indexed();
        assert_eq!(read_default(&write(&ix)).unwrap().rgba(), ix.rgba());
    }

    #[test]
    fn every_operation_round_trips() {
        // Small steps (diff), medium steps (luma), repeats (run, index) and big jumps.
        let mut p = Vec::new();
        for i in 0..300u32 {
            let v = (i % 7) as u8;
            p.push(match i % 5 {
                1 => [v + 20, v + 25, v + 18, 255],
                2 | 3 => [200, 10, 90, 128],
                _ => [v, v + 1, v + 2, 255],
            });
        }
        p.extend(std::iter::repeat_n([4, 4, 4, 255], 130));
        let img = Raster {
            width: 43,
            height: 10,
            pixels: Pixels::Rgba(p),
        };
        assert_eq!(read_default(&write(&img)).unwrap(), img);
    }

    #[test]
    fn opaque_images_use_three_channels() {
        let img = Raster {
            width: 2,
            height: 1,
            pixels: Pixels::Rgba(vec![[1, 2, 3, 255]; 2]),
        };
        assert_eq!(write(&img)[12], 3);
    }

    #[test]
    fn damaged_files_are_errors() {
        every_cut(&write(&sample()), read_default);
    }
}
