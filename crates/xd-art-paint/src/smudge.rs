//! Smudge: dragging pixels along the stroke.
//!
//! The brush carries the colors it passes over. At each step along the stroke, every
//! pixel under the brush is mixed with what the brush carries, and the brush picks up
//! some of the pixel in turn, so color is pulled in the direction of the stroke and
//! fades out.
//!
//! The rules by color mode:
//!
//! - RGBA and gray: the mix is linear per channel, alpha included, weighted by
//!   `strength`.
//! - Indexed: mixing would invent colors that are not in the palette, so each pixel
//!   either takes the carried index (when `strength` is over half) or stays, and the
//!   brush picks up the pixel's index when it stays. Smudging an indexed sprite moves
//!   pixels around without adding colors.

use xd_art_doc::color::{ColorMode, Rgba};
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::brush::{Brush, Mask};
use crate::line::line;
use crate::stroke::drawable;

/// A smudge stroke in progress.
#[derive(Debug)]
pub struct Smudge {
    layer: LayerId,
    frame: usize,
    mask: Mask,
    strength: u8,
    /// What the brush carries, one value per mask cell, `None` before the first dab.
    carried: Option<Vec<u32>>,
    last: Option<(i32, i32)>,
    dirty: Rect,
}

/// `a` and `b` mixed by `t`, weighted by alpha, so mixing a color with transparency
/// fades it out instead of darkening it.
fn mix(a: Rgba, b: Rgba, t: f64) -> Rgba {
    let wa = f64::from(a[3]) * (1.0 - t);
    let wb = f64::from(b[3]) * t;
    let alpha = wa + wb;
    if alpha <= 0.0 {
        return [0; 4];
    }
    let mut out = [0; 4];
    for i in 0..3 {
        out[i] = ((f64::from(a[i]) * wa + f64::from(b[i]) * wb) / alpha).round() as u8;
    }
    out[3] = alpha.round() as u8;
    out
}

impl Smudge {
    /// Starts smudging `layer` in `frame` with `brush`; `strength` from 0 (nothing
    /// moves) to 255 (the brush drags its colors all the way). Opens one undo step.
    ///
    /// # Errors
    ///
    /// The layer cannot be drawn on.
    pub fn begin(
        s: &mut Sprite,
        layer: LayerId,
        frame: usize,
        brush: &Brush,
        strength: u8,
    ) -> Result<Self> {
        drawable(s, layer)?;
        s.begin("smudge");
        Ok(Self {
            layer,
            frame,
            mask: brush.mask(),
            strength,
            carried: None,
            last: None,
            dirty: Rect::default(),
        })
    }

    /// Continues to `p`, one dab per pixel on the way.
    pub fn to(&mut self, s: &mut Sprite, p: (i32, i32)) {
        let from = self.last.unwrap_or(p);
        for (i, q) in line(from, p).into_iter().enumerate() {
            if i > 0 || self.last.is_none() {
                self.dab(s, q);
            }
        }
        self.last = Some(p);
    }

    fn dab(&mut self, s: &mut Sprite, at: (i32, i32)) {
        let (w, h) = s.size();
        let canvas = Rect::new(0, 0, w, h);
        let area = self.mask.rect(at.0, at.1).intersect(canvas);
        if area.is_empty() || s.ensure_cel(self.layer, self.frame, area).is_err() {
            return;
        }
        let Some(&cel) = s.cel(self.layer, self.frame) else {
            return;
        };
        let cells: Vec<(usize, (i32, i32))> = self
            .mask
            .on
            .iter()
            .enumerate()
            .filter(|(_, on)| **on)
            .map(|(i, _)| {
                let (mx, my) = (
                    (i as u32 % self.mask.w) as i32,
                    (i as u32 / self.mask.w) as i32,
                );
                (i, (at.0 - self.mask.cx + mx, at.1 - self.mask.cy + my))
            })
            .filter(|&(_, (x, y))| {
                canvas.contains(x, y) && s.selection().is_none_or(|m| m.contains(x, y))
            })
            .collect();
        let read = |s: &Sprite, x: i32, y: i32| {
            s.image(cel.image)
                .and_then(|img| img.get(x - cel.x, y - cel.y))
                .unwrap_or(0)
        };
        let Some(carried) = &mut self.carried else {
            // The first dab only picks up color.
            let mut v = vec![s.clear(); self.mask.on.len()];
            for &(i, (x, y)) in &cells {
                v[i] = read(s, x, y);
            }
            self.carried = Some(v);
            return;
        };
        let t = f64::from(self.strength) / 255.0;
        let mut out = Vec::with_capacity(cells.len());
        for &(i, (x, y)) in &cells {
            let here = read(s, x, y);
            let (new, keep) = if s.mode() == ColorMode::Indexed {
                if self.strength > 127 {
                    (carried[i], carried[i])
                } else {
                    (here, here)
                }
            } else {
                let (c, p) = (s.rgba(carried[i]), s.rgba(here));
                (s.value(mix(p, c, t)), s.value(mix(c, p, 1.0 - t)))
            };
            carried[i] = keep;
            out.push((x, y, new));
        }
        if let Some(img) = s.edit(cel.image, area.shift(-cel.x, -cel.y)) {
            for (x, y, v) in out {
                img.set(x - cel.x, y - cel.y, v);
            }
        }
        self.dirty = self.dirty.union(area);
    }

    /// The area changed since the last call.
    pub fn take_dirty(&mut self) -> Rect {
        std::mem::take(&mut self.dirty)
    }

    /// Stops the stroke and puts back everything it changed, leaving no undo step.
    pub fn cancel(self, s: &mut Sprite) {
        s.rollback();
    }

    /// Ends the stroke and closes its undo step.
    pub fn end(mut self, s: &mut Sprite) -> Rect {
        s.commit();
        self.take_dirty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Shape;
    use crate::stroke::Stroke;
    use crate::stroke::tests::{blank, pencil, text};
    use xd_art_doc::color::pack;

    #[test]
    fn indexed_smudge_moves_pixels_without_new_colors() {
        let (mut s, l) = blank(8, 1);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(5), "dot").unwrap();
        st.to(&mut s, (1, 0));
        st.end(&mut s);
        let brush = Brush {
            shape: Shape::Square,
            size: 1,
        };
        let mut sm = Smudge::begin(&mut s, l, 0, &brush, 200).unwrap();
        for x in 1..=4 {
            sm.to(&mut s, (x, 0));
        }
        sm.end(&mut s);
        assert_eq!(text(&s, l), [".5555..."]);
        assert_eq!(s.history().done().last(), Some("smudge"));
    }

    #[test]
    fn rgba_smudge_fades_along_the_stroke() {
        let mut s = Sprite::new(6, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let red = pack([255, 0, 0, 255]);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(red), "dot").unwrap();
        st.to(&mut s, (0, 0));
        st.end(&mut s);
        let brush = Brush {
            shape: Shape::Square,
            size: 1,
        };
        let mut sm = Smudge::begin(&mut s, l, 0, &brush, 128).unwrap();
        sm.to(&mut s, (0, 0));
        sm.to(&mut s, (4, 0));
        sm.end(&mut s);
        let img = s.cel_image(l, 0).unwrap();
        let c = s.cel(l, 0).unwrap();
        let alpha: Vec<u8> = (0..5)
            .map(|x| s.rgba(img.get(x - c.x, -c.y).unwrap())[3])
            .collect();
        assert_eq!(alpha[0], 255);
        assert!(alpha.windows(2).all(|w| w[0] >= w[1]), "{alpha:?}");
        assert!(alpha[1] > 0 && alpha[4] < alpha[1], "{alpha:?}");
        // The color stays red while it fades.
        assert_eq!(s.rgba(img.get(1 - c.x, -c.y).unwrap())[..3], [255, 0, 0]);
    }
}
