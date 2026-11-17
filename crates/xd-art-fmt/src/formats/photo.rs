//! JPEG and WebP, through the `image` crate, each behind its own feature (`jpeg`,
//! `webp`) so builds that do not want them do not carry the decoders. JPEG has no
//! transparency: writing composites the image over a solid background. WebP is
//! written lossless, which is what pixel art wants.

use std::io::Cursor;

use image::{ExtendedColorType, ImageEncoder, ImageFormat, ImageReader};

use super::{Pixels, Raster, check};
use crate::container::Limits;
use crate::{Error, Result};

fn bad(what: &str, e: impl std::fmt::Display) -> Error {
    Error::Format(format!("{what}: {e}"))
}

fn read(bytes: &[u8], limits: &Limits, format: ImageFormat, what: &str) -> Result<Raster> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut l = image::Limits::default();
    l.max_image_width = Some(limits.side);
    l.max_image_height = Some(limits.side);
    l.max_alloc = Some(limits.bytes as u64);
    reader.limits(l);
    let img = reader.decode().map_err(|e| match e {
        image::ImageError::Limits(_) => Error::TooLarge,
        e => bad(what, e),
    })?;
    let rgba = img.to_rgba8();
    check(rgba.width(), rgba.height(), limits)?;
    Ok(Raster {
        width: rgba.width(),
        height: rgba.height(),
        pixels: Pixels::Rgba(rgba.pixels().map(|p| p.0).collect()),
    })
}

/// Reads a JPEG file.
///
/// # Errors
///
/// Not a JPEG, damaged, or over the limits.
#[cfg(feature = "jpeg")]
pub fn read_jpeg(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    read(bytes, limits, ImageFormat::Jpeg, "jpeg")
}

/// Reads a WebP file (the first frame of an animated one).
///
/// # Errors
///
/// Not a WebP, damaged, or over the limits.
#[cfg(feature = "webp")]
pub fn read_webp(bytes: &[u8], limits: &Limits) -> Result<Raster> {
    read(bytes, limits, ImageFormat::WebP, "webp")
}

/// Writes a JPEG at `quality` (1 to 100), with transparent pixels composited over
/// `background`.
///
/// # Errors
///
/// The encoder refused the image.
#[cfg(feature = "jpeg")]
pub fn write_jpeg(img: &Raster, quality: u8, background: [u8; 3]) -> Result<Vec<u8>> {
    let rgb: Vec<u8> = img
        .rgba()
        .iter()
        .flat_map(|p| {
            let a = u32::from(p[3]);
            let mix =
                |c: u8, b: u8| ((u32::from(c) * a + u32::from(b) * (255 - a) + 127) / 255) as u8;
            [
                mix(p[0], background[0]),
                mix(p[1], background[1]),
                mix(p[2], background[2]),
            ]
        })
        .collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
        .write_image(&rgb, img.width, img.height, ExtendedColorType::Rgb8)
        .map_err(|e| bad("jpeg", e))?;
    Ok(out)
}

/// Writes a lossless WebP.
///
/// # Errors
///
/// The encoder refused the image.
#[cfg(feature = "webp")]
pub fn write_webp(img: &Raster) -> Result<Vec<u8>> {
    let data: Vec<u8> = img.rgba().into_iter().flatten().collect();
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .write_image(&data, img.width, img.height, ExtendedColorType::Rgba8)
        .map_err(|e| bad("webp", e))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{every_cut, sample};
    #[allow(unused_imports)]
    use super::*;

    #[cfg(feature = "jpeg")]
    #[test]
    fn jpeg_round_trips_close_and_flattens_alpha() {
        let flat = Raster {
            width: 16,
            height: 16,
            pixels: Pixels::Rgba(vec![[200, 100, 50, 255]; 256]),
        };
        let back = read_jpeg(&write_jpeg(&flat, 95, [0; 3]).unwrap(), &Limits::default()).unwrap();
        for (a, b) in back.rgba().iter().zip(flat.rgba()) {
            for c in 0..3 {
                assert!(a[c].abs_diff(b[c]) <= 3, "{a:?} vs {b:?}");
            }
            assert_eq!(a[3], 255);
        }
        let clear = Raster {
            width: 8,
            height: 8,
            pixels: Pixels::Rgba(vec![[0, 0, 0, 0]; 64]),
        };
        let white = read_jpeg(
            &write_jpeg(&clear, 95, [255; 3]).unwrap(),
            &Limits::default(),
        )
        .unwrap();
        assert!(white.rgba().iter().all(|p| p[0] > 250));
        every_cut(&write_jpeg(&sample(), 80, [0; 3]).unwrap(), |b| {
            read_jpeg(b, &Limits::default())
        });
    }

    #[cfg(feature = "webp")]
    #[test]
    fn webp_round_trips_exactly() {
        let img = sample();
        let back = read_webp(&write_webp(&img).unwrap(), &Limits::default()).unwrap();
        assert_eq!(back.rgba(), img.rgba());
        every_cut(&write_webp(&img).unwrap(), |b| {
            read_webp(b, &Limits::default())
        });
    }
}
