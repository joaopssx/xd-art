//! Strokes: drawing on a layer from pointer down to pointer up.
//!
//! A [`Stroke`] opens one transaction on the sprite when it starts and closes it when it
//! ends, so a whole stroke is one undo step. Pointer positions arrive far apart when the
//! hand moves fast; each new position is joined to the last with a line and the brush
//! is stamped on every pixel of it, so there are no gaps. A pixel is changed at most
//! once per stroke: inks that depend on the pixel's old value (shading, alpha) would
//! otherwise build up where dabs overlap.
//!
//! The stroke keeps its own state between calls and borrows the sprite only
//! for each call, so the interface can keep the sprite where it likes.

use std::collections::HashSet;

use xd_art_doc::image::Rect;
use xd_art_doc::layer::{Kind, LayerId};
use xd_art_doc::sprite::Sprite;

use crate::brush::{Brush, Mask};
use crate::line::line;
use crate::{Error, Result};

/// How far past the drawn area a cel grows when it has to, so a stroke heading outward
/// does not copy the image at every dab.
const GROW: i32 = 64;

/// What a stroke draws with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The brush.
    pub brush: Brush,
    /// The pixel value to draw, in the sprite's mode.
    pub color: u32,
}

/// A stroke in progress.
#[derive(Debug)]
pub struct Stroke {
    layer: LayerId,
    frame: usize,
    mask: Mask,
    color: u32,
    last: Option<(i32, i32)>,
    done: HashSet<(i32, i32)>,
    dirty: Rect,
}

/// Checks that `layer` can be drawn on: an image layer, not locked.
///
/// # Errors
///
/// No such layer, a group, or locked.
pub fn drawable(s: &Sprite, layer: LayerId) -> Result<()> {
    match s.layer(layer) {
        Some(l) if l.kind == Kind::Image && !l.locked => Ok(()),
        Some(_) => Err(Error::NotDrawable),
        None => Err(Error::Doc(xd_art_doc::Error::NoLayer(layer.0))),
    }
}

impl Stroke {
    /// Starts a stroke on `layer` in `frame`, opening an undo step called `label`.
    ///
    /// # Errors
    ///
    /// The layer cannot be drawn on, or there is no such frame.
    pub fn begin(
        s: &mut Sprite,
        layer: LayerId,
        frame: usize,
        opts: &Options,
        label: &str,
    ) -> Result<Self> {
        drawable(s, layer)?;
        if frame >= s.frame_count() {
            return Err(Error::Doc(xd_art_doc::Error::NoFrame(frame)));
        }
        s.begin(label);
        Ok(Self {
            layer,
            frame,
            mask: opts.brush.mask(),
            color: opts.color,
            last: None,
            done: HashSet::new(),
            dirty: Rect::default(),
        })
    }

    /// Continues the stroke to `p`, filling the way from the last point.
    pub fn to(&mut self, s: &mut Sprite, p: (i32, i32)) {
        let from = self.last.unwrap_or(p);
        self.line(s, from, p);
    }

    /// Draws a straight line from `a` to `b` (for Shift and the line tool) and continues
    /// from `b`.
    pub fn line(&mut self, s: &mut Sprite, a: (i32, i32), b: (i32, i32)) {
        let pts = line(a, b);
        let mut px = Vec::new();
        for &(x, y) in &pts {
            px.extend(self.mask.at(x, y));
        }
        self.plot(s, &px);
        self.last = Some(b);
    }

    /// The last point of the stroke.
    #[must_use]
    pub fn last(&self) -> Option<(i32, i32)> {
        self.last
    }

    /// The sprite area changed since the last call, for recompositing.
    pub fn take_dirty(&mut self) -> Rect {
        std::mem::take(&mut self.dirty)
    }

    /// Sets the pixels `px` (sprite coordinates) that are on the canvas, in the
    /// selection when there is one, and not yet changed by this stroke.
    pub(crate) fn plot(&mut self, s: &mut Sprite, px: &[(i32, i32)]) {
        let (w, h) = s.size();
        let canvas = Rect::new(0, 0, w, h);
        let sel = s.selection();
        let todo: Vec<(i32, i32)> = px
            .iter()
            .copied()
            .filter(|&(x, y)| canvas.contains(x, y) && sel.is_none_or(|m| m.contains(x, y)))
            .filter(|p| self.done.insert(*p))
            .collect();
        let Some(bounds) = todo
            .iter()
            .map(|&(x, y)| Rect::new(x, y, 1, 1))
            .reduce(Rect::union)
        else {
            return;
        };
        let covered = s
            .cel(self.layer, self.frame)
            .zip(s.cel_image(self.layer, self.frame))
            .is_some_and(|(c, img)| c.rect(img).intersect(bounds) == bounds);
        let area = if covered {
            bounds
        } else {
            Rect::new(
                bounds.x - GROW,
                bounds.y - GROW,
                bounds.w + 2 * GROW as u32,
                bounds.h + 2 * GROW as u32,
            )
        };
        let Ok(id) = s.ensure_cel(self.layer, self.frame, area) else {
            return;
        };
        let Some(&cel) = s.cel(self.layer, self.frame) else {
            return;
        };
        let local = bounds.shift(-cel.x, -cel.y);
        let color = self.color;
        if let Some(img) = s.edit(id, local) {
            for &(x, y) in &todo {
                img.set(x - cel.x, y - cel.y, color);
            }
        }
        self.dirty = self.dirty.union(bounds);
    }

    /// Ends the stroke and closes its undo step. Returns the area it changed since the
    /// last [`Stroke::take_dirty`].
    pub fn end(mut self, s: &mut Sprite) -> Rect {
        s.commit();
        self.take_dirty()
    }

    /// Throws the stroke away, putting every pixel back.
    pub fn cancel(self, s: &mut Sprite) {
        s.rollback();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::brush::Shape;
    use xd_art_doc::color::ColorMode;

    /// A blank indexed sprite and its layer.
    pub fn blank(w: u32, h: u32) -> (Sprite, LayerId) {
        let s = Sprite::new(w, h, ColorMode::Indexed).unwrap();
        let l = s.image_layers()[0];
        (s, l)
    }

    /// The layer's frame 0 as text: `.` for 0, the digit otherwise.
    pub fn text(s: &Sprite, l: LayerId) -> Vec<String> {
        let (w, h) = s.size();
        (0..h as i32)
            .map(|y| {
                (0..w as i32)
                    .map(|x| {
                        let v = s
                            .cel(l, 0)
                            .and_then(|c| s.cel_image(l, 0).and_then(|i| i.get(x - c.x, y - c.y)))
                            .unwrap_or(0);
                        if v == 0 {
                            '.'
                        } else {
                            char::from_digit(v % 36, 36).unwrap_or('?')
                        }
                    })
                    .collect()
            })
            .collect()
    }

    pub fn pencil(color: u32) -> Options {
        Options {
            brush: Brush::default(),
            color,
        }
    }

    #[test]
    fn fast_moves_leave_no_gaps() {
        let (mut s, l) = blank(8, 3);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "pencil").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (7, 2));
        assert_eq!(st.end(&mut s), Rect::new(0, 0, 8, 3));
        assert_eq!(text(&s, l), ["11......", "..1111..", "......11"]);
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["pencil"]);
        s.undo();
        assert_eq!(text(&s, l), ["........", "........", "........"]);
    }

    #[test]
    fn brushes_clip_to_canvas_and_selection() {
        let (mut s, l) = blank(5, 5);
        let mask = xd_art_doc::selection::Mask::rect(5, 5, Rect::new(0, 0, 3, 5));
        s.select(&mask, xd_art_doc::selection::Op::Replace).unwrap();
        let opts = Options {
            brush: Brush {
                shape: Shape::Square,
                size: 3,
            },
            color: 2,
        };
        let mut st = Stroke::begin(&mut s, l, 0, &opts, "brush").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (4, 4));
        st.end(&mut s);
        assert_eq!(text(&s, l), ["222..", "222..", "222..", ".22..", "..2.."]);
    }

    #[test]
    fn locked_layers_and_groups_refuse() {
        let (mut s, l) = blank(4, 4);
        s.set_layer(l, None, Some(true), None, None).unwrap();
        assert!(matches!(
            Stroke::begin(&mut s, l, 0, &pencil(1), "x"),
            Err(Error::NotDrawable)
        ));
        let g = s.add_group("g", None, 0).unwrap();
        assert!(Stroke::begin(&mut s, g, 0, &pencil(1), "x").is_err());
    }

    #[test]
    fn cancel_puts_pixels_back() {
        let (mut s, l) = blank(4, 1);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(3), "x").unwrap();
        st.to(&mut s, (0, 0));
        st.to(&mut s, (3, 0));
        st.cancel(&mut s);
        assert_eq!(text(&s, l), ["...."]);
        assert_eq!(s.history().done().count(), 0);
    }
}
