//! Selections as images: saved as an 8 bit gray PNG (white selected, black not, grays
//! partly), and read back from any PNG.
//!
//! A picture that was not saved as a mask is read by how light each pixel is (the
//! same weights as gray sprites use) times its alpha, so a white shape on a clear or
//! black background selects the shape. When the picture is not the sprite's size it is
//! placed by a [`Fit`].

use std::io::Cursor;

use ::png as codec;
use xd_art_doc::image::Rect;
use xd_art_doc::selection::Mask;

use crate::container::Limits;
use crate::{Error, Result};

fn bad(e: impl std::fmt::Display) -> Error {
    Error::Format(format!("mask: {e}"))
}

/// How a picture of another size is placed on the sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fit {
    /// At the top left corner, cut where it does not fit.
    #[default]
    Corner,
    /// Centered, cut where it does not fit.
    Center,
    /// Stretched to the sprite's size, nearest pixel.
    Stretch,
}

/// The selection as an 8 bit gray PNG.
///
/// # Errors
///
/// The PNG cannot be written (an empty mask).
pub fn write(m: &Mask) -> Result<Vec<u8>> {
    let (w, h) = m.size();
    if w == 0 || h == 0 {
        return Err(bad("empty"));
    }
    let mut out = Vec::new();
    let mut enc = codec::Encoder::new(&mut out, w, h);
    enc.set_color(codec::ColorType::Grayscale);
    enc.set_depth(codec::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(bad)?;
    wr.write_image_data(m.values()).map_err(bad)?;
    wr.finish().map_err(bad)?;
    Ok(out)
}

/// A picture read as selection values, before it is placed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// One value per pixel, row by row: 0 not selected, 255 selected.
    pub values: Vec<u8>,
}

/// Reads any PNG as selection values.
///
/// # Errors
///
/// Not a PNG, damaged, or larger than `limits`.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Picture> {
    let mut dec = codec::Decoder::new_with_limits(
        Cursor::new(bytes),
        codec::Limits {
            bytes: limits.bytes,
        },
    );
    dec.set_transformations(codec::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(bad)?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w > limits.side || h > limits.side {
        return Err(bad(format!(
            "{w} x {h} is larger than {} on a side",
            limits.side
        )));
    }
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| bad("too large"))?
    ];
    let frame = reader.next_frame(&mut buf).map_err(bad)?;
    let raw = &buf[..frame.buffer_size()];
    // Lightness with the gray sprite weights, times alpha.
    let light = |r: u8, g: u8, b: u8, a: u8| {
        let l = (299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) + 500) / 1000;
        ((l * u32::from(a) + 127) / 255) as u8
    };
    let values: Vec<u8> = match frame.color_type {
        codec::ColorType::Grayscale => raw.to_vec(),
        codec::ColorType::GrayscaleAlpha => raw
            .chunks_exact(2)
            .map(|p| light(p[0], p[0], p[0], p[1]))
            .collect(),
        codec::ColorType::Rgb => raw
            .chunks_exact(3)
            .map(|p| light(p[0], p[1], p[2], 255))
            .collect(),
        codec::ColorType::Rgba => raw
            .chunks_exact(4)
            .map(|p| light(p[0], p[1], p[2], p[3]))
            .collect(),
        codec::ColorType::Indexed => return Err(bad("indexed data left unexpanded")),
    };
    Ok(Picture {
        width: w,
        height: h,
        values,
    })
}

impl Picture {
    /// The selection on a sprite of `size`, placed by `fit`.
    #[must_use]
    pub fn place(&self, size: (u32, u32), fit: Fit) -> Mask {
        let (w, h) = size;
        let mut m = Mask::new(w, h);
        let at = |x: u32, y: u32| self.values[(y * self.width + x) as usize];
        match fit {
            Fit::Corner | Fit::Center => {
                let (ox, oy) = if fit == Fit::Center {
                    (
                        (i64::from(w) - i64::from(self.width)) / 2,
                        (i64::from(h) - i64::from(self.height)) / 2,
                    )
                } else {
                    (0, 0)
                };
                let r = Rect::new(0, 0, w, h);
                for y in 0..self.height {
                    for x in 0..self.width {
                        let (sx, sy) = (i64::from(x) + ox, i64::from(y) + oy);
                        if let (Ok(sx), Ok(sy)) = (i32::try_from(sx), i32::try_from(sy))
                            && r.contains(sx, sy)
                        {
                            m.set(sx, sy, at(x, y));
                        }
                    }
                }
            }
            Fit::Stretch => {
                if self.width == 0 || self.height == 0 {
                    return m;
                }
                for y in 0..h {
                    for x in 0..w {
                        let sx = (u64::from(x) * u64::from(self.width) / u64::from(w)) as u32;
                        let sy = (u64::from(y) * u64::from(self.height) / u64::from(h)) as u32;
                        m.set(x as i32, y as i32, at(sx, sy));
                    }
                }
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{self, ColorMode};
    use xd_art_doc::image::Image;
    use xd_art_doc::selection::Op;

    #[test]
    fn masks_come_back_exactly() {
        let mut m = Mask::new(6, 4);
        m.combine(&Mask::rect(6, 4, Rect::new(1, 1, 3, 2)), Op::Add);
        m.set(5, 3, 77);
        let p = read(&write(&m).unwrap(), &Limits::default()).unwrap();
        assert_eq!(p.place((6, 4), Fit::Corner), m);
    }

    #[test]
    fn color_pictures_read_by_lightness_and_alpha() {
        let mut img = Image::new(3, 1, ColorMode::Rgba).unwrap();
        img.set(0, 0, color::pack([255, 255, 255, 255]));
        img.set(1, 0, color::pack([255, 255, 255, 0]));
        img.set(2, 0, color::pack([255, 0, 0, 255]));
        let png = crate::png::encode(&img, 1).unwrap();
        let p = read(&png, &Limits::default()).unwrap();
        assert_eq!(p.values, [255, 0, 76]);
    }

    #[test]
    fn other_sizes_are_placed() {
        let p = Picture {
            width: 2,
            height: 2,
            values: vec![255, 0, 0, 255],
        };
        let corner = p.place((4, 4), Fit::Corner);
        assert!(corner.contains(0, 0) && corner.contains(1, 1) && !corner.contains(3, 3));
        let center = p.place((4, 4), Fit::Center);
        assert!(center.contains(1, 1) && center.contains(2, 2) && !center.contains(0, 0));
        let big = p.place((4, 4), Fit::Stretch);
        assert_eq!(big.count(), 8, "each pixel becomes a 2x2 block");
        // Larger than the sprite: cut.
        let wide = Picture {
            width: 5,
            height: 1,
            values: vec![255; 5],
        };
        assert_eq!(wide.place((3, 3), Fit::Center).count(), 3);
        assert!(read(b"nope", &Limits::default()).is_err());
    }
}
