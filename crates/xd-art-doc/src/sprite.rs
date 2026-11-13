//! The sprite: size, color mode and everything it contains.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::color::{self, ColorMode, Rgba};
use crate::image::Image;
use crate::palette::{MAX_COLORS, Palette};
use crate::{Error, Result};

/// Largest width or height a sprite gets unless the caller sets another limit.
pub const MAX_SIDE: u32 = 8192;

/// Alpha below which a pixel counts as transparent when a sprite becomes indexed.
pub const ALPHA_CUT: u8 = 128;

/// Identifies one image of a sprite. Ids are never reused, so undo can refer to an image
/// that a later change removed from every cel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImageId(pub u32);

/// Everything about a sprite except the pixels themselves. Undo keeps copies of this for
/// structural changes; pixels are kept apart, by id, so those copies stay small.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Structure {
    pub width: u32,
    pub height: u32,
    pub mode: ColorMode,
    pub palette: Palette,
    pub meta: Vec<(String, String)>,
}

/// One drawing: its size, color mode, palette and content.
#[derive(Clone, Debug)]
pub struct Sprite {
    pub(crate) s: Structure,
    pub(crate) images: BTreeMap<ImageId, Image>,
    limit: u32,
}

impl Sprite {
    /// An empty sprite. Sides must be between 1 and [`MAX_SIDE`].
    ///
    /// # Errors
    ///
    /// A side is zero or above the limit.
    ///
    /// ```
    /// use xd_art_doc::color::ColorMode;
    /// use xd_art_doc::sprite::Sprite;
    ///
    /// let s = Sprite::new(32, 32, ColorMode::Rgba)?;
    /// assert_eq!(s.size(), (32, 32));
    /// assert!(Sprite::new(9000, 16, ColorMode::Rgba).is_err());
    /// # Ok::<(), xd_art_doc::Error>(())
    /// ```
    pub fn new(width: u32, height: u32, mode: ColorMode) -> Result<Self> {
        Self::with_limit(width, height, mode, MAX_SIDE)
    }

    /// An empty sprite whose sides may go up to `limit`.
    ///
    /// # Errors
    ///
    /// A side is zero or above `limit`.
    pub fn with_limit(width: u32, height: u32, mode: ColorMode, limit: u32) -> Result<Self> {
        check_size(width, height, limit)?;
        Ok(Self {
            s: Structure {
                width,
                height,
                mode,
                palette: Palette::default(),
                meta: Vec::new(),
            },
            images: BTreeMap::new(),
            limit,
        })
    }

    /// Width and height.
    #[must_use]
    pub fn size(&self) -> (u32, u32) {
        (self.s.width, self.s.height)
    }

    /// The largest side this sprite accepts.
    #[must_use]
    pub fn limit(&self) -> u32 {
        self.limit
    }

    /// The color mode.
    #[must_use]
    pub fn mode(&self) -> ColorMode {
        self.s.mode
    }

    /// The palette.
    #[must_use]
    pub fn palette(&self) -> &Palette {
        &self.s.palette
    }

    /// Free form `(key, value)` pairs saved with the sprite.
    #[must_use]
    pub fn meta(&self) -> &[(String, String)] {
        &self.s.meta
    }

    /// Sets the value of `key`, adding it if new.
    pub fn set_meta(&mut self, key: &str, value: &str) {
        match self.s.meta.iter_mut().find(|(k, _)| k == key) {
            Some(kv) => value.clone_into(&mut kv.1),
            None => self.s.meta.push((key.to_owned(), value.to_owned())),
        }
    }

    /// The image `id`, if the sprite has it.
    #[must_use]
    pub fn image(&self, id: ImageId) -> Option<&Image> {
        self.images.get(&id)
    }

    /// The pixel value that means "nothing here" in this sprite: 0 in RGBA and gray, the
    /// transparent index (or 0 without one) when indexed.
    #[must_use]
    pub fn clear(&self) -> u32 {
        match self.s.mode {
            ColorMode::Indexed => u32::from(self.s.palette.transparent().unwrap_or(0)),
            _ => 0,
        }
    }

    /// The RGBA color of pixel value `v` in this sprite's mode.
    #[must_use]
    pub fn rgba(&self, v: u32) -> Rgba {
        to_rgba(self.s.mode, &self.s.palette, v)
    }

    /// Converts every image to `mode`. Becoming indexed keeps the palette when the sprite
    /// has one and builds one otherwise, see [`convert`].
    ///
    /// # Errors
    ///
    /// The colors do not fit a palette, see [`convert`].
    pub fn set_mode(&mut self, mode: ColorMode) -> Result<()> {
        if mode == self.s.mode {
            return Ok(());
        }
        let ids: Vec<ImageId> = self.images.keys().copied().collect();
        let all: Vec<&Image> = self.images.values().collect();
        let (out, palette) = convert(&all, &self.s.palette, mode)?;
        for (id, img) in ids.into_iter().zip(out) {
            self.images.insert(id, img);
        }
        self.s.palette = palette;
        self.s.mode = mode;
        Ok(())
    }
}

/// Checks a sprite size against `limit`.
///
/// # Errors
///
/// A side is zero or above `limit`.
pub fn check_size(width: u32, height: u32, limit: u32) -> Result<()> {
    if width == 0 || height == 0 || width > limit || height > limit {
        return Err(Error::Size {
            width,
            height,
            limit,
        });
    }
    Ok(())
}

/// The RGBA color of pixel value `v` in `mode`.
#[must_use]
pub fn to_rgba(mode: ColorMode, palette: &Palette, v: u32) -> Rgba {
    match mode {
        ColorMode::Rgba => color::unpack(v),
        ColorMode::Indexed => palette.rgba(v),
        ColorMode::Gray => {
            let (g, a) = color::ungray(v);
            [g, g, g, a]
        }
    }
}

/// Converts `images`, all in one mode and described by `palette`, to `to`, and returns
/// them with the palette to use from then on.
///
/// - To RGBA: indices become their palette colors, grays become equal channels.
/// - To gray: the [`color::luma`] of each color, alpha kept.
/// - To indexed: pixels with alpha under [`ALPHA_CUT`] become the transparent index.
///   With a palette, every other pixel takes its closest color, and a transparent entry
///   is added if one is needed and missing. Without one, the palette is built: exactly
///   the colors used when they fit, else the engine's quantizer picks them (feature
///   `quantize`).
///
/// # Errors
///
/// Becoming indexed needs a transparent entry and the palette is full, or more than 256
/// colors are used and the `quantize` feature is off.
pub fn convert(
    images: &[&Image],
    palette: &Palette,
    to: ColorMode,
) -> Result<(Vec<Image>, Palette)> {
    let from = images.first().map_or(to, |i| i.mode());
    if from == to {
        return Ok((images.iter().map(|&i| i.clone()).collect(), palette.clone()));
    }
    let rgba = |v: u32| to_rgba(from, palette, v);
    let mut out_palette = palette.clone();
    let map: Box<dyn Fn(Rgba) -> u32> = match to {
        ColorMode::Rgba => Box::new(color::pack),
        ColorMode::Gray => Box::new(|c: Rgba| color::gray(color::luma([c[0], c[1], c[2]]), c[3])),
        ColorMode::Indexed => {
            out_palette = indexed_palette(images, palette, &rgba)?;
            let p = out_palette.clone();
            let clear = u32::from(p.transparent().unwrap_or(0));
            let cache = std::cell::RefCell::new(HashMap::new());
            Box::new(move |c: Rgba| {
                if c[3] < ALPHA_CUT {
                    return clear;
                }
                let rgb = [c[0], c[1], c[2]];
                *cache
                    .borrow_mut()
                    .entry(rgb)
                    .or_insert_with(|| u32::from(p.nearest(rgb).unwrap_or(0)))
            })
        }
    };
    let mut out = Vec::with_capacity(images.len());
    for img in images {
        let mut o = Image::new(img.width(), img.height(), to)?;
        for y in 0..img.height() {
            for x in 0..img.width() {
                o.set(x as i32, y as i32, map(rgba(img.at(x, y))));
            }
        }
        out.push(o);
    }
    Ok((out, out_palette))
}

fn indexed_palette(
    images: &[&Image],
    palette: &Palette,
    rgba: &dyn Fn(u32) -> Rgba,
) -> Result<Palette> {
    let mut clear = false;
    let mut used = HashSet::new();
    for img in images {
        for v in img.pixels() {
            let c = rgba(v);
            if c[3] < ALPHA_CUT {
                clear = true;
            } else {
                used.insert([c[0], c[1], c[2]]);
            }
        }
    }
    if !palette.is_empty() {
        let mut p = palette.clone();
        if clear && p.transparent().is_none() {
            let i = p
                .push([0; 4])
                .ok_or(Error::Invalid("full palette has no transparent index"))?;
            p.set_transparent(Some(i));
        }
        return Ok(p);
    }
    let room = MAX_COLORS - usize::from(clear);
    let mut colors: Vec<[u8; 3]> = used.into_iter().collect();
    colors.sort_unstable();
    if colors.len() > room {
        colors = quantize(images, rgba, room)?;
    }
    let mut p = Palette::new(
        clear
            .then_some([0; 4])
            .into_iter()
            .chain(colors.iter().map(|c| [c[0], c[1], c[2], 255])),
    );
    if clear {
        p.set_transparent(Some(0));
    }
    Ok(p)
}

#[cfg(feature = "quantize")]
#[allow(
    clippy::unnecessary_wraps,
    reason = "same signature as without the feature"
)]
fn quantize(images: &[&Image], rgba: &dyn Fn(u32) -> Rgba, count: usize) -> Result<Vec<[u8; 3]>> {
    // k-means cost grows with the pixel count; a quarter million samples spread evenly
    // over the sprite pick the same colors in a fraction of the time.
    const SAMPLES: usize = 1 << 18;
    let total: usize = images
        .iter()
        .map(|i| i.width() as usize * i.height() as usize)
        .sum();
    let step = total.div_ceil(SAMPLES).max(1);
    let px: Vec<[u8; 3]> = images
        .iter()
        .flat_map(|i| i.pixels())
        .step_by(step)
        .map(rgba)
        .filter(|c| c[3] >= ALPHA_CUT)
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    Ok(xd_art_core::quant::kmeans_palette(&px, count, 1, true))
}

#[cfg(not(feature = "quantize"))]
fn quantize(_: &[&Image], _: &dyn Fn(u32) -> Rgba, _: usize) -> Result<Vec<[u8; 3]>> {
    Err(Error::Invalid(
        "more than 256 colors without the quantize feature",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgba_image(px: &[Rgba]) -> Image {
        let mut img = Image::new(px.len() as u32, 1, ColorMode::Rgba).unwrap();
        for (x, c) in px.iter().enumerate() {
            img.set(x as i32, 0, color::pack(*c));
        }
        img
    }

    #[test]
    fn size_limits() {
        assert!(Sprite::new(0, 1, ColorMode::Rgba).is_err());
        assert!(Sprite::new(8192, 8192, ColorMode::Indexed).is_ok());
        assert!(Sprite::new(8193, 1, ColorMode::Indexed).is_err());
        assert!(Sprite::with_limit(100, 100, ColorMode::Gray, 64).is_err());
    }

    #[test]
    fn exact_colors_survive_rgba_to_indexed_and_back() {
        let img = rgba_image(&[
            [255, 0, 0, 255],
            [0, 0, 0, 0],
            [0, 9, 200, 255],
            [255, 0, 0, 255],
        ]);
        let (idx, p) = convert(&[&img], &Palette::default(), ColorMode::Indexed).unwrap();
        assert_eq!(p.transparent(), Some(0));
        assert_eq!(p.len(), 3);
        let (back, _) = convert(&[&idx[0]], &p, ColorMode::Rgba).unwrap();
        assert_eq!(back[0], img);
    }

    #[test]
    fn an_existing_palette_is_kept_and_gets_a_transparent_entry() {
        let img = rgba_image(&[[250, 10, 10, 255], [0, 0, 0, 10]]);
        let p = Palette::new([[0, 0, 0, 255], [255, 0, 0, 255]]);
        let (idx, p2) = convert(&[&img], &p, ColorMode::Indexed).unwrap();
        assert_eq!(p2.len(), 3);
        assert_eq!(p2.transparent(), Some(2));
        assert_eq!(idx[0].pixels().collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn many_colors_are_quantized() {
        let px: Vec<Rgba> = (0..600u32)
            .map(|i| [(i % 256) as u8, (i / 3) as u8, 7, 255])
            .collect();
        let img = rgba_image(&px);
        let (idx, p) = convert(&[&img], &Palette::default(), ColorMode::Indexed).unwrap();
        assert!(p.len() <= MAX_COLORS);
        assert!(idx[0].pixels().all(|v| (v as usize) < p.len()));
    }

    #[test]
    fn gray_keeps_alpha() {
        let img = rgba_image(&[[255, 255, 255, 40]]);
        let (g, _) = convert(&[&img], &Palette::default(), ColorMode::Gray).unwrap();
        assert_eq!(g[0].at(0, 0), color::gray(255, 40));
    }

    #[test]
    fn set_mode_converts_stored_images() {
        let mut s = Sprite::new(4, 1, ColorMode::Rgba).unwrap();
        let id = ImageId(0);
        s.images.insert(id, rgba_image(&[[1, 2, 3, 255]; 4]));
        s.set_mode(ColorMode::Indexed).unwrap();
        assert_eq!(s.mode(), ColorMode::Indexed);
        assert_eq!(s.image(id).unwrap().mode(), ColorMode::Indexed);
        assert_eq!(s.rgba(s.image(id).unwrap().at(0, 0)), [1, 2, 3, 255]);
    }
}
