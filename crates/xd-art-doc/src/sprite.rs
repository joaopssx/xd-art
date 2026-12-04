//! The sprite: size, color mode and everything it contains.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::cel::Cel;
use crate::color::{self, ColorMode, Rgba};
use crate::frame::Frame;
use crate::history::History;
use crate::image::Image;
use crate::layer::{Layer, LayerId};
use crate::palette::{Entry, MAX_COLORS, Palette};
use crate::selection::Mask;
use crate::slice::Slice;
use crate::tag::Tag;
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
    pub frames: Vec<Frame>,
    pub cels: BTreeMap<(LayerId, usize), Cel>,
    pub layers: BTreeMap<LayerId, Layer>,
    pub root: Vec<LayerId>,
    pub tags: Vec<Tag>,
    pub slices: Vec<Slice>,
    pub meta: Vec<(String, String)>,
    pub references: Vec<crate::reference::Reference>,
    /// What a background layer is erased to.
    pub background: Rgba,
    /// The frames playback repeats when no tag is chosen.
    pub loop_section: Option<(usize, usize)>,
    /// The sprite's pivot: the pixel a game places it by.
    pub pivot: Option<(i32, i32)>,
    /// Guides to draw against.
    pub guides: crate::guide::Guides,
    /// The work grid.
    pub grid: Option<crate::guide::Grid>,
    /// The perspective guides.
    pub perspective: Option<crate::perspective::Perspective>,
    /// Derived layers and what they come from.
    pub links: Vec<crate::derived::Link>,
}

impl Structure {
    /// Rough heap size, for the history's memory limit.
    pub(crate) fn bytes(&self) -> usize {
        use std::mem::size_of;
        size_of::<Self>()
            + (self.guides.x.len() + self.guides.y.len()) * size_of::<i32>()
            + self.palette.len() * size_of::<Entry>()
            + self.frames.len() * size_of::<Frame>()
            + self.cels.len() * (size_of::<(LayerId, usize)>() + size_of::<Cel>() + 16)
            + self
                .layers
                .values()
                .map(|l| size_of::<Layer>() + l.name.len() + 16)
                .sum::<usize>()
            + self
                .tags
                .iter()
                .map(|t| size_of::<Tag>() + t.name.len())
                .sum::<usize>()
            + self
                .slices
                .iter()
                .map(|s| size_of::<Slice>() + s.name.len() + s.keys.len() * 48)
                .sum::<usize>()
            + self
                .meta
                .iter()
                .map(|(k, v)| k.len() + v.len() + 48)
                .sum::<usize>()
    }
}

/// One drawing: its size, color mode, palette and content.
#[derive(Clone, Debug)]
pub struct Sprite {
    pub(crate) s: Structure,
    /// Shared between copies of the sprite until one of them changes an image.
    pub(crate) images: BTreeMap<ImageId, std::sync::Arc<Image>>,
    next_image: u32,
    pub(crate) next_layer: u32,
    pub(crate) history: History,
    pub(crate) selection: Option<Mask>,
    /// Bumped on every change of `selection`.
    pub(crate) selection_version: u64,
    pub(crate) saved: Vec<(String, Mask)>,
    /// Selections cleared or replaced, oldest first, for reselecting.
    pub(crate) dropped: Vec<crate::selection::Runs>,
    limit: u32,
    kept: Vec<([u8; 4], Vec<u8>)>,
}

impl Sprite {
    /// A copy of the drawing without its undo history and without images only the
    /// history uses: what a backup needs, at the cost of copying the pixels in use.
    #[must_use]
    pub fn snapshot(&self) -> Self {
        let used: std::collections::HashSet<ImageId> =
            self.s.cels.values().map(|c| c.image).collect();
        Self {
            s: self.s.clone(),
            images: self
                .images
                .iter()
                .filter(|(id, _)| used.contains(id))
                .map(|(id, img)| (*id, img.clone()))
                .collect(),
            next_image: self.next_image,
            next_layer: self.next_layer,
            history: self.history.emptied(),
            selection: self.selection.clone(),
            selection_version: self.selection_version,
            saved: self.saved.clone(),
            dropped: Vec::new(),
            limit: self.limit,
            kept: self.kept.clone(),
        }
    }

    /// An empty sprite with one image layer. Sides must be between 1 and [`MAX_SIDE`].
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

    /// An empty sprite with one image layer, "Layer 1", whose sides may go up to
    /// `limit`.
    ///
    /// # Errors
    ///
    /// A side is zero or above `limit`.
    pub fn with_limit(width: u32, height: u32, mode: ColorMode, limit: u32) -> Result<Self> {
        let mut s = Self::bare(width, height, mode, limit)?;
        s.add_layer("Layer 1", None, 0)?;
        s.clear_history();
        Ok(s)
    }

    /// A sprite with no layers at all, for readers that build one from a file.
    ///
    /// # Errors
    ///
    /// A side is zero or above `limit`.
    pub fn bare(width: u32, height: u32, mode: ColorMode, limit: u32) -> Result<Self> {
        check_size(width, height, limit)?;
        Ok(Self {
            s: Structure {
                width,
                height,
                mode,
                palette: Palette::default(),
                frames: vec![Frame::default()],
                cels: BTreeMap::new(),
                layers: BTreeMap::new(),
                root: Vec::new(),
                tags: Vec::new(),
                slices: Vec::new(),
                meta: Vec::new(),
                references: Vec::new(),
                background: [255, 255, 255, 255],
                loop_section: None,
                pivot: None,
                guides: crate::guide::Guides::default(),
                grid: None,
                perspective: None,
                links: Vec::new(),
            },
            images: BTreeMap::new(),
            next_image: 0,
            next_layer: 0,
            history: History::default(),
            selection: None,
            selection_version: 0,
            saved: Vec::new(),
            dropped: Vec::new(),
            limit,
            kept: Vec::new(),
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

    /// The foreground and background colors to go back to: black and white, or in an
    /// indexed sprite the first and last palette colors that are not the transparent
    /// index (black and white when there are none).
    #[must_use]
    pub fn default_colors(&self) -> (Rgba, Rgba) {
        let plain = ([0, 0, 0, 255], [255, 255, 255, 255]);
        if self.s.mode != ColorMode::Indexed {
            return plain;
        }
        let p = &self.s.palette;
        let mut solid = p
            .colors()
            .enumerate()
            .filter(|&(i, _)| p.transparent() != Some(i as u8))
            .map(|(_, c)| c);
        match solid.next() {
            Some(first) => (first, solid.last().unwrap_or(first)),
            None => plain,
        }
    }

    /// Parts of the file this version does not understand (written by a newer one), kept
    /// as they were so saving does not drop them. Not part of the undo history.
    #[must_use]
    pub fn kept(&self) -> &[([u8; 4], Vec<u8>)] {
        &self.kept
    }

    /// Keeps a part of the file this version does not understand; see [`Sprite::kept`].
    pub fn keep(&mut self, kind: [u8; 4], data: Vec<u8>) {
        self.kept.push((kind, data));
    }

    /// Numbers about the sprite, for the properties dialog.
    #[must_use]
    pub fn stats(&self) -> Stats {
        let used: std::collections::BTreeSet<ImageId> =
            self.s.cels.values().map(|c| c.image).collect();
        let mut values = std::collections::HashSet::new();
        let mut bytes = 0;
        let mut seen = Vec::new();
        for id in &used {
            let Some(img) = self.images.get(id) else {
                continue;
            };
            // Images shared between ids count once, like they take memory once.
            if !seen
                .iter()
                .any(|s: &&std::sync::Arc<Image>| std::sync::Arc::ptr_eq(s, img))
            {
                bytes += img.heap_size();
                seen.push(img);
            }
            values.extend(img.pixels());
        }
        // Only values that show nothing are left out: index 0 of a palette without a
        // transparent entry is a color like any other.
        values.retain(|&v| self.rgba(v)[3] != 0);
        let groups = self.s.layers.values().filter(|l| l.is_group()).count();
        Stats {
            frames: self.frame_count(),
            layers: self.s.layers.len() - groups,
            groups,
            cels: self.s.cels.len(),
            images: used.len(),
            pixel_bytes: bytes,
            colors: values.len(),
            duration_ms: self.total_duration(),
            tags: self.s.tags.len(),
            slices: self.s.slices.len(),
        }
    }

    /// The color the background layer is erased to; opaque white unless set.
    #[must_use]
    pub fn background(&self) -> Rgba {
        self.s.background
    }

    /// Sets the color the background layer is erased to.
    pub fn set_background(&mut self, c: Rgba) {
        self.change("background color", |this| this.s.background = c);
    }

    /// The background layer, if the sprite has one.
    #[must_use]
    pub fn background_layer(&self) -> Option<LayerId> {
        self.s.layers.values().find(|l| l.background).map(|l| l.id)
    }

    /// Makes `layer` the background, or with `None` stops having one. Only the bottom
    /// layer of the top level, an image layer, can be the background.
    ///
    /// # Errors
    ///
    /// `layer` is not that layer.
    pub fn set_background_layer(&mut self, layer: Option<LayerId>) -> Result<()> {
        if let Some(l) = layer {
            let bottom = self.s.root.first().copied();
            let image = self.s.layers.get(&l).is_some_and(|x| !x.is_group());
            if bottom != Some(l) || !image {
                return Err(Error::Invalid(
                    "only the bottom image layer can be the background",
                ));
            }
        }
        self.change("background layer", |this| {
            for x in this.s.layers.values_mut() {
                x.background = Some(x.id) == layer;
            }
        });
        Ok(())
    }

    /// Free form `(key, value)` pairs saved with the sprite.
    #[must_use]
    pub fn meta(&self) -> &[(String, String)] {
        &self.s.meta
    }

    /// Sets the value of `key`, adding it if new.
    pub fn set_meta(&mut self, key: &str, value: &str) {
        self.change("set metadata", |this| {
            match this.s.meta.iter_mut().find(|(k, _)| k == key) {
                Some(kv) => value.clone_into(&mut kv.1),
                None => this.s.meta.push((key.to_owned(), value.to_owned())),
            }
        });
    }

    /// The image `id`, if the sprite has it.
    #[must_use]
    pub fn image(&self, id: ImageId) -> Option<&Image> {
        self.images.get(&id).map(|i| &**i)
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

    /// The pixel value for `c` in this sprite's mode: the color itself in RGBA, its
    /// lightness and alpha in gray, the closest palette color when indexed (or the
    /// transparent index for a pixel under [`ALPHA_CUT`]).
    #[must_use]
    pub fn value(&self, c: Rgba) -> u32 {
        from_rgba(self.s.mode, &self.s.palette, c)
    }

    pub(crate) fn add_image(&mut self, image: Image) -> ImageId {
        let id = ImageId(self.next_image);
        self.next_image += 1;
        self.images.insert(id, std::sync::Arc::new(image));
        id
    }

    /// Adds pixels another image already holds, shared until either changes.
    pub(crate) fn add_shared(&mut self, image: std::sync::Arc<Image>) -> ImageId {
        let id = ImageId(self.next_image);
        self.next_image += 1;
        self.images.insert(id, image);
        id
    }

    /// Moves every pixel of every indexed image from index `i` to `map[i]`.
    fn remap(&mut self, map: &[u8]) {
        if self.s.mode != ColorMode::Indexed {
            return;
        }
        let ids: HashSet<ImageId> = self.s.cels.values().map(|c| c.image).collect();
        for id in ids {
            let all = self.images[&id].rect();
            if let Some(img) = self.edit(id, all) {
                for b in img.bytes_mut() {
                    *b = map.get(usize::from(*b)).copied().unwrap_or(*b);
                }
            }
        }
    }

    /// Adds a color before index `at` and returns its index. Indexed pixels keep their
    /// colors.
    ///
    /// # Errors
    ///
    /// The palette is full.
    pub fn palette_insert(&mut self, at: usize, rgba: Rgba) -> Result<u8> {
        self.change("add color", |this| {
            let map = this
                .s
                .palette
                .insert(at, Entry { rgba, name: None })
                .ok_or(Error::Invalid("palette is full"))?;
            this.remap(&map);
            Ok(at.min(this.s.palette.len() - 1) as u8)
        })
    }

    /// Removes a color. Indexed pixels of that color take the closest remaining one.
    ///
    /// # Errors
    ///
    /// No such color, it is the transparent index, or it is the only one.
    pub fn palette_remove(&mut self, i: usize) -> Result<()> {
        self.change("remove color", |this| {
            let map = this
                .s
                .palette
                .remove(i)
                .ok_or(Error::Invalid("palette color to remove"))?;
            this.remap(&map);
            Ok(())
        })
    }

    /// Moves a color to another position. Indexed pixels keep their colors.
    pub fn palette_move(&mut self, from: usize, to: usize) {
        self.change("move color", |this| {
            let map = this.s.palette.move_to(from, to);
            this.remap(&map);
        });
    }

    /// Puts the palette in a new order as one undo step: position `k` takes the color
    /// that was at `order[k]`. With `remap`, indexed pixels follow their colors and the
    /// picture stays the same; without it they keep their numbers and show the color
    /// now there, and the transparent index stays where it was.
    ///
    /// # Errors
    ///
    /// `order` is not a permutation of the palette's indexes.
    pub fn palette_reorder(&mut self, order: &[usize], remap: bool) -> Result<()> {
        self.change("sort palette", |this| {
            let keep = this.s.palette.transparent();
            let map = this
                .s
                .palette
                .reorder(order)
                .ok_or(Error::Invalid("palette order"))?;
            if remap {
                this.remap(&map);
            } else {
                this.s.palette.set_transparent(keep);
            }
            Ok(())
        })
    }

    /// Exchanges two colors. Indexed pixels keep their colors.
    pub fn palette_swap(&mut self, a: usize, b: usize) {
        self.change("swap colors", |this| {
            let map = this.s.palette.swap(a, b);
            this.remap(&map);
        });
    }

    /// Changes a color; in an indexed sprite every pixel using it changes with it.
    pub fn set_palette_color(&mut self, i: usize, rgba: Rgba) {
        self.change("change color", |this| {
            this.s.palette.set(i, rgba);
        });
    }

    /// Names a color.
    pub fn rename_palette_color(&mut self, i: usize, name: &str) {
        self.change("rename color", |this| {
            this.s.palette.rename(i, name);
        });
    }

    /// Sets the transparent index.
    pub fn set_transparent(&mut self, index: Option<u8>) {
        self.change("transparent color", |this| {
            this.s.palette.set_transparent(index);
        });
    }

    /// Replaces the palette as it is: in an indexed sprite every pixel keeps its number,
    /// so it shows the new palette's color at that place (a number past the new
    /// palette's end takes its last color). For swapping in a recolored palette.
    ///
    /// # Errors
    ///
    /// The new palette is empty.
    pub fn set_palette_as_is(&mut self, palette: Palette) -> Result<()> {
        if palette.is_empty() {
            return Err(Error::Invalid("empty palette"));
        }
        self.change("replace palette", |this| {
            let last = (palette.len() - 1).min(255) as u8;
            this.s.palette = palette;
            let map: Vec<u8> = (0..=255u8).map(|i| i.min(last)).collect();
            this.remap(&map);
        });
        Ok(())
    }

    /// Replaces the palette. In an indexed sprite each pixel takes the closest color of
    /// the new palette, and transparent pixels stay transparent when the new palette has
    /// a transparent index.
    ///
    /// # Errors
    ///
    /// The sprite is indexed, has pixels, and the new palette has no opaque color.
    pub fn set_palette(&mut self, palette: Palette) -> Result<()> {
        self.change("replace palette", |this| {
            if this.s.mode == ColorMode::Indexed && !this.s.cels.is_empty() {
                let old = &this.s.palette;
                let map = (0..old.len().max(1))
                    .map(|i| match (old.transparent(), palette.transparent()) {
                        (Some(t), Some(nt)) if usize::from(t) == i => Some(nt),
                        _ => {
                            let c = old.get(i);
                            palette.nearest([c[0], c[1], c[2]])
                        }
                    })
                    .collect::<Option<Vec<u8>>>()
                    .ok_or(Error::Invalid("palette without colors"))?;
                this.remap(&map);
            }
            this.s.palette = palette;
            Ok(())
        })
    }

    /// Converts every image to `mode`. Becoming indexed keeps the palette when the sprite
    /// has one and builds one otherwise, see [`convert`].
    ///
    /// # Errors
    ///
    /// The colors do not fit a palette, see [`convert`].
    pub fn set_mode(&mut self, mode: ColorMode) -> Result<()> {
        self.set_mode_dithered(mode, 0)
    }

    /// Like [`Sprite::set_mode`]; becoming indexed with `dither` above 0 (up to 100)
    /// spreads each color over a 4x4 ordered pattern before taking the closest palette
    /// color, so gradients become even patterns of the palette colors instead of bands.
    /// The pattern is laid in canvas coordinates, so cels side by side line up.
    ///
    /// # Errors
    ///
    /// See [`Sprite::set_mode`].
    pub fn set_mode_dithered(&mut self, mode: ColorMode, dither: u8) -> Result<()> {
        self.change("color mode", |this| {
            if mode == this.s.mode {
                return Ok(());
            }
            let ids: Vec<ImageId> = this
                .s
                .cels
                .values()
                .map(|c| c.image)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let all: Vec<&Image> = ids.iter().map(|id| &*this.images[id]).collect();
            // Where each image sits, from the first cel showing it, for the pattern.
            let at: Vec<(i32, i32)> = ids
                .iter()
                .map(|id| {
                    this.s
                        .cels
                        .values()
                        .find(|c| c.image == *id)
                        .map_or((0, 0), |c| (c.x, c.y))
                })
                .collect();
            let (out, palette) = convert_dithered(&all, &at, &this.s.palette, mode, dither)?;
            // New ids: undo keeps the images in the old mode.
            let new: HashMap<ImageId, ImageId> = ids
                .into_iter()
                .zip(out)
                .map(|(id, img)| (id, this.add_image(img)))
                .collect();
            for c in this.s.cels.values_mut() {
                c.image = new[&c.image];
            }
            this.s.palette = palette;
            this.s.mode = mode;
            Ok(())
        })
    }
}

/// What [`Sprite::stats`] counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames.
    pub frames: usize,
    /// Image layers.
    pub layers: usize,
    /// Groups.
    pub groups: usize,
    /// Cels, linked ones included.
    pub cels: usize,
    /// Distinct images the cels show; fewer than cels when some are linked.
    pub images: usize,
    /// Memory the pixels take, each shared image once.
    pub pixel_bytes: usize,
    /// Different pixel values drawn, the transparent one left out.
    pub colors: usize,
    /// Sum of the frame durations.
    pub duration_ms: u64,
    /// Tags.
    pub tags: usize,
    /// Slices.
    pub slices: usize,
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

/// The pixel value for `c` in `mode`, see [`Sprite::value`].
#[must_use]
pub fn from_rgba(mode: ColorMode, palette: &Palette, c: Rgba) -> u32 {
    match mode {
        ColorMode::Rgba => color::pack(c),
        ColorMode::Gray => color::gray(color::luma([c[0], c[1], c[2]]), c[3]),
        ColorMode::Indexed => {
            let clear = palette.transparent();
            match clear {
                Some(t) if c[3] < ALPHA_CUT => u32::from(t),
                _ => u32::from(palette.nearest([c[0], c[1], c[2]]).or(clear).unwrap_or(0)),
            }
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
    convert_dithered(images, &[], palette, to, 0)
}

/// The 4x4 ordered threshold at `(x, y)`, from 0 to 15, built the usual recursive way:
/// each 2x2 step puts the next quarter of the values on the diagonal opposite the last.
#[must_use]
pub fn bayer4(x: i32, y: i32) -> u8 {
    let b2 = |x: i32, y: i32| -> u8 { [[0, 2], [3, 1]][(y & 1) as usize][(x & 1) as usize] };
    4 * b2(x, y) + b2(x >> 1, y >> 1)
}

/// How far a 0 to 100 `dither` moves a channel at most, either way.
fn spread(dither: u8) -> i32 {
    i32::from(dither.min(100)) * 64 / 100
}

/// [`convert`] with ordered dithering when converting to indexed (`dither` 0 to 100;
/// 0 is none). `at` gives each image's place on the canvas for the pattern; missing
/// places are (0, 0).
///
/// # Errors
///
/// See [`convert`].
pub fn convert_dithered(
    images: &[&Image],
    at: &[(i32, i32)],
    palette: &Palette,
    to: ColorMode,
    dither: u8,
) -> Result<(Vec<Image>, Palette)> {
    let from = images.first().map_or(to, |i| i.mode());
    if from == to {
        return Ok((images.iter().map(|&i| i.clone()).collect(), palette.clone()));
    }
    let rgba = |v: u32| to_rgba(from, palette, v);
    let mut out_palette = palette.clone();
    let map: Box<dyn Fn(Rgba) -> u32> = match to {
        ColorMode::Rgba | ColorMode::Gray => Box::new(move |c: Rgba| from_rgba(to, palette, c)),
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
    let amount = if to == ColorMode::Indexed {
        spread(dither)
    } else {
        0
    };
    let mut out = Vec::with_capacity(images.len());
    for (n, img) in images.iter().enumerate() {
        let (ox, oy) = at.get(n).copied().unwrap_or_default();
        let mut o = Image::new(img.width(), img.height(), to)?;
        for y in 0..img.height() {
            for x in 0..img.width() {
                let mut c = rgba(img.at(x, y));
                if amount > 0 && c[3] >= ALPHA_CUT {
                    // -amount to +amount, the same for the three channels.
                    let t = i32::from(bayer4(x as i32 + ox, y as i32 + oy));
                    let d = (2 * t - 15) * amount / 15;
                    for ch in &mut c[..3] {
                        *ch = (i32::from(*ch) + d).clamp(0, 255) as u8;
                    }
                }
                o.set(x as i32, y as i32, map(c));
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

    #[test]
    fn a_palette_as_is_keeps_pixel_numbers() {
        use crate::image::Rect;
        let mut s = Sprite::new(3, 1, ColorMode::Indexed).unwrap();
        s.set_palette(Palette::new([
            [0, 0, 0, 255],
            [10, 10, 10, 255],
            [20, 20, 20, 255],
        ]))
        .unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 3, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 3, 1)).unwrap();
        for x in 0..3 {
            img.set(x, 0, x as u32);
        }
        s.commit();
        s.set_palette_as_is(Palette::new([[200, 0, 0, 255], [0, 200, 0, 255]]))
            .unwrap();
        let px: Vec<u32> = s.cel_image(l, 0).unwrap().pixels().collect();
        assert_eq!(
            px,
            [0, 1, 1],
            "numbers kept, the one past the end on the last"
        );
        assert_eq!(s.rgba(0), [200, 0, 0, 255]);
        assert!(s.set_palette_as_is(Palette::new([])).is_err());
    }

    /// Random moves, swaps and insertions of palette entries on an indexed sprite: what
    /// is seen never changes, the transparent index follows its entry, and undoing every
    /// step brings back the palette and the pixels exactly.
    #[test]
    fn reordering_the_palette_keeps_the_picture() {
        use crate::image::Rect;
        let mut seed = 0x0bad_cafe_u32;
        let mut next = move |n: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % n
        };
        let mut s = Sprite::new(6, 6, ColorMode::Indexed).unwrap();
        let colors: Vec<crate::color::Rgba> = (0..8u8)
            .map(|i| [i * 30, 200 - i * 20, i * 7, 255])
            .collect();
        s.set_palette(Palette::new(colors.iter().copied())).unwrap();
        s.set_transparent(Some(3));
        let l = s.image_layers()[0];
        s.begin("noise");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 6, 6)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 6, 6)).unwrap();
        for y in 0..6 {
            for x in 0..6 {
                img.set(x, y, next(8));
            }
        }
        s.commit();
        let seen = |s: &Sprite| -> Vec<crate::color::Rgba> {
            s.cel_image(l, 0)
                .unwrap()
                .pixels()
                .map(|v| s.rgba(v))
                .collect()
        };
        let (start_pixels, start_palette) = (seen(&s), s.palette().clone());
        let clear_color = s.palette().get(3);
        let at_start = s.history().done().count();
        for _ in 0..60 {
            let n = s.palette().len() as u32;
            match next(3) {
                0 => s.palette_move(next(n) as usize, next(n) as usize),
                1 => s.palette_swap(next(n) as usize, next(n) as usize),
                _ => {
                    if s.palette_insert(next(n + 1) as usize, [1, 2, 3, 255])
                        .is_err()
                    {
                        continue;
                    }
                }
            }
            assert_eq!(seen(&s), start_pixels, "the picture changed");
            let t = s.palette().transparent().unwrap();
            assert_eq!(
                s.palette().get(usize::from(t)),
                clear_color,
                "the transparent index moved off its color"
            );
        }
        // A move or swap of an entry with itself makes no step, so undo by count.
        while s.history().done().count() > at_start {
            s.undo();
        }
        assert_eq!(*s.palette(), start_palette);
        assert_eq!(seen(&s), start_pixels);
    }

    #[test]
    fn the_ordered_pattern_uses_every_threshold_once() {
        let mut seen = [false; 16];
        for y in 0..4 {
            for x in 0..4 {
                seen[usize::from(bayer4(x, y))] = true;
            }
        }
        assert!(seen.iter().all(|&s| s));
        assert_eq!(
            (bayer4(0, 0), bayer4(1, 1), bayer4(4, 4)),
            (0, 4, 0),
            "repeats every 4"
        );
    }

    #[test]
    fn dithering_turns_a_gray_into_a_pattern_of_two_palette_colors() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s
            .ensure_cel(l, 0, crate::image::Rect::new(0, 0, 8, 8))
            .unwrap();
        s.edit(id, crate::image::Rect::new(0, 0, 8, 8))
            .unwrap()
            .fill(color::pack([128, 128, 128, 255]));
        s.commit();
        let black_white = Palette::new([[0, 0, 0, 255], [255, 255, 255, 255]]);
        let mut plain = s.snapshot();
        plain.set_palette(black_white.clone()).unwrap();
        plain.set_mode(ColorMode::Indexed).unwrap();
        let mut dithered = s.snapshot();
        dithered.set_palette(black_white).unwrap();
        dithered.set_mode_dithered(ColorMode::Indexed, 100).unwrap();
        let count = |sp: &Sprite| {
            let img = sp.cel_image(l, 0).unwrap();
            img.pixels().filter(|&v| v == 1).count()
        };
        let p = count(&plain);
        assert!(p == 0 || p == 64, "without dithering one color: {p}");
        let d = count(&dithered);
        assert!((24..=40).contains(&d), "about half white: {d}");
    }

    #[test]
    fn copies_share_pixels_until_one_changes() {
        use crate::image::Rect;
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 4, 4)).unwrap();
        s.edit(id, Rect::new(0, 0, 4, 4)).unwrap().fill(0xff00_00ff);
        s.commit();
        let copy = s.snapshot();
        let shared =
            |a: &Sprite, b: &Sprite| std::sync::Arc::ptr_eq(&a.images[&id], &b.images[&id]);
        assert!(shared(&s, &copy), "a copy takes no new pixels");
        s.begin("y");
        s.edit(id, Rect::new(1, 1, 1, 1))
            .unwrap()
            .set(1, 1, 0xff00_ff00);
        s.commit();
        assert!(!shared(&s, &copy));
        assert_eq!(
            copy.image(id).unwrap().get(1, 1),
            Some(0xff00_00ff),
            "the copy kept its pixels"
        );
        assert_eq!(s.image(id).unwrap().get(1, 1), Some(0xff00_ff00));
    }

    #[test]
    fn stats_count_what_is_there() {
        use crate::image::Rect;
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.add_group("g", None, 1).unwrap();
        s.add_frame(1);
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 2, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 2, 1)).unwrap();
        img.set(0, 0, 0xff00_00ff);
        img.set(1, 0, 0xff00_ff00);
        s.commit();
        s.link_cel(l, 0, 1).unwrap();
        let st = s.stats();
        assert_eq!((st.frames, st.layers, st.groups), (2, 1, 1));
        assert_eq!((st.cels, st.images, st.colors), (2, 1, 2));
        assert_eq!(st.pixel_bytes, 2 * 4);
        assert_eq!(st.duration_ms, 200);
    }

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

    fn indexed_sprite() -> Sprite {
        let mut s = Sprite::new(3, 1, ColorMode::Indexed).unwrap();
        s.s.palette = Palette::new([[0, 0, 0, 0], [100, 0, 0, 255], [200, 0, 0, 255]]);
        s.s.palette.set_transparent(Some(0));
        let l = s.image_layers()[0];
        let id = s
            .ensure_cel(l, 0, crate::image::Rect::new(0, 0, 3, 1))
            .unwrap();
        for x in 0..3 {
            std::sync::Arc::make_mut(s.images.get_mut(&id).unwrap()).set(x, 0, x as u32);
        }
        s
    }

    fn colors(s: &Sprite) -> Vec<Rgba> {
        let img = s.cel_image(s.image_layers()[0], 0).unwrap();
        img.pixels().map(|v| s.rgba(v)).collect()
    }

    #[test]
    fn palette_edits_keep_pixel_colors() {
        let mut s = indexed_sprite();
        let before = colors(&s);
        s.palette_swap(1, 2);
        s.palette_move(0, 2);
        assert_eq!(s.palette_insert(0, [9, 9, 9, 255]).unwrap(), 0);
        assert_eq!(colors(&s), before);
        s.palette_remove(0).unwrap();
        assert_eq!(colors(&s), before);
        // Removing a used color moves its pixels to the closest one left.
        let i = s.palette().colors().position(|c| c[0] == 100).unwrap();
        s.palette_remove(i).unwrap();
        assert_eq!(colors(&s)[1], [200, 0, 0, 255]);
    }

    #[test]
    fn reordering_the_palette_is_one_step_with_or_without_remap() {
        let mut s = indexed_sprite();
        let before = colors(&s);
        let steps = s.history().done().count();
        s.palette_reorder(&[2, 0, 1], true).unwrap();
        assert_eq!(colors(&s), before);
        assert_eq!(s.palette().transparent(), Some(1), "follows its color");
        assert_eq!(s.history().done().count(), steps + 1);
        s.undo();
        s.palette_reorder(&[0, 2, 1], false).unwrap();
        assert_eq!(colors(&s), [[0; 4], [200, 0, 0, 255], [100, 0, 0, 255]]);
        assert_eq!(s.palette().transparent(), Some(0), "stays at its number");
        assert!(s.palette_reorder(&[0, 0, 1], true).is_err());
        assert!(s.palette_reorder(&[0, 1], true).is_err());
        assert_eq!(s.history().done().count(), steps + 1);
    }

    #[test]
    fn default_colors_skip_the_transparent_index() {
        let mut s = indexed_sprite();
        assert_eq!(s.default_colors(), ([100, 0, 0, 255], [200, 0, 0, 255]));
        s.set_transparent(Some(2));
        assert_eq!(s.default_colors(), ([0; 4], [100, 0, 0, 255]));
        let rgb = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        assert_eq!(rgb.default_colors(), ([0, 0, 0, 255], [255, 255, 255, 255]));
    }

    #[test]
    fn swapping_colors_twice_is_identity_in_rgb_and_indexed_modes() {
        let mut rgb = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        rgb.set_palette(Palette::new([[0; 4], [100, 0, 0, 255], [200, 0, 0, 255]]))
            .unwrap();
        for s in [indexed_sprite(), rgb] {
            let (fg, bg) = s.default_colors();
            let start = (s.value(fg), s.value(bg));
            let mut pair = (fg, bg);
            std::mem::swap(&mut pair.0, &mut pair.1);
            assert_eq!(
                (s.value(pair.0), s.value(pair.1)),
                (start.1, start.0),
                "{:?}: one swap exchanges the pixel values",
                s.mode()
            );
            std::mem::swap(&mut pair.0, &mut pair.1);
            assert_eq!(pair, (fg, bg), "{:?}", s.mode());
            assert_eq!((s.value(pair.0), s.value(pair.1)), start);
        }
        let s = indexed_sprite();
        let (fg, bg) = s.default_colors();
        assert_eq!((s.value(fg), s.value(bg)), (1, 2), "the palette's ends");
    }

    #[test]
    fn a_new_palette_maps_by_closest_color() {
        let mut s = indexed_sprite();
        let mut p = Palette::new([[210, 0, 0, 255], [0, 0, 0, 0], [90, 0, 0, 255]]);
        p.set_transparent(Some(1));
        s.set_palette(p).unwrap();
        assert_eq!(colors(&s), [[0; 4], [90, 0, 0, 255], [210, 0, 0, 255]]);
        assert!(s.set_palette(Palette::default()).is_err());
    }

    #[cfg(feature = "quantize")]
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

    #[cfg(not(feature = "quantize"))]
    #[test]
    fn many_colors_need_the_quantizer() {
        let px: Vec<Rgba> = (0..600u32)
            .map(|i| [(i % 256) as u8, (i / 3) as u8, 7, 255])
            .collect();
        assert!(convert(&[&rgba_image(&px)], &Palette::default(), ColorMode::Indexed).is_err());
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
        let l = s.image_layers()[0];
        let id = s
            .ensure_cel(l, 0, crate::image::Rect::new(0, 0, 4, 1))
            .unwrap();
        s.images
            .insert(id, std::sync::Arc::new(rgba_image(&[[1, 2, 3, 255]; 4])));
        s.set_mode(ColorMode::Indexed).unwrap();
        assert_eq!(s.mode(), ColorMode::Indexed);
        let img = s.cel_image(l, 0).unwrap();
        assert_eq!(img.mode(), ColorMode::Indexed);
        assert_eq!(s.rgba(img.at(0, 0)), [1, 2, 3, 255]);
        s.undo();
        assert_eq!(s.cel_image(l, 0).unwrap().mode(), ColorMode::Rgba);
    }
}
