//! Cels: the image of one layer in one frame, and links between cels.
//!
//! A cel's image only covers the part of the canvas that has been drawn on, placed at
//! `(x, y)`. Drawing outside it grows the image ([`Sprite::ensure_cel`]); an image never
//! reaches past the canvas.

use crate::image::{Image, Rect};
use crate::layer::{Kind, LayerId};
use crate::sprite::{ImageId, Sprite};
use crate::{Error, Result};

/// Where a layer meets a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cel {
    /// The pixels. Cels that share an image are linked.
    pub image: ImageId,
    /// Position of the image's top left corner on the canvas.
    pub x: i32,
    /// See `x`.
    pub y: i32,
    /// Opacity, multiplied with the layer's.
    pub opacity: u8,
}

impl Cel {
    /// The canvas area the cel covers, given its image.
    #[must_use]
    pub fn rect(&self, image: &Image) -> Rect {
        Rect::new(self.x, self.y, image.width(), image.height())
    }
}

impl Sprite {
    /// The cel of `layer` in `frame`, if there is one.
    #[must_use]
    pub fn cel(&self, layer: LayerId, frame: usize) -> Option<&Cel> {
        self.s.cels.get(&(layer, frame))
    }

    /// The image of the cel of `layer` in `frame`.
    #[must_use]
    pub fn cel_image(&self, layer: LayerId, frame: usize) -> Option<&Image> {
        self.cel(layer, frame)
            .and_then(|c| self.images.get(&c.image))
    }

    /// Every cel, with its layer and frame.
    pub fn cels(&self) -> impl Iterator<Item = (LayerId, usize, &Cel)> {
        self.s.cels.iter().map(|((l, f), c)| (*l, *f, c))
    }

    /// Sets the opacity of a cel.
    pub fn set_cel_opacity(&mut self, layer: LayerId, frame: usize, opacity: u8) {
        if let Some(c) = self.s.cels.get_mut(&(layer, frame)) {
            c.opacity = opacity;
        }
    }

    /// Makes sure the cel of `layer` in `frame` covers `area` (clipped to the canvas),
    /// creating or growing its image, and returns the image to draw on. Growing keeps
    /// the pixels already there and gives the cel, and every cel linked to it, the new
    /// image.
    ///
    /// # Errors
    ///
    /// No such frame, or `layer` is not an image layer.
    pub fn ensure_cel(&mut self, layer: LayerId, frame: usize, area: Rect) -> Result<ImageId> {
        self.check_frame(frame)?;
        if self.layer_ref(layer)?.kind != Kind::Image {
            return Err(Error::Invalid("cel on a group"));
        }
        let canvas = Rect::new(0, 0, self.s.width, self.s.height);
        let area = area.intersect(canvas);
        let clear = self.clear();
        let Some(cel) = self.s.cels.get(&(layer, frame)).copied() else {
            let r = if area.is_empty() {
                Rect::new(0, 0, 1, 1)
            } else {
                area
            };
            let mut img = Image::new(r.w, r.h, self.s.mode)?;
            img.fill(clear);
            let id = self.add_image(img);
            self.s.cels.insert(
                (layer, frame),
                Cel {
                    image: id,
                    x: r.x,
                    y: r.y,
                    opacity: 255,
                },
            );
            return Ok(id);
        };
        let old = &self.images[&cel.image];
        let have = cel.rect(old);
        let want = have.union(area).intersect(canvas.union(have));
        if want == have {
            return Ok(cel.image);
        }
        let mut img = Image::new(want.w, want.h, self.s.mode)?;
        img.fill(clear);
        img.blit(old, have.x - want.x, have.y - want.y);
        let id = self.add_image(img);
        let (dx, dy) = (want.x - have.x, want.y - have.y);
        for c in self.s.cels.values_mut().filter(|c| c.image == cel.image) {
            c.image = id;
            c.x += dx;
            c.y += dy;
        }
        self.drop_unused_images();
        Ok(id)
    }

    /// Whether more than one cel uses `image`.
    #[must_use]
    pub fn is_linked(&self, image: ImageId) -> bool {
        self.s
            .cels
            .values()
            .filter(|c| c.image == image)
            .nth(1)
            .is_some()
    }

    /// A new image with the pixels of `image`.
    pub(crate) fn copy_image(&mut self, image: ImageId) -> ImageId {
        let copy = self.images[&image].clone();
        self.add_image(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn cels_grow_to_cover_what_is_drawn() {
        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        let l = LayerId(0);
        let a = s.ensure_cel(l, 0, Rect::new(2, 2, 2, 2)).unwrap();
        s.images.get_mut(&a).unwrap().set(0, 0, 9);
        assert_eq!(s.ensure_cel(l, 0, Rect::new(3, 3, 1, 1)).unwrap(), a);
        let b = s.ensure_cel(l, 0, Rect::new(-5, 5, 7, 9)).unwrap();
        assert_ne!(a, b);
        let c = *s.cel(l, 0).unwrap();
        assert_eq!((c.x, c.y), (0, 2));
        assert_eq!(c.rect(s.cel_image(l, 0).unwrap()), Rect::new(0, 2, 4, 6));
        // The pixel drawn at canvas (2, 2) is still there.
        assert_eq!(s.cel_image(l, 0).unwrap().at(2, 0), 9);
        assert!(s.image(a).is_none(), "the old image is gone");
        assert!(s.ensure_cel(l, 3, Rect::new(0, 0, 1, 1)).is_err());
    }
}
