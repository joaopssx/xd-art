//! Recompositing only what changed.
//!
//! A [`View`] keeps the composited RGBA image of one frame. Edits report the sprite
//! rectangles they touched; the next [`View::update`] recomposites those and returns
//! them, so the interface only re-sends those parts of the image to the screen.
//!
//! Nearby rectangles are merged as they come in, so a stroke of hundreds of dabs
//! becomes a handful of rectangles; past [`MAX_RECTS`] everything is merged into one.

use xd_art_doc::image::{Image, Rect};
use xd_art_doc::sprite::Sprite;

use crate::compose;
use crate::onion::{self, Onion};

/// Most separate rectangles kept before merging them all.
pub const MAX_RECTS: usize = 16;

/// A set of rectangles waiting to be recomposited.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dirty {
    rects: Vec<Rect>,
}

impl Dirty {
    /// Adds `r`. It is merged with a rectangle it overlaps or touches when the merged
    /// one is not much bigger than the two apart.
    pub fn add(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        let mut r = r;
        // Merging can make the new rectangle overlap others, so repeat until stable.
        while let Some(i) = self.rects.iter().position(|&o| worth_merging(o, r)) {
            r = r.union(self.rects.swap_remove(i));
        }
        self.rects.push(r);
        if self.rects.len() > MAX_RECTS {
            let all = self.rects.drain(..).fold(Rect::default(), Rect::union);
            self.rects.push(all);
        }
    }

    /// Whether nothing is waiting.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    /// The rectangles, emptying the set.
    pub fn take(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.rects)
    }
}

fn area(r: Rect) -> u64 {
    u64::from(r.w) * u64::from(r.h)
}

fn worth_merging(a: Rect, b: Rect) -> bool {
    let grown = Rect::new(a.x - 1, a.y - 1, a.w + 2, a.h + 2);
    if grown.intersect(b).is_empty() {
        return false;
    }
    let u = area(a.union(b));
    u * 4 <= (area(a) + area(b)) * 5
}

/// The composited image of one frame, kept up to date by rectangles.
#[derive(Clone, Debug)]
pub struct View {
    frame: usize,
    image: Image,
    dirty: Dirty,
    onion: Option<Onion>,
}

impl View {
    /// A view of `frame`; everything is dirty until the first update.
    #[must_use]
    pub fn new(s: &Sprite, frame: usize) -> Self {
        let image = compose::canvas(s);
        let mut dirty = Dirty::default();
        dirty.add(image.rect());
        Self {
            frame,
            image,
            dirty,
            onion: None,
        }
    }

    /// The frame shown.
    #[must_use]
    pub fn frame(&self) -> usize {
        self.frame
    }

    /// The composited image, as of the last update.
    #[must_use]
    pub fn image(&self) -> &Image {
        &self.image
    }

    /// Marks `r` (sprite coordinates) for recompositing.
    pub fn invalidate(&mut self, r: Rect) {
        self.dirty.add(r.intersect(self.image.rect()));
    }

    /// Marks everything; also needed after the sprite changed size.
    pub fn invalidate_all(&mut self, s: &Sprite) {
        if s.size() != (self.image.width(), self.image.height()) {
            self.image = compose::canvas(s);
        }
        self.dirty = Dirty::default();
        self.dirty.add(self.image.rect());
    }

    /// Turns the onion skin on with `onion`, or off.
    pub fn set_onion(&mut self, s: &Sprite, onion: Option<Onion>) {
        if onion != self.onion {
            self.onion = onion;
            self.invalidate_all(s);
        }
    }

    /// Shows another frame.
    pub fn set_frame(&mut self, s: &Sprite, frame: usize) {
        self.frame = frame;
        self.invalidate_all(s);
    }

    /// Recomposites what was marked and returns those rectangles.
    pub fn update(&mut self, s: &Sprite) -> Vec<Rect> {
        if s.size() != (self.image.width(), self.image.height()) {
            self.invalidate_all(s);
        }
        let rects = self.dirty.take();
        for &r in &rects {
            match &self.onion {
                Some(o) => onion::frame(s, self.frame, r, &mut self.image, o),
                None => compose::frame(s, self.frame, r, &mut self.image),
            }
        }
        rects
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    #[test]
    fn neighbours_merge_and_far_ones_do_not() {
        let mut d = Dirty::default();
        for x in 0..50 {
            d.add(Rect::new(x, 3, 1, 1));
        }
        d.add(Rect::new(40, 40, 2, 2));
        let mut rects = d.take();
        rects.sort_by_key(|r| r.y);
        assert_eq!(rects, [Rect::new(0, 3, 50, 1), Rect::new(40, 40, 2, 2)]);
        assert!(d.is_empty());
        for i in 0..40 {
            d.add(Rect::new(i * 10, i * 10, 1, 1));
        }
        let rects = d.take();
        assert!(rects.len() <= MAX_RECTS);
        let all = rects.iter().fold(Rect::default(), |a, &b| a.union(b));
        assert_eq!(all, Rect::new(0, 0, 391, 391));
    }

    /// Random dabs on random layers: the view updated by rectangles must equal a full
    /// composite every time.
    #[test]
    fn partial_updates_match_a_full_composite() {
        let mut s = Sprite::new(40, 30, ColorMode::Rgba).unwrap();
        let second = s.add_layer("b", None, 1).unwrap();
        s.set_layer(
            second,
            None,
            None,
            Some(160),
            Some(xd_art_doc::layer::Blend::Overlay),
        )
        .unwrap();
        let layers = s.image_layers();
        let mut view = View::new(&s, 0);
        view.update(&s);
        let mut seed = 7u32;
        let mut next = |m: u32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed % m
        };
        for _ in 0..60 {
            let l = layers[next(2) as usize];
            let r = Rect::new(
                next(45) as i32 - 3,
                next(35) as i32 - 3,
                next(6) + 1,
                next(6) + 1,
            );
            let c = [
                next(256) as u8,
                next(256) as u8,
                next(256) as u8,
                next(256) as u8,
            ];
            s.begin("dab");
            let id = s.ensure_cel(l, 0, r).unwrap();
            let at = *s.cel(l, 0).unwrap();
            let v = s.value(c);
            let local = r.shift(-at.x, -at.y);
            if let Some(img) = s.edit(id, local) {
                for y in local.y..local.bottom() {
                    for x in local.x..local.right() {
                        img.set(x, y, v);
                    }
                }
            }
            s.commit();
            view.invalidate(r);
            if next(3) == 0 {
                view.update(&s);
                assert_eq!(view.image(), &compose::frame_image(&s, 0));
            }
        }
        view.update(&s);
        assert_eq!(view.image(), &compose::frame_image(&s, 0));
    }
}
