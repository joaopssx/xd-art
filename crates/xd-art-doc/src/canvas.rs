//! Whole-sprite operations: resizing the canvas, cropping, trimming, flipping, rotating.
//!
//! Each one is a single undo step. Cel images are replaced by new ones (see
//! [`crate::history`] for why), and cels, slices and the selection move with the
//! pixels. Scaling the sprite needs the pixel art scalers and lives in `xd-art-paint`.

use std::collections::HashMap;

use crate::cel::Cel;
use crate::image::{Image, Rect};
use crate::layer::LayerId;
use crate::selection::Mask;
use crate::sprite::{ImageId, Sprite, check_size};
use crate::{Error, Result};

/// Which part of the old canvas stays in place when its size changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Anchor {
    /// Top left corner.
    TopLeft,
    /// Middle of the top edge.
    Top,
    /// Top right corner.
    TopRight,
    /// Middle of the left edge.
    Left,
    /// The center.
    #[default]
    Center,
    /// Middle of the right edge.
    Right,
    /// Bottom left corner.
    BottomLeft,
    /// Middle of the bottom edge.
    Bottom,
    /// Bottom right corner.
    BottomRight,
}

impl Anchor {
    /// The pixel of a `w` by `h` sprite this anchor names, as a pivot: 0, the middle
    /// (`w / 2`) or the last pixel across, and the same down.
    #[must_use]
    pub fn pivot(self, w: u32, h: u32) -> (i32, i32) {
        let (ax, ay) = self.parts();
        let pick = |a: i64, n: u32| match a {
            0 => 0,
            1 => (n / 2) as i32,
            _ => n.saturating_sub(1) as i32,
        };
        (pick(ax, w), pick(ay, h))
    }

    /// Every anchor, in reading order.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// Where a canvas of `from` pixels lands inside one of `to` pixels when resized
    /// around this anchor: the new position of its top left corner.
    #[must_use]
    pub fn offset(self, from: (u32, u32), to: (u32, u32)) -> (i32, i32) {
        let (ax, ay) = self.parts();
        (
            ((i64::from(to.0) - i64::from(from.0)) * ax / 2) as i32,
            ((i64::from(to.1) - i64::from(from.1)) * ay / 2) as i32,
        )
    }

    /// Horizontal and vertical position: 0 start, 1 middle, 2 end.
    fn parts(self) -> (i64, i64) {
        match self {
            Self::TopLeft => (0, 0),
            Self::Top => (1, 0),
            Self::TopRight => (2, 0),
            Self::Left => (0, 1),
            Self::Center => (1, 1),
            Self::Right => (2, 1),
            Self::BottomLeft => (0, 2),
            Self::Bottom => (1, 2),
            Self::BottomRight => (2, 2),
        }
    }
}

/// `t` applied to every image, the work shared among the processor's cores.
fn turn_all(images: &[std::sync::Arc<Image>], t: Turn) -> Vec<Image> {
    map_all(images, &|i| t.image(i))
}

/// `f` applied to every image, in order, the work shared among the processor's cores
/// with scoped threads; one thread for a single image.
fn map_all<R: Send>(images: &[std::sync::Arc<Image>], f: &(dyn Fn(&Image) -> R + Sync)) -> Vec<R> {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .min(images.len());
    if threads <= 1 {
        return images.iter().map(|i| f(i)).collect();
    }
    let chunk = images.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let parts: Vec<_> = images
            .chunks(chunk)
            .map(|part| scope.spawn(move || part.iter().map(|i| f(i)).collect::<Vec<_>>()))
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// How pixels move in a flip or quarter turn of the whole canvas.
#[derive(Clone, Copy)]
enum Turn {
    Flip(bool),
    Quarters(u8),
}

impl Turn {
    /// Where the rectangle `r` of a `w` by `h` canvas ends up.
    fn rect(self, r: Rect, w: u32, h: u32) -> Rect {
        let (w, h) = (w as i32, h as i32);
        match self {
            Self::Flip(true) => Rect::new(w - r.right(), r.y, r.w, r.h),
            Self::Flip(false) => Rect::new(r.x, h - r.bottom(), r.w, r.h),
            Self::Quarters(1) => Rect::new(h - r.bottom(), r.x, r.h, r.w),
            Self::Quarters(2) => Rect::new(w - r.right(), h - r.bottom(), r.w, r.h),
            Self::Quarters(3) => Rect::new(r.y, w - r.right(), r.h, r.w),
            Self::Quarters(_) => r,
        }
    }

    fn image(self, img: &Image) -> Image {
        match self {
            Self::Flip(h) => img.flipped(h),
            Self::Quarters(q) => img.rotated(q),
        }
    }

    fn swaps(self) -> bool {
        matches!(self, Self::Quarters(1 | 3))
    }
}

impl Sprite {
    /// Changes the canvas size, keeping the part of the drawing at `anchor` in place.
    /// Pixels that end up outside are cut off.
    ///
    /// # Errors
    ///
    /// The new size is zero or above the sprite's limit.
    pub fn resize_canvas(&mut self, width: u32, height: u32, anchor: Anchor) -> Result<()> {
        let (dx, dy) = anchor.offset((self.s.width, self.s.height), (width, height));
        self.crop(Rect::new(-dx, -dy, width, height))
    }

    /// Makes `r` (in current canvas coordinates, possibly reaching outside it) the new
    /// canvas.
    ///
    /// # Errors
    ///
    /// The size of `r` is zero or above the sprite's limit.
    pub fn crop(&mut self, r: Rect) -> Result<()> {
        check_size(r.w, r.h, self.limit())?;
        self.change("canvas size", |this| {
            let canvas = Rect::new(0, 0, r.w, r.h);
            let mut made: HashMap<(ImageId, i32, i32), Option<(ImageId, Rect)>> = HashMap::new();
            let cels: Vec<_> = this.s.cels.iter().map(|(k, c)| (*k, *c)).collect();
            for (key, cel) in cels {
                let entry = if let Some(&e) = made.get(&(cel.image, cel.x, cel.y)) {
                    e
                } else {
                    let img = &this.images[&cel.image];
                    let moved = cel.rect(img).shift(-r.x, -r.y);
                    let keep = moved.intersect(canvas);
                    let e = if keep.is_empty() {
                        None
                    } else {
                        let part = img.crop(keep.shift(-moved.x, -moved.y))?;
                        Some((this.add_image(part), keep))
                    };
                    made.insert((cel.image, cel.x, cel.y), e);
                    e
                };
                match entry {
                    Some((id, at)) => {
                        let c = this.s.cels.get_mut(&key).ok_or(Error::Invalid("cel"))?;
                        (c.image, c.x, c.y) = (id, at.x, at.y);
                    }
                    None => {
                        this.s.cels.remove(&key);
                    }
                }
            }
            for k in this.s.slices.iter_mut().flat_map(|s| &mut s.keys) {
                k.bounds = k.bounds.shift(-r.x, -r.y);
            }
            this.map_pivots(|(x, y)| (x - r.x, y - r.y));
            (this.s.width, this.s.height) = (r.w, r.h);
            let shift = |m: &Mask| {
                let mut out = Mask::new(r.w, r.h);
                for y in 0..r.h as i32 {
                    for x in 0..r.w as i32 {
                        out.set(x, y, m.get(x + r.x, y + r.y));
                    }
                }
                out
            };
            this.selection = this.selection.as_ref().map(shift).filter(|m| !m.is_empty());
            this.selection_version += 1;
            this.saved = this
                .saved
                .iter()
                .map(|(n, m)| (n.clone(), shift(m)))
                .collect();
            Ok(())
        })
    }

    /// Crops the canvas to the selection's bounds.
    ///
    /// # Errors
    ///
    /// Nothing is selected.
    pub fn crop_to_selection(&mut self) -> Result<()> {
        let r = self
            .selection()
            .and_then(Mask::bounds)
            .ok_or(Error::Invalid("empty selection"))?;
        self.crop(r)
    }

    /// A new sprite of what the selection holds, on every frame: the canvas is the
    /// selection's bounds, pixels outside the selection are cleared, and the frames,
    /// their durations, the layers, the tags, the palette and the slices that still
    /// touch it come along. The new sprite has no selection and no history; this one
    /// is not changed.
    ///
    /// # Errors
    ///
    /// No selection, or an empty one.
    pub fn from_selection(&self) -> Result<Self> {
        let mask = self
            .selection()
            .cloned()
            .ok_or(Error::Invalid("empty selection"))?;
        let r = mask.bounds().ok_or(Error::Invalid("empty selection"))?;
        let mut s = self.snapshot();
        let clear = s.clear();
        let keys: Vec<_> = s.s.cels.keys().copied().collect();
        for key in keys {
            let cel = s.s.cels[&key];
            let Some(img) = s.images.get(&cel.image) else {
                continue;
            };
            let rect = cel.rect(img);
            let outside = (rect.y..rect.bottom())
                .flat_map(|y| (rect.x..rect.right()).map(move |x| (x, y)))
                .any(|(x, y)| !mask.contains(x, y));
            if !outside {
                continue;
            }
            // Linked cels may share the image: give this cel its own cleared copy.
            let mut copy = (**img).clone();
            for y in rect.y..rect.bottom() {
                for x in rect.x..rect.right() {
                    if !mask.contains(x, y) {
                        copy.set(x - cel.x, y - cel.y, clear);
                    }
                }
            }
            let id = s.add_image(copy);
            if let Some(c) = s.s.cels.get_mut(&key) {
                c.image = id;
            }
        }
        s.crop(r)?;
        s.deselect();
        s.clear_history();
        Ok(s)
    }

    /// Crops away the empty border around everything drawn, in every frame. Returns
    /// whether anything was cut.
    ///
    /// # Errors
    ///
    /// Only from cropping, which cannot fail for a smaller rectangle.
    pub fn trim(&mut self) -> Result<bool> {
        self.trim_with_margin(0)
    }

    /// Like [`Sprite::trim`], keeping `margin` empty pixels around the drawing (as far
    /// as the canvas reaches).
    ///
    /// # Errors
    ///
    /// See [`Sprite::trim`].
    pub fn trim_with_margin(&mut self, margin: u32) -> Result<bool> {
        let clear = self.clear();
        let canvas = Rect::new(0, 0, self.s.width, self.s.height);
        let used = self
            .s
            .cels
            .values()
            .filter_map(|c| {
                let img = &self.images[&c.image];
                img.content(clear).map(|r| r.shift(c.x, c.y))
            })
            .fold(Rect::default(), Rect::union)
            .intersect(canvas);
        if used.is_empty() {
            return Ok(false);
        }
        let m = margin.min(i32::MAX as u32 / 4) as i32;
        let used = Rect::new(
            used.x - m,
            used.y - m,
            used.w + 2 * m as u32,
            used.h + 2 * m as u32,
        )
        .intersect(canvas);
        if used == canvas {
            return Ok(false);
        }
        self.crop(used)?;
        Ok(true)
    }

    /// Shrinks every cel's image to what is drawn in it, without changing the canvas or
    /// how anything looks, as one undo step; cels with nothing drawn go. Linked cels
    /// stay linked. Returns how many images got smaller or went.
    pub fn trim_cels(&mut self) -> usize {
        let clear = self.clear();
        let mut changed = 0;
        self.change("trim cels", |this| {
            let ids: Vec<ImageId> = this
                .s
                .cels
                .values()
                .map(|c| c.image)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            for id in ids {
                let img = this.images[&id].clone();
                let content = img.content(clear);
                if content == Some(img.rect()) {
                    continue;
                }
                changed += 1;
                let keys: Vec<_> = this
                    .s
                    .cels
                    .iter()
                    .filter(|(_, c)| c.image == id)
                    .map(|(k, _)| *k)
                    .collect();
                let Some(r) = content else {
                    for k in keys {
                        this.s.cels.remove(&k);
                    }
                    continue;
                };
                let Ok(small) = img.crop(r) else { continue };
                let new = this.add_image(small);
                for k in keys {
                    if let Some(c) = this.s.cels.get_mut(&k) {
                        (c.image, c.x, c.y) = (new, c.x + r.x, c.y + r.y);
                    }
                }
            }
        });
        changed
    }

    /// Remakes the whole sprite at a new size as one undo step: every cel image goes
    /// through `image` (linked cels stay linked) and every position, cel or slice
    /// corner, through `point`. The selection is dropped. This is how the drawing crate
    /// scales a sprite with its own resamplers.
    ///
    /// # Errors
    ///
    /// The new size is zero or above the limit, or `image` fails.
    pub fn remake(
        &mut self,
        width: u32,
        height: u32,
        label: &str,
        image: &(dyn Fn(&Image) -> Result<Image> + Sync),
        point: &dyn Fn(i32, i32) -> (i32, i32),
    ) -> Result<()> {
        check_size(width, height, self.limit())?;
        self.change(label, |this| {
            // Each distinct image once, on several threads (linked cels stay linked).
            let ids: Vec<ImageId> = this
                .s
                .cels
                .values()
                .map(|c| c.image)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let sources: Vec<std::sync::Arc<Image>> =
                ids.iter().map(|id| this.images[id].clone()).collect();
            let remade = map_all(&sources, image);
            let mut made: HashMap<ImageId, ImageId> = HashMap::new();
            for (&old, new) in ids.iter().zip(remade) {
                made.insert(old, this.add_image(new?));
            }
            let keys: Vec<_> = this.s.cels.keys().copied().collect();
            for key in keys {
                let cel = this.s.cels[&key];
                let (x, y) = point(cel.x, cel.y);
                if let Some(c) = this.s.cels.get_mut(&key) {
                    (c.image, c.x, c.y) = (made[&cel.image], x, y);
                }
            }
            let map_rect = |r: Rect| {
                let a = point(r.x, r.y);
                let b = point(r.right(), r.bottom());
                Rect::new(
                    a.0,
                    a.1,
                    (b.0 - a.0).max(1) as u32,
                    (b.1 - a.1).max(1) as u32,
                )
            };
            this.map_pivots(|(x, y)| {
                let r = map_rect(Rect::new(x, y, 1, 1));
                (r.x, r.y)
            });
            for k in this.s.slices.iter_mut().flat_map(|s| &mut s.keys) {
                let origin = point(0, 0);
                k.bounds = map_rect(k.bounds);
                k.center = k.center.map(|c| map_rect(c).shift(-origin.0, -origin.1));
                k.pivot = k.pivot.map(|(x, y)| {
                    let p = point(x, y);
                    (p.0 - origin.0, p.1 - origin.1)
                });
            }
            (this.s.width, this.s.height) = (width, height);
            this.selection = None;
            this.selection_version += 1;
            this.saved.clear();
            Ok(())
        })
    }

    /// Moves the pixels of the cels of `layers` on `frames` by `(dx, dy)`, as one undo
    /// step. Without `wrap` the cels just move, keeping every pixel even past the edge.
    /// With `wrap` the canvas behaves like a tile: what leaves one edge comes back at the
    /// other. Pixels of a cel that were already outside the canvas are dropped then, since
    /// a tile has nothing outside it. Linked cels get their own pixels.
    ///
    /// # Errors
    ///
    /// A layer that is not an image layer, or a frame past the end.
    pub fn shift_pixels(
        &mut self,
        layers: &[LayerId],
        frames: &[usize],
        dx: i32,
        dy: i32,
        wrap: bool,
    ) -> Result<()> {
        for &l in layers {
            for &f in frames {
                self.check_target((l, f))?;
            }
        }
        self.change("shift", |this| {
            let (w, h) = (this.s.width, this.s.height);
            for &l in layers {
                for &f in frames {
                    let Some(cel) = this.s.cels.get(&(l, f)).copied() else {
                        continue;
                    };
                    if !wrap {
                        if let Some(c) = this.s.cels.get_mut(&(l, f)) {
                            c.x += dx;
                            c.y += dy;
                        }
                        continue;
                    }
                    let src = &this.images[&cel.image];
                    let mut out = Image::new(w, h, this.s.mode)?;
                    let area = cel.rect(src).intersect(Rect::new(0, 0, w, h));
                    for y in area.y..area.y + area.h as i32 {
                        for x in area.x..area.x + area.w as i32 {
                            let v = src.at((x - cel.x) as u32, (y - cel.y) as u32);
                            let nx = (x + dx).rem_euclid(w as i32);
                            let ny = (y + dy).rem_euclid(h as i32);
                            out.set(nx, ny, v);
                        }
                    }
                    let id = this.add_image(out);
                    this.s.cels.insert(
                        (l, f),
                        Cel {
                            image: id,
                            x: 0,
                            y: 0,
                            ..cel
                        },
                    );
                }
            }
            Ok(())
        })
    }

    /// Mirrors the whole sprite, left to right when `horizontal`, else top to bottom.
    pub fn flip(&mut self, horizontal: bool) {
        self.turn(Turn::Flip(horizontal), "flip");
    }

    /// Turns the whole sprite clockwise by `quarters` quarter turns.
    pub fn rotate(&mut self, quarters: u8) {
        if !quarters.is_multiple_of(4) {
            self.turn(Turn::Quarters(quarters % 4), "rotate");
        }
    }

    fn turn(&mut self, t: Turn, label: &str) {
        self.change(label, |this| {
            let (w, h) = (this.s.width, this.s.height);
            // Each distinct image is turned once, on its own thread when there are
            // several: the images do not depend on each other.
            let ids: Vec<ImageId> = this
                .s
                .cels
                .values()
                .map(|c| c.image)
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect();
            let sources: Vec<std::sync::Arc<Image>> =
                ids.iter().map(|id| this.images[id].clone()).collect();
            let turned = turn_all(&sources, t);
            let made: HashMap<ImageId, ImageId> = ids
                .iter()
                .zip(turned)
                .map(|(&old, img)| (old, this.add_image(img)))
                .collect();
            let cels: Vec<_> = this.s.cels.keys().copied().collect();
            for key in cels {
                let cel = this.s.cels[&key];
                let to = t.rect(cel.rect(&this.images[&cel.image]), w, h);
                if let Some(c) = this.s.cels.get_mut(&key) {
                    (c.image, c.x, c.y) = (made[&cel.image], to.x, to.y);
                }
            }
            this.map_pivots(|(x, y)| {
                let r = t.rect(Rect::new(x, y, 1, 1), w, h);
                (r.x, r.y)
            });
            for k in this.s.slices.iter_mut().flat_map(|s| &mut s.keys) {
                let (bw, bh) = (k.bounds.w, k.bounds.h);
                k.bounds = t.rect(k.bounds, w, h);
                k.center = k.center.map(|c| t.rect(c, bw, bh));
                k.pivot = k.pivot.map(|(x, y)| {
                    let p = t.rect(Rect::new(x, y, 1, 1), bw, bh);
                    (p.x, p.y)
                });
            }
            if t.swaps() {
                (this.s.width, this.s.height) = (h, w);
            }
            let (nw, nh) = (this.s.width, this.s.height);
            let turn_mask = |m: &Mask| {
                let mut out = Mask::new(nw, nh);
                for y in 0..h as i32 {
                    for x in 0..w as i32 {
                        let p = t.rect(Rect::new(x, y, 1, 1), w, h);
                        out.set(p.x, p.y, m.get(x, y));
                    }
                }
                out
            };
            this.selection = this.selection.as_ref().map(turn_mask);
            this.selection_version += 1;
            this.saved = this
                .saved
                .iter()
                .map(|(n, m)| (n.clone(), turn_mask(m)))
                .collect();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;
    use crate::selection::Op;
    use crate::slice::Key;

    /// A 4x3 indexed sprite with one cel at (1, 1) holding 1 2 / 3 4.
    fn sprite() -> Sprite {
        let mut s = Sprite::new(4, 3, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        let id = s.ensure_cel(l, 0, Rect::new(1, 1, 2, 2)).unwrap();
        let img = std::sync::Arc::make_mut(s.images.get_mut(&id).unwrap());
        for (i, v) in [1, 2, 3, 4].into_iter().enumerate() {
            img.set(i as i32 % 2, i as i32 / 2, v);
        }
        s.clear_history();
        s
    }

    /// The whole canvas as text, one digit per pixel.
    fn canvas(s: &Sprite) -> Vec<String> {
        let (w, h) = s.size();
        let l = s.image_layers()[0];
        (0..h as i32)
            .map(|y| {
                (0..w as i32)
                    .map(|x| {
                        let v = s
                            .cel(l, 0)
                            .and_then(|c| s.cel_image(l, 0).unwrap().get(x - c.x, y - c.y));
                        char::from_digit(v.unwrap_or(0), 10).unwrap()
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn resize_keeps_the_anchor() {
        let mut s = sprite();
        s.resize_canvas(6, 3, Anchor::Right).unwrap();
        assert_eq!(canvas(&s), ["000000", "000120", "000340"]);
        s.undo();
        s.resize_canvas(2, 2, Anchor::TopLeft).unwrap();
        assert_eq!(canvas(&s), ["00", "01"]);
        s.undo();
        assert_eq!(canvas(&s), ["0000", "0120", "0340"]);
        assert!(s.resize_canvas(0, 3, Anchor::Center).is_err());
    }

    /// For every anchor and many sizes: growing then shrinking back, or shrinking then
    /// growing back past what was cut, gives the same canvas; and the anchored side keeps
    /// its pixels.
    #[test]
    fn resizing_and_back_is_the_same_for_every_anchor() {
        let start = canvas(&sprite());
        for a in Anchor::ALL {
            for (w, h) in [(5, 3), (7, 6), (9, 4), (4, 8), (12, 11)] {
                let mut s = sprite();
                s.resize_canvas(w, h, a).unwrap();
                let (dx, dy) = a.offset((4, 3), (w, h));
                assert_eq!(s.size(), (w, h));
                let l = s.image_layers()[0];
                let c = s.cel(l, 0).unwrap();
                assert_eq!((c.x, c.y), (1 + dx, 1 + dy), "{a:?} {w}x{h}");
                s.resize_canvas(4, 3, a).unwrap();
                assert_eq!(canvas(&s), start, "{a:?} grown to {w}x{h} and back");
            }
        }
        // Shrinking to the top left corner keeps the top left pixels.
        let mut s = sprite();
        s.resize_canvas(2, 2, Anchor::TopLeft).unwrap();
        assert_eq!(canvas(&s), ["00", "01"]);
        s.undo();
        s.resize_canvas(2, 2, Anchor::BottomRight).unwrap();
        assert_eq!(canvas(&s), ["20", "40"]);
        assert_eq!(Anchor::Center.offset((4, 3), (7, 6)), (1, 1));
    }

    #[test]
    fn trims_keep_what_is_seen() {
        // The sprite's cel is 2x2 at (1, 1) with nothing empty in it; give it room.
        let mut s = sprite();
        let l = s.image_layers()[0];
        s.ensure_cel(l, 0, Rect::new(0, 0, 4, 3)).unwrap();
        s.clear_history();
        let seen = canvas(&s);
        assert_eq!(s.cel_image(l, 0).unwrap().width(), 4, "the cel grew");
        assert_eq!(s.trim_cels(), 1);
        assert_eq!(canvas(&s), seen, "trimming cels changes nothing seen");
        let c = *s.cel(l, 0).unwrap();
        assert_eq!((c.x, c.y, s.cel_image(l, 0).unwrap().width()), (1, 1, 2));
        assert_eq!(s.trim_cels(), 0, "nothing more to trim");
        s.undo();
        assert_eq!(s.cel_image(l, 0).unwrap().width(), 4, "one undo step");
        // A margin keeps empty pixels around, as far as the canvas goes.
        let mut s = sprite();
        assert!(
            !s.trim_with_margin(1).unwrap(),
            "a margin of 1 is the whole canvas here"
        );
        let mut big = sprite();
        big.resize_canvas(10, 9, Anchor::Center).unwrap();
        assert!(big.trim_with_margin(2).unwrap());
        assert_eq!(big.size(), (6, 6));
        s.trim().unwrap();
        assert_eq!(canvas(&s), ["12", "34"]);
        // An empty cel goes.
        let mut e = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        let l = e.image_layers()[0];
        e.ensure_cel(l, 0, Rect::new(0, 0, 2, 2)).unwrap();
        assert_eq!(e.trim_cels(), 1);
        assert!(e.cel(l, 0).is_none());
    }

    #[test]
    fn trimming_at_the_edges_of_what_can_happen() {
        use crate::color::pack;
        // Nothing drawn: nothing to keep, so nothing is cut.
        let mut empty = Sprite::new(5, 4, ColorMode::Rgba).unwrap();
        assert!(!empty.trim().unwrap());
        assert_eq!(empty.size(), (5, 4));
        // Every pixel drawn: nothing to cut.
        let mut full = Sprite::new(3, 2, ColorMode::Rgba).unwrap();
        let l = full.image_layers()[0];
        let all = Rect::new(0, 0, 3, 2);
        let id = full.ensure_cel(l, 0, all).unwrap();
        full.edit(id, all).unwrap().fill(pack([1, 2, 3, 255]));
        assert!(!full.trim().unwrap());
        assert_eq!(full.size(), (3, 2));
        assert_eq!(full.trim_cels(), 0);
        // Content in two frames: the trim keeps both, and every pixel keeps its place
        // relative to the others.
        let mut s = Sprite::new(10, 10, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.add_frame(1);
        for (f, (x, y)) in [(0usize, (2, 3)), (1, (6, 7))] {
            let r = Rect::new(x, y, 1, 1);
            let id = s.ensure_cel(l, f, r).unwrap();
            s.edit(id, Rect::new(0, 0, 1, 1))
                .unwrap()
                .set(0, 0, pack([200, 0, 0, 255]));
        }
        assert!(s.trim().unwrap());
        assert_eq!(s.size(), (5, 5));
        let at = |s: &Sprite, f: usize| {
            let c = *s.cel(l, f).unwrap();
            (c.x, c.y)
        };
        assert_eq!((at(&s, 0), at(&s, 1)), ((0, 0), (4, 4)));
    }

    #[test]
    fn crop_and_trim() {
        let mut s = sprite();
        s.select(&Mask::rect(4, 3, Rect::new(2, 0, 2, 3)), Op::Replace)
            .unwrap();
        s.crop_to_selection().unwrap();
        assert_eq!(canvas(&s), ["00", "20", "40"]);
        assert_eq!(s.selection().unwrap().count(), 6);
        assert!(s.trim().unwrap());
        assert_eq!(canvas(&s), ["2", "4"]);
        assert!(!s.trim().unwrap());
    }

    #[test]
    fn remake_scales_everything() {
        let mut s = sprite();
        s.remake(
            8,
            6,
            "scale",
            &|img| {
                let mut out = Image::new(img.width() * 2, img.height() * 2, img.mode())?;
                for y in 0..out.height() {
                    for x in 0..out.width() {
                        out.set(x as i32, y as i32, img.at(x / 2, y / 2));
                    }
                }
                Ok(out)
            },
            &|x, y| (x * 2, y * 2),
        )
        .unwrap();
        assert_eq!(canvas(&s)[2], "00112200");
        assert!(
            s.remake(9000, 1, "x", &|i| Ok(i.clone()), &|x, y| (x, y))
                .is_err()
        );
        s.undo();
        assert_eq!(canvas(&s), ["0000", "0120", "0340"]);
    }

    #[test]
    fn a_new_sprite_from_the_selection_keeps_frames_and_tags() {
        use crate::tag::{Direction, Tag};
        let mut s = sprite();
        let l = s.image_layers()[0];
        s.add_frame(1);
        s.copy_cel((l, 0), (l, 1)).unwrap();
        s.set_duration(1..=1, 250).unwrap();
        s.add_tag(Tag {
            name: "t".into(),
            from: 0,
            to: 1,
            color: [0; 3],
            direction: Direction::Forward,
            repeat: 0,
        })
        .unwrap();
        // An L of three pixels: (1,1), (2,1) and (1,2); (2,2) is left out.
        let mut m = Mask::new(4, 3);
        for (x, y) in [(1, 1), (2, 1), (1, 2)] {
            m.set(x, y, 255);
        }
        s.select(&m, Op::Replace).unwrap();
        let before = canvas(&s);
        let n = s.from_selection().unwrap();
        assert_eq!(n.size(), (2, 2));
        assert_eq!(n.frame_count(), 2);
        assert_eq!(n.frames()[1].duration, 250);
        assert_eq!(n.tags().len(), 1);
        assert!(n.selection().is_none() && n.history().done().count() == 0);
        assert_eq!(
            canvas(&n),
            ["12", "30"],
            "the corner outside the selection is clear"
        );
        let cel1 = n.cel(l, 1).unwrap();
        assert_eq!(
            n.cel_image(l, 1).unwrap().get(0 - cel1.x, 1 - cel1.y),
            Some(3)
        );
        assert_eq!(canvas(&s), before, "the source is unchanged");
        s.deselect();
        assert!(s.from_selection().is_err());
    }

    #[test]
    fn shifting_moves_or_wraps() {
        let mut s = sprite();
        let l = s.image_layers()[0];
        s.shift_pixels(&[l], &[0], 2, 0, false).unwrap();
        assert_eq!(
            canvas(&s),
            ["0000", "0001", "0003"],
            "moved, the rest past the edge"
        );
        s.undo();
        s.shift_pixels(&[l], &[0], 2, 0, true).unwrap();
        assert_eq!(canvas(&s), ["0000", "2001", "4003"], "wrapped around");
        s.shift_pixels(&[l], &[0], 0, 1, true).unwrap();
        assert_eq!(canvas(&s), ["4003", "0000", "2001"]);
        assert_eq!(s.history().done().count(), 2, "one step each");
        assert!(s.shift_pixels(&[l], &[3], 1, 0, true).is_err());
    }

    /// Doing a transform and its opposite, or a transform enough times, gives back the
    /// same pixels: for every shift on a 4x3 canvas, both turns and flips.
    #[test]
    fn identities_hold() {
        let start = canvas(&sprite());
        let l = sprite().image_layers()[0];
        for dx in -5..=5 {
            for dy in -4..=4 {
                let mut s = sprite();
                s.shift_pixels(&[l], &[0], dx, dy, true).unwrap();
                s.shift_pixels(&[l], &[0], -dx, -dy, true).unwrap();
                assert_eq!(canvas(&s), start, "wrap {dx},{dy} and back");
                let mut s = sprite();
                s.shift_pixels(&[l], &[0], dx, dy, false).unwrap();
                s.shift_pixels(&[l], &[0], -dx, -dy, false).unwrap();
                assert_eq!(canvas(&s), start, "move {dx},{dy} and back");
            }
        }
        let mut s = sprite();
        s.shift_pixels(&[l], &[0], 4, 3, true).unwrap();
        assert_eq!(canvas(&s), start, "a whole canvas width and height");
        for q in 1..4u8 {
            let mut s = sprite();
            s.rotate(q);
            s.rotate(4 - q);
            assert_eq!(canvas(&s), start, "{q} quarters and back");
        }
        let mut s = sprite();
        for _ in 0..4 {
            s.rotate(1);
        }
        assert_eq!(canvas(&s), start, "four quarters");
        for h in [true, false] {
            let mut s = sprite();
            s.flip(h);
            s.flip(h);
            assert_eq!(canvas(&s), start, "flip twice");
        }
        let mut s = sprite();
        s.flip(true);
        s.flip(false);
        s.rotate(2);
        assert_eq!(canvas(&s), start, "both flips are a half turn");
    }

    #[test]
    fn turning_many_images_at_once_matches_one_at_a_time() {
        let images: Vec<std::sync::Arc<Image>> = (0..13u32)
            .map(|n| {
                let mut img = Image::new(3 + n % 4, 2 + n % 3, ColorMode::Indexed).unwrap();
                for (i, v) in img.bytes_mut().iter_mut().enumerate() {
                    *v = (i as u32 * 7 + n) as u8;
                }
                std::sync::Arc::new(img)
            })
            .collect();
        for t in [
            Turn::Flip(true),
            Turn::Flip(false),
            Turn::Quarters(1),
            Turn::Quarters(3),
        ] {
            let together = turn_all(&images, t);
            let alone: Vec<Image> = images.iter().map(|i| t.image(i)).collect();
            assert_eq!(together, alone);
        }
    }

    #[test]
    fn flips_and_turns_move_everything() {
        let mut s = sprite();
        let key = Key {
            frame: 0,
            bounds: Rect::new(0, 0, 2, 1),
            center: None,
            pivot: Some((0, 0)),
        };
        s.add_slice("s", [0; 3], key).unwrap();
        s.flip(true);
        assert_eq!(canvas(&s), ["0000", "0210", "0430"]);
        assert_eq!(s.slices()[0].keys[0].bounds, Rect::new(2, 0, 2, 1));
        assert_eq!(s.slices()[0].keys[0].pivot, Some((1, 0)));
        s.undo();
        s.rotate(1);
        assert_eq!(s.size(), (3, 4));
        assert_eq!(canvas(&s), ["000", "310", "420", "000"]);
        s.rotate(3);
        assert_eq!(canvas(&s), ["0000", "0120", "0340"]);
        s.rotate(2);
        s.flip(false);
        assert_eq!(canvas(&s), ["0000", "0210", "0430"]);
    }
}
