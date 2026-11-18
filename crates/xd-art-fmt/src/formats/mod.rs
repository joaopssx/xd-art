//! Single image formats written by hand from their public descriptions: BMP, TGA, PCX,
//! ICO and QOI. Each reader turns a file into a [`Raster`], each writer turns a
//! [`Raster`] into bytes. Readers check every length against the data and the limits
//! before allocating, so damaged files are errors, never panics.

pub mod bmp;
pub mod ico;
pub mod kind;
pub mod options;
pub mod pcx;
#[cfg(any(feature = "jpeg", feature = "webp"))]
pub mod photo;
pub mod qoi;
pub mod tga;

use xd_art_doc::color::{self, ColorMode};
use xd_art_doc::image::Image;
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::Sprite;
use xd_art_paint::compose;

use crate::container::Limits;
use crate::png::Decoded;
use crate::{Error, Result};

/// The pixels of a raster: RGBA, or indices into a palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pixels {
    /// Four bytes per pixel, row by row from the top.
    Rgba(Vec<[u8; 4]>),
    /// One index per pixel and the palette they point into.
    Indexed {
        /// The colors, with their alpha.
        palette: Vec<[u8; 4]>,
        /// One index per pixel, row by row from the top.
        index: Vec<u8>,
    },
}

/// An image as files see it: a size and pixels, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raster {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub pixels: Pixels,
}

impl Raster {
    /// Frame `f` of `s` as everyone sees it. Indexed sprites keep their indices and
    /// palette; the others become RGBA.
    #[must_use]
    pub fn of_frame(s: &Sprite, f: usize) -> Self {
        if s.mode() == ColorMode::Indexed && !s.palette().is_empty() {
            let img = compose::frame_native(s, f);
            let palette = (0..s.palette().len()).map(|i| s.rgba(i as u32)).collect();
            return Self {
                width: img.width(),
                height: img.height(),
                pixels: Pixels::Indexed {
                    palette,
                    index: img.bytes().to_vec(),
                },
            };
        }
        Self::of_rgba(&compose::frame_image(s, f))
    }

    /// A document image as a raster: indexed images keep `palette`, gray ones become
    /// RGBA.
    ///
    /// # Errors
    ///
    /// Never for a valid image; the `Result` is for the readers that call it.
    pub fn from_image(img: &Image, palette: &Palette) -> Result<Self> {
        let (width, height) = (img.width(), img.height());
        let pixels = match img.mode() {
            ColorMode::Indexed => Pixels::Indexed {
                palette: palette.colors().collect(),
                index: img.bytes().to_vec(),
            },
            ColorMode::Gray => Pixels::Rgba(
                img.pixels()
                    .map(|v| {
                        let (g, a) = color::ungray(v);
                        [g, g, g, a]
                    })
                    .collect(),
            ),
            ColorMode::Rgba => Pixels::Rgba(img.pixels().map(color::unpack).collect()),
        };
        Ok(Self {
            width,
            height,
            pixels,
        })
    }

    /// An RGBA image as a raster.
    #[must_use]
    pub fn of_rgba(img: &Image) -> Self {
        Self {
            width: img.width(),
            height: img.height(),
            pixels: Pixels::Rgba(img.pixels().map(color::unpack).collect()),
        }
    }

    /// Every pixel as RGBA, whatever the raster holds.
    #[must_use]
    pub fn rgba(&self) -> Vec<[u8; 4]> {
        match &self.pixels {
            Pixels::Rgba(p) => p.clone(),
            Pixels::Indexed { palette, index } => index
                .iter()
                .map(|&i| palette.get(usize::from(i)).copied().unwrap_or([0; 4]))
                .collect(),
        }
    }

    /// Whether any pixel is not fully opaque.
    #[must_use]
    pub fn has_alpha(&self) -> bool {
        self.rgba().iter().any(|p| p[3] < 255)
    }

    /// The raster as a document image, indexed with its palette or RGBA. The first
    /// fully transparent palette entry becomes the transparent index.
    ///
    /// # Errors
    ///
    /// The size does not match the pixels.
    pub fn into_decoded(self) -> Result<Decoded> {
        match self.pixels {
            Pixels::Indexed { palette, index } => {
                let clear = palette.iter().position(|c| c[3] == 0).map(|i| i as u8);
                let mut palette = Palette::new(palette);
                palette.set_transparent(clear);
                let image = Image::from_bytes(self.width, self.height, ColorMode::Indexed, index)?;
                Ok(Decoded { image, palette })
            }
            Pixels::Rgba(p) => {
                let mut image = Image::new(self.width, self.height, ColorMode::Rgba)?;
                if p.len() != self.width as usize * self.height as usize {
                    return Err(Error::Format("pixel count does not match the size".into()));
                }
                for (i, c) in p.iter().enumerate() {
                    let i = i as u32;
                    image.put(i % self.width, i / self.width, color::pack(*c));
                }
                Ok(Decoded {
                    image,
                    palette: Palette::default(),
                })
            }
        }
    }
}

/// Refuses sizes that are empty or over the limits, before anything is allocated.
pub(crate) fn check(width: u32, height: u32, limits: &Limits) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(Error::Format("the image is empty".into()));
    }
    if width > limits.side || height > limits.side {
        return Err(Error::TooLarge);
    }
    if (width as usize)
        .saturating_mul(height as usize)
        .saturating_mul(4)
        > limits.bytes
    {
        return Err(Error::TooLarge);
    }
    Ok(())
}

/// A bounds checked little endian reader over a file's bytes.
pub(crate) struct Rd<'a> {
    data: &'a [u8],
    pos: usize,
    what: &'static str,
}

impl<'a> Rd<'a> {
    pub(crate) fn new(data: &'a [u8], what: &'static str) -> Self {
        Self { data, pos: 0, what }
    }

    pub(crate) fn at(data: &'a [u8], pos: usize, what: &'static str) -> Self {
        Self { data, pos, what }
    }

    pub(crate) fn short(&self) -> Error {
        Error::Format(format!("{}: the file is cut short", self.what))
    }

    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n).ok_or_else(|| self.short())?;
        let s = self.data.get(self.pos..end).ok_or_else(|| self.short())?;
        self.pos = end;
        Ok(s)
    }

    pub(crate) fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub(crate) fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub(crate) fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub(crate) fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
}

/// Expands a channel of `bits` bits (taken by `mask`) to 8 bits.
pub(crate) fn channel(v: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = (mask >> shift).count_ones();
    let x = (v & mask) >> shift;
    if bits >= 8 {
        (x >> (bits - 8)) as u8
    } else {
        let max = (1u32 << bits) - 1;
        ((x * 255 + max / 2) / max) as u8
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A small raster with every kind of pixel: opaque, half and fully transparent.
    pub(crate) fn sample() -> Raster {
        let mut p = Vec::new();
        for y in 0..5u8 {
            for x in 0..7u8 {
                let a = match (x + y) % 3 {
                    0 => 255,
                    1 => 128,
                    _ => 0,
                };
                p.push([x * 36, y * 60, 200 - x * 10, a]);
            }
        }
        Raster {
            width: 7,
            height: 5,
            pixels: Pixels::Rgba(p),
        }
    }

    /// An indexed raster with an odd width (row padding) and a transparent entry.
    pub(crate) fn indexed() -> Raster {
        let palette = vec![
            [0, 0, 0, 0],
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [9, 8, 7, 255],
        ];
        let index = (0..5 * 3).map(|i| (i % 4) as u8).collect();
        Raster {
            width: 5,
            height: 3,
            pixels: Pixels::Indexed { palette, index },
        }
    }

    /// Every prefix of `bytes` must fail cleanly or decode, never panic.
    pub(crate) fn every_cut(bytes: &[u8], read: impl Fn(&[u8]) -> Result<Raster>) {
        for n in 0..bytes.len() {
            let _ = read(&bytes[..n]);
        }
        let mut flipped = bytes.to_vec();
        for i in 0..flipped.len() {
            flipped[i] ^= 0xa5;
            let _ = read(&flipped);
            flipped[i] ^= 0xa5;
        }
    }

    #[test]
    fn channels_expand_to_eight_bits() {
        assert_eq!(channel(0x1f, 0x1f), 255);
        assert_eq!(channel(0, 0x1f), 0);
        assert_eq!(channel(0x7c00, 0x7c00), 255);
        assert_eq!(channel(0xff00_0000, 0xff00_0000), 255);
        assert_eq!(channel(5, 0), 0);
    }

    #[test]
    fn limits_are_checked_before_allocating() {
        let l = Limits::default();
        assert!(check(0, 5, &l).is_err());
        assert!(matches!(check(l.side + 1, 1, &l), Err(Error::TooLarge)));
        assert!(check(4, 4, &l).is_ok());
    }

    #[test]
    fn indexed_rasters_become_indexed_images() {
        let d = indexed().into_decoded().unwrap();
        assert_eq!(d.image.mode(), ColorMode::Indexed);
        assert_eq!(d.palette.transparent(), Some(0));
        assert_eq!(d.image.at(1, 0), 1);
    }
}
