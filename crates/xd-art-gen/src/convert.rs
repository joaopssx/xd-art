//! The xd-art conversion engine as a generator, and on layers and cels.
//!
//! Nothing here converts pixels itself: images go into `xd_art_core`'s pipeline with
//! the same settings Convert uses, and the result comes back as a Studio image. Only
//! the size is decided here: a generator's size, or the cel's own size when a cel is
//! converted in place.

use std::hash::{Hash, Hasher};

use xd_art_core::buffer::Image as CoreImage;
use xd_art_core::pipeline::Pipeline;
use xd_art_core::settings::{Settings, Size};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::selection::Mask;
use xd_art_doc::sprite::Sprite;

use crate::generator::{Cancel, Generator, Param};
use crate::{Error, Result};

/// An RGBA Studio image as an engine image.
///
/// # Errors
///
/// The image is not RGBA.
pub fn to_engine(img: &Image) -> Result<CoreImage> {
    if img.mode() != ColorMode::Rgba {
        return Err(Error::Invalid("image mode, RGBA expected"));
    }
    Ok(CoreImage::from_rgba(
        img.width(),
        img.height(),
        img.bytes(),
    )?)
}

/// An engine image as an RGBA Studio image.
///
/// # Errors
///
/// The size is not valid for a Studio image.
pub fn from_engine(img: &CoreImage) -> Result<Image> {
    let mut out = Image::new(img.width(), img.height(), ColorMode::Rgba)?;
    out.bytes_mut().copy_from_slice(&img.to_rgba());
    Ok(out)
}

/// A number standing for `img`'s pixels, so the engine can tell sources apart.
fn id(img: &Image) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (img.width(), img.height(), img.bytes()).hash(&mut h);
    h.finish()
}

/// `src` converted with `settings`, sampled to `size`.
///
/// # Errors
///
/// The settings are invalid, the run was cancelled, or the source is not RGBA.
pub fn convert(
    src: &Image,
    settings: &Settings,
    size: (u32, u32),
    cancel: &Cancel,
) -> Result<Image> {
    convert_with_palette(src, settings, size, cancel).map(|(img, _)| img)
}

/// Like [`convert`], with the palette the engine used.
///
/// # Errors
///
/// See [`convert`].
pub fn convert_with_palette(
    src: &Image,
    settings: &Settings,
    size: (u32, u32),
    cancel: &Cancel,
) -> Result<(Image, Vec<[u8; 3]>)> {
    let mut s = settings.clone();
    s.sample.size = Size::Absolute {
        width: size.0,
        height: size.1,
        keep_aspect: false,
    };
    let mut p = Pipeline::default();
    p.run(&to_engine(src)?, id(src), &s, cancel)?;
    let out = p
        .output()
        .ok_or(Error::Invalid("conversion without output"))?;
    let palette = p.palette().map(<[[u8; 3]]>::to_vec).unwrap_or_default();
    Ok((from_engine(out)?, palette))
}

/// The engine with fixed settings and a source image, as a generator: the size asked
/// for is the size of the pixel art.
pub struct Converter {
    /// The image to convert, RGBA.
    pub source: Image,
    /// The conversion settings, as in Convert.
    pub settings: Settings,
}

impl Generator for Converter {
    fn name(&self) -> &'static str {
        "convert"
    }

    fn params(&self) -> Vec<Param> {
        Vec::new()
    }

    fn generate(&self, size: (u32, u32), _: &[f64], _: u64, cancel: &Cancel) -> Result<Image> {
        convert(&self.source, &self.settings, size, cancel)
    }
}

/// The sprite's values for RGBA `img`, row by row: each pixel's closest value (the
/// nearest palette color in an indexed sprite).
fn values_of(s: &Sprite, img: &Image) -> Vec<u32> {
    (0..img.height())
        .flat_map(|y| (0..img.width()).map(move |x| (x, y)))
        .map(|(x, y)| s.value(xd_art_doc::color::unpack(img.at(x, y))))
        .collect()
}

/// The cel of `layer` at `frame` as RGBA, ready to convert away from the sprite (on
/// another thread), or `None` without a cel.
///
/// # Errors
///
/// The cel's image could not be made RGBA.
pub fn cel_source(s: &Sprite, layer: LayerId, frame: usize) -> Result<Option<Image>> {
    let Some(img) = s.cel_image(layer, frame) else {
        return Ok(None);
    };
    to_rgba(s, img).map(Some)
}

/// Writes `out`, the conversion of the cel's [`cel_source`], into the cel of `layer` at
/// `frame` as one undo step (or as part of the step already open). With `only`, only
/// the pixels inside that selection change. Returns the changed area in sprite pixels.
///
/// # Errors
///
/// No cel there, or `out` is not the cel's size.
pub fn apply_cel(
    s: &mut Sprite,
    layer: LayerId,
    frame: usize,
    out: &Image,
    only: Option<&Mask>,
) -> Result<Rect> {
    let cel = s.cel(layer, frame).copied().ok_or(Error::Invalid("cel"))?;
    let img = s.image(cel.image).ok_or(Error::Invalid("cel"))?;
    let (w, h) = (img.width(), img.height());
    if (out.width(), out.height()) != (w, h) {
        return Err(Error::Invalid("converted size"));
    }
    let values = values_of(s, out);
    let area = Rect::new(0, 0, w, h);
    // Inside a larger step (a whole layer), the step stays open for the caller.
    let own = !s.history().is_open();
    s.begin("convert");
    if let Some(target) = s.edit(cel.image, area) {
        let mut v = values.into_iter();
        for y in 0..h {
            for x in 0..w {
                let value = v.next().unwrap_or_default();
                let inside = only.is_none_or(|m| {
                    let (sx, sy) = (
                        i64::from(cel.x) + i64::from(x),
                        i64::from(cel.y) + i64::from(y),
                    );
                    i32::try_from(sx)
                        .is_ok_and(|sx| i32::try_from(sy).is_ok_and(|sy| m.contains(sx, sy)))
                });
                if inside {
                    target.put(x, y, value);
                }
            }
        }
    }
    if own {
        s.commit();
    }
    Ok(Rect::new(cel.x, cel.y, w, h))
}

/// The cel of `layer` at `frame` converted in place, at its own size, as one undo
/// step. Returns the changed area in sprite pixels, or `None` without a cel.
///
/// # Errors
///
/// The conversion failed or was cancelled; the cel is then left as it was.
pub fn convert_cel(
    s: &mut Sprite,
    layer: LayerId,
    frame: usize,
    settings: &Settings,
    cancel: &Cancel,
) -> Result<Option<Rect>> {
    let Some(src) = cel_source(s, layer, frame)? else {
        return Ok(None);
    };
    let out = convert(&src, settings, (src.width(), src.height()), cancel)?;
    apply_cel(s, layer, frame, &out, None).map(Some)
}

/// Every cel of `layer` converted in place, as one undo step.
///
/// # Errors
///
/// A conversion failed or was cancelled; nothing is changed then.
pub fn convert_layer(
    s: &mut Sprite,
    layer: LayerId,
    settings: &Settings,
    cancel: &Cancel,
) -> Result<usize> {
    let frames: Vec<usize> = s
        .cels()
        .filter(|(l, _, _)| *l == layer)
        .map(|(_, f, _)| f)
        .collect();
    s.begin("convert layer");
    let mut n = 0;
    for f in frames {
        match convert_cel(s, layer, f, settings, cancel) {
            Ok(Some(_)) => n += 1,
            Ok(None) => {}
            Err(e) => {
                s.rollback();
                return Err(e);
            }
        }
    }
    s.commit();
    Ok(n)
}

/// `img`, of the sprite's mode, as RGBA.
fn to_rgba(s: &Sprite, img: &Image) -> Result<Image> {
    if img.mode() == ColorMode::Rgba {
        return Ok(img.clone());
    }
    let mut out = Image::new(img.width(), img.height(), ColorMode::Rgba)?;
    for y in 0..img.height() {
        for x in 0..img.width() {
            out.put(x, y, xd_art_doc::color::pack(s.rgba(img.at(x, y))));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::settings::DitherMode;
    use xd_art_doc::color::pack;

    fn gradient(w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        for y in 0..h {
            for x in 0..w {
                let r = u8::try_from(x * 255 / w).unwrap();
                let g = u8::try_from(y * 255 / h).unwrap();
                img.put(x, y, pack([r, g, 90, 255]));
            }
        }
        img
    }

    #[test]
    fn images_cross_to_the_engine_and_back() {
        let g = gradient(5, 3);
        assert_eq!(from_engine(&to_engine(&g).unwrap()).unwrap(), g);
    }

    #[test]
    fn the_generator_gives_the_size_asked_for() {
        let c = Converter {
            source: gradient(64, 48),
            settings: Settings::default(),
        };
        let img = c.generate((16, 12), &[], 0, &Cancel::new()).unwrap();
        assert_eq!((img.width(), img.height()), (16, 12));
        // The same engine call gives the same pixels.
        let mut s = Settings::default();
        s.sample.size = Size::Absolute {
            width: 16,
            height: 12,
            keep_aspect: false,
        };
        let mut p = Pipeline::default();
        p.run(&to_engine(&c.source).unwrap(), 1, &s, &Cancel::new())
            .unwrap();
        assert_eq!(from_engine(p.output().unwrap()).unwrap(), img);
    }

    #[test]
    fn a_selection_limits_what_changes() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("draw");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 8, 8)).unwrap();
        s.edit(id, Rect::new(0, 0, 8, 8))
            .unwrap()
            .blit(&gradient(8, 8), 0, 0);
        s.commit();
        let src = cel_source(&s, l, 0).unwrap().unwrap();
        let mut out = src.clone();
        out.fill(pack([1, 2, 3, 255]));
        let m = Mask::rect(8, 8, Rect::new(2, 2, 3, 3));
        apply_cel(&mut s, l, 0, &out, Some(&m)).unwrap();
        let img = s.cel_image(l, 0).unwrap();
        assert_eq!(img.get(3, 3), Some(pack([1, 2, 3, 255])));
        assert_eq!(img.get(0, 0), src.get(0, 0), "outside the selection stays");
        assert!(apply_cel(&mut s, l, 0, &gradient(4, 4), None).is_err());
    }

    #[test]
    fn cels_convert_in_place_as_one_step() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.add_frame(1);
        for f in 0..2 {
            s.begin("draw");
            let id = s.ensure_cel(l, f, Rect::new(0, 0, 8, 8)).unwrap();
            let g = gradient(8, 8);
            s.edit(id, Rect::new(0, 0, 8, 8)).unwrap().blit(&g, 0, 0);
            s.commit();
        }
        let before = s.history().done().count();
        let mut set = Settings::default();
        set.dither.mode = DitherMode::Bayer4;
        let n = convert_layer(&mut s, l, &set, &Cancel::new()).unwrap();
        assert_eq!(n, 2);
        assert_eq!(s.history().done().count(), before + 1);
        let img = s.cel_image(l, 0).unwrap();
        assert_eq!((img.width(), img.height()), (8, 8));
        assert_ne!(img, &gradient(8, 8), "the palette changed the colors");
        // Cancelled before it starts: nothing changes.
        let c = Cancel::new();
        c.cancel();
        let snap = s.cel_image(l, 1).unwrap().clone();
        assert!(matches!(
            convert_layer(&mut s, l, &set, &c),
            Err(Error::Cancelled)
        ));
        assert_eq!(s.cel_image(l, 1).unwrap(), &snap);
    }
}
