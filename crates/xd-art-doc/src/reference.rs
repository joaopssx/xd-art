//! Reference images: pictures shown under the drawing to trace or match, never part of
//! it. They are not layers, are left out of compositing and export, and do not change a
//! pixel of the sprite. Each one is either linked (a file path, read by whoever shows
//! it) or embedded (its pixels kept in the document).

use std::sync::Arc;

use crate::image::Image;
use crate::sprite::Sprite;
use crate::{Error, Result};

/// Where a reference's pixels come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A file on disk, by path.
    Linked(String),
    /// Pixels kept in the document, RGBA. Shared, so undo steps do not copy them.
    Embedded(Arc<Image>),
}

/// A reference image and how it is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    /// A name for the list.
    pub name: String,
    /// The pixels.
    pub source: Source,
    /// Where its top left corner is, in sprite pixels.
    pub x: i32,
    /// See `x`.
    pub y: i32,
    /// Size in percent of its own pixels: 100 shows one image pixel per sprite pixel.
    pub scale: u16,
    /// 0 to 255.
    pub opacity: u8,
    /// Shown.
    pub visible: bool,
    /// Cannot be moved or scaled.
    pub locked: bool,
}

impl Reference {
    /// A reference at the corner, at its own size, half visible.
    #[must_use]
    pub fn new(name: &str, source: Source) -> Self {
        Self {
            name: name.to_owned(),
            source,
            x: 0,
            y: 0,
            scale: 100,
            opacity: 128,
            visible: true,
            locked: false,
        }
    }
}

fn check(r: &Reference) -> Result<()> {
    if r.scale == 0 || r.scale > 10_000 {
        return Err(Error::Invalid("reference scale"));
    }
    if let Source::Embedded(img) = &r.source
        && img.mode() != crate::color::ColorMode::Rgba
    {
        return Err(Error::Invalid("reference image mode"));
    }
    Ok(())
}

impl Sprite {
    /// The reference images, bottom first.
    #[must_use]
    pub fn references(&self) -> &[Reference] {
        &self.s.references
    }

    /// Adds a reference on top of the others and returns its index.
    ///
    /// # Errors
    ///
    /// A scale of 0 or above 10000%, or an embedded image that is not RGBA.
    pub fn add_reference(&mut self, r: Reference) -> Result<usize> {
        check(&r)?;
        self.change("add reference", |this| {
            this.s.references.push(r);
            Ok(this.s.references.len() - 1)
        })
    }

    /// Replaces reference `i`.
    ///
    /// # Errors
    ///
    /// No reference `i`, or the new one is not valid (see [`Sprite::add_reference`]).
    pub fn set_reference(&mut self, i: usize, r: Reference) -> Result<()> {
        check(&r)?;
        self.change("change reference", |this| {
            *this
                .s
                .references
                .get_mut(i)
                .ok_or(Error::Invalid("reference index"))? = r;
            Ok(())
        })
    }

    /// Removes reference `i`.
    pub fn remove_reference(&mut self, i: usize) {
        self.change("remove reference", |this| {
            if i < this.s.references.len() {
                this.s.references.remove(i);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn references_undo_and_leave_the_picture_alone() {
        let mut s = Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        let img = Arc::new(Image::new(2, 2, ColorMode::Rgba).unwrap());
        let i = s
            .add_reference(Reference::new("photo", Source::Embedded(img)))
            .unwrap();
        let mut r = s.references()[i].clone();
        r.x = 3;
        r.opacity = 255;
        s.set_reference(i, r).unwrap();
        assert_eq!(s.references()[0].x, 3);
        s.undo();
        assert_eq!(s.references()[0].x, 0);
        s.remove_reference(0);
        assert!(s.references().is_empty());
        s.undo();
        assert_eq!(s.references().len(), 1);
        assert!(s.cels().next().is_none(), "no pixels were touched");
    }

    #[test]
    fn bad_references_are_refused() {
        let mut s = Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let mut r = Reference::new("x", Source::Linked("a.png".into()));
        r.scale = 0;
        assert!(s.add_reference(r).is_err());
        let gray = Arc::new(Image::new(1, 1, ColorMode::Gray).unwrap());
        assert!(
            s.add_reference(Reference::new("g", Source::Embedded(gray)))
                .is_err()
        );
    }
}
