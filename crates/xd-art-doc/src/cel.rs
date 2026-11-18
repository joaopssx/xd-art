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
            .map(|i| &**i)
    }

    /// Every cel, with its layer and frame.
    pub fn cels(&self) -> impl Iterator<Item = (LayerId, usize, &Cel)> {
        self.s.cels.iter().map(|((l, f), c)| (*l, *f, c))
    }

    /// Sets the opacity of a cel.
    pub fn set_cel_opacity(&mut self, layer: LayerId, frame: usize, opacity: u8) {
        self.change("cel opacity", |this| {
            if let Some(c) = this.s.cels.get_mut(&(layer, frame)) {
                c.opacity = opacity;
            }
        });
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
        self.change("new cel", |this| {
            this.check_frame(frame)?;
            if this.layer_ref(layer)?.kind != Kind::Image {
                return Err(Error::Invalid("cel on a group"));
            }
            let canvas = Rect::new(0, 0, this.s.width, this.s.height);
            let area = area.intersect(canvas);
            let clear = this.clear();
            let Some(cel) = this.s.cels.get(&(layer, frame)).copied() else {
                let r = if area.is_empty() {
                    Rect::new(0, 0, 1, 1)
                } else {
                    area
                };
                let mut img = Image::new(r.w, r.h, this.s.mode)?;
                img.fill(clear);
                let id = this.add_image(img);
                this.s.cels.insert(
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
            let old = &this.images[&cel.image];
            let have = cel.rect(old);
            let want = have.union(area).intersect(canvas.union(have));
            if want == have {
                return Ok(cel.image);
            }
            let mut img = Image::new(want.w, want.h, this.s.mode)?;
            img.fill(clear);
            img.blit(old, have.x - want.x, have.y - want.y);
            let id = this.add_image(img);
            let (dx, dy) = (want.x - have.x, want.y - have.y);
            for c in this.s.cels.values_mut().filter(|c| c.image == cel.image) {
                c.image = id;
                c.x += dx;
                c.y += dy;
            }
            Ok(id)
        })
    }

    fn image_cel(&self, layer: LayerId, frame: usize) -> Result<Cel> {
        self.check_frame(frame)?;
        if self.layer_ref(layer)?.kind != Kind::Image {
            return Err(Error::Invalid("cel on a group"));
        }
        self.cel(layer, frame)
            .copied()
            .ok_or(Error::Invalid("empty cel"))
    }

    /// Moves a cel, and every cel linked to it, so its image starts at `(x, y)`.
    ///
    /// # Errors
    ///
    /// No cel there.
    pub fn set_cel_position(&mut self, layer: LayerId, frame: usize, x: i32, y: i32) -> Result<()> {
        self.change("move cel", |this| {
            let cel = this.image_cel(layer, frame)?;
            for c in this.s.cels.values_mut().filter(|c| c.image == cel.image) {
                c.x = x;
                c.y = y;
            }
            Ok(())
        })
    }

    /// Makes the cel of `layer` in frame `to` show the same image as frame `from`, so
    /// drawing on either changes both. Whatever `to` had is replaced.
    ///
    /// # Errors
    ///
    /// No cel in `from`, or no frame `to`.
    pub fn link_cel(&mut self, layer: LayerId, from: usize, to: usize) -> Result<()> {
        self.change("link cel", |this| {
            let cel = this.image_cel(layer, from)?;
            this.check_frame(to)?;
            this.s.cels.insert((layer, to), cel);
            Ok(())
        })
    }

    /// Gives a linked cel its own copy of the image.
    ///
    /// # Errors
    ///
    /// No cel there.
    pub fn unlink_cel(&mut self, layer: LayerId, frame: usize) -> Result<()> {
        self.change("unlink cel", |this| {
            let cel = this.image_cel(layer, frame)?;
            if this.is_linked(cel.image) {
                let copy = this.copy_image(cel.image);
                if let Some(c) = this.s.cels.get_mut(&(layer, frame)) {
                    c.image = copy;
                }
            }
            Ok(())
        })
    }

    /// Removes the cel of `layer` in `frame`, leaving the frame empty for that layer.
    pub fn clear_cel(&mut self, layer: LayerId, frame: usize) {
        self.change("clear cel", |this| {
            this.s.cels.remove(&(layer, frame));
        });
    }

    /// Puts a copy of a cel, with its own image, at another layer and frame, replacing
    /// what was there.
    ///
    /// # Errors
    ///
    /// No cel at the source, or the target is not an image layer or frame.
    pub fn copy_cel(&mut self, from: (LayerId, usize), to: (LayerId, usize)) -> Result<()> {
        self.change("copy cel", |this| {
            let mut cel = this.image_cel(from.0, from.1)?;
            this.check_target(to)?;
            cel.image = this.copy_image(cel.image);
            this.s.cels.insert(to, cel);
            Ok(())
        })
    }

    /// Moves a cel to another layer and frame, replacing what was there and leaving the
    /// source empty. Links stay as they were.
    ///
    /// # Errors
    ///
    /// No cel at the source, or the target is not an image layer or frame.
    pub fn move_cel(&mut self, from: (LayerId, usize), to: (LayerId, usize)) -> Result<()> {
        self.change("move cel", |this| {
            let cel = this.image_cel(from.0, from.1)?;
            this.check_target(to)?;
            this.s.cels.remove(&from);
            this.s.cels.insert(to, cel);
            Ok(())
        })
    }

    pub(crate) fn check_target(&self, (layer, frame): (LayerId, usize)) -> Result<()> {
        self.check_frame(frame)?;
        if self.layer_ref(layer)?.kind == Kind::Image {
            Ok(())
        } else {
            Err(Error::Invalid("cel on a group"))
        }
    }

    /// Puts `image` as the cel of `layer` in `frame`, at `(x, y)` with `opacity`,
    /// replacing what was there. For readers building a sprite from a file; the image
    /// must be in the sprite's mode and inside the canvas.
    ///
    /// # Errors
    ///
    /// No such frame, not an image layer, a different mode, or outside the canvas.
    pub fn put_cel(
        &mut self,
        layer: LayerId,
        frame: usize,
        image: Image,
        at: (i32, i32),
        opacity: u8,
    ) -> Result<ImageId> {
        self.check_target((layer, frame))?;
        let r = Rect::new(at.0, at.1, image.width(), image.height());
        if image.mode() != self.s.mode
            || r.intersect(Rect::new(0, 0, self.s.width, self.s.height)) != r
        {
            return Err(Error::Invalid("cel image"));
        }
        self.change("new cel", |this| {
            let id = this.add_image(image);
            this.s.cels.insert(
                (layer, frame),
                Cel {
                    image: id,
                    x: at.0,
                    y: at.1,
                    opacity,
                },
            );
            Ok(id)
        })
    }

    /// Makes the cel of `layer` in `frame` show `image`, which another cel already
    /// shows, so the two are linked. For readers, like [`Sprite::put_cel`].
    ///
    /// # Errors
    ///
    /// No such frame, not an image layer, or no such image.
    pub fn put_linked(
        &mut self,
        layer: LayerId,
        frame: usize,
        image: ImageId,
        at: (i32, i32),
        opacity: u8,
    ) -> Result<()> {
        self.check_target((layer, frame))?;
        if !self.images.contains_key(&image) {
            return Err(Error::Invalid("linked image"));
        }
        self.change("link cel", |this| {
            this.s.cels.insert(
                (layer, frame),
                Cel {
                    image,
                    x: at.0,
                    y: at.1,
                    opacity,
                },
            );
        });
        Ok(())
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

    /// A new image with the pixels of `image`. The pixels are shared until one of the
    /// two is changed.
    pub(crate) fn copy_image(&mut self, image: ImageId) -> ImageId {
        let copy = self.images[&image].clone();
        self.add_shared(copy)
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
        std::sync::Arc::make_mut(s.images.get_mut(&a).unwrap()).set(0, 0, 9);
        assert_eq!(s.ensure_cel(l, 0, Rect::new(3, 3, 1, 1)).unwrap(), a);
        let b = s.ensure_cel(l, 0, Rect::new(-5, 5, 7, 9)).unwrap();
        assert_ne!(a, b);
        let c = *s.cel(l, 0).unwrap();
        assert_eq!((c.x, c.y), (0, 2));
        assert_eq!(c.rect(s.cel_image(l, 0).unwrap()), Rect::new(0, 2, 4, 6));
        // The pixel drawn at canvas (2, 2) is still there.
        assert_eq!(s.cel_image(l, 0).unwrap().at(2, 0), 9);
        assert!(s.image(a).is_some(), "kept for undo");
        s.clear_history();
        assert!(s.image(a).is_none());
        assert!(s.ensure_cel(l, 3, Rect::new(0, 0, 1, 1)).is_err());
    }

    #[test]
    fn linked_cels_share_pixels_until_unlinked() {
        let mut s = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        s.add_frame(1);
        s.add_frame(2);
        let img = s.ensure_cel(l, 0, Rect::new(1, 1, 2, 2)).unwrap();
        s.link_cel(l, 0, 2).unwrap();
        assert!(s.is_linked(img));
        std::sync::Arc::make_mut(s.images.get_mut(&img).unwrap()).set(0, 0, 4);
        assert_eq!(s.cel_image(l, 2).unwrap().at(0, 0), 4);
        // Growing a linked cel moves both to the new image.
        let big = s.ensure_cel(l, 2, Rect::new(0, 0, 1, 1)).unwrap();
        assert_eq!(s.cel(l, 0).unwrap().image, big);
        s.set_cel_position(l, 0, 2, 0).unwrap();
        assert_eq!(s.cel(l, 2).unwrap().x, 2);
        s.unlink_cel(l, 2).unwrap();
        assert!(!s.is_linked(big));
        s.copy_cel((l, 0), (l, 1)).unwrap();
        assert_ne!(s.cel(l, 1).unwrap().image, big);
        s.move_cel((l, 1), (l, 2)).unwrap();
        assert!(s.cel(l, 1).is_none());
        s.clear_cel(l, 2);
        assert!(s.cel(l, 2).is_none());
        assert!(s.link_cel(l, 2, 0).is_err(), "empty source");
        let g = s.add_group("g", None, 1).unwrap();
        assert!(s.copy_cel((l, 0), (g, 0)).is_err());
        s.clear_history();
        assert_eq!(s.images.len(), 1, "unused images are dropped");
    }
}
