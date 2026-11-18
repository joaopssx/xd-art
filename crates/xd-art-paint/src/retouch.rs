//! Retouching brushes: blur and jumble.
//!
//! Both work on the pixels already on the layer, one dab per pixel along the stroke,
//! inside the canvas and the selection.
//!
//! - **Blur**: every pixel under the brush becomes the average of itself and its eight
//!   neighbours, read before the dab changes anything, weighted by alpha so clear
//!   neighbours fade an edge instead of darkening it. In an indexed sprite the average
//!   becomes the closest palette color.
//! - **Jumble**: the pixels under the brush trade places at random. It is a shuffle, so
//!   the dab holds exactly the same values afterwards, only moved: no color is added or
//!   lost, in any mode. A fixed seed gives the same result every time.

use std::collections::HashMap;

use xd_art_doc::color::Rgba;
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::brush::{Brush, Mask};
use crate::line::line;
use crate::stroke::drawable;

/// What a retouching brush does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Softens by averaging each pixel with its neighbours.
    #[default]
    Blur,
    /// Shuffles the pixels under the brush.
    Jumble,
}

/// A retouching stroke in progress.
#[derive(Debug)]
pub struct Retouch {
    kind: Kind,
    layer: LayerId,
    frame: usize,
    mask: Mask,
    state: u64,
    last: Option<(i32, i32)>,
    dirty: Rect,
}

/// The alpha-weighted average of `colors`.
fn average(colors: &[Rgba]) -> Rgba {
    let mut sum = [0u64; 3];
    let mut alpha = 0u64;
    for c in colors {
        let a = u64::from(c[3]);
        for i in 0..3 {
            sum[i] += u64::from(c[i]) * a;
        }
        alpha += a;
    }
    if alpha == 0 {
        return [0; 4];
    }
    let n = colors.len() as u64;
    let mut out = [0; 4];
    for i in 0..3 {
        out[i] = ((sum[i] + alpha / 2) / alpha) as u8;
    }
    out[3] = ((alpha + n / 2) / n) as u8;
    out
}

impl Retouch {
    /// Starts retouching `layer` in `frame` with `brush`, as one undo step. `seed` fixes
    /// the jumble; any value works, the same one repeats.
    ///
    /// # Errors
    ///
    /// The layer cannot be drawn on.
    pub fn begin(
        s: &mut Sprite,
        layer: LayerId,
        frame: usize,
        brush: &Brush,
        kind: Kind,
        seed: u64,
    ) -> Result<Self> {
        drawable(s, layer)?;
        s.begin(match kind {
            Kind::Blur => "blur",
            Kind::Jumble => "jumble",
        });
        Ok(Self {
            kind,
            layer,
            frame,
            mask: brush.mask(),
            state: seed.max(1),
            last: None,
            dirty: Rect::default(),
        })
    }

    fn next(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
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
        let cells: Vec<(i32, i32)> = (0..self.mask.on.len())
            .filter(|&i| self.mask.on[i])
            .map(|i| {
                let (mx, my) = (
                    (i as u32 % self.mask.w) as i32,
                    (i as u32 / self.mask.w) as i32,
                );
                (at.0 - self.mask.cx + mx, at.1 - self.mask.cy + my)
            })
            .filter(|&(x, y)| {
                canvas.contains(x, y) && s.selection().is_none_or(|m| m.contains(x, y))
            })
            .collect();
        if cells.is_empty() {
            return;
        }
        let clear = s.clear();
        let read = |s: &Sprite, x: i32, y: i32| {
            s.image(cel.image)
                .and_then(|img| img.get(x - cel.x, y - cel.y))
                .unwrap_or(clear)
        };
        let new: Vec<u32> = match self.kind {
            Kind::Blur => {
                // Every neighbour is read before anything is written.
                let mut seen: HashMap<(i32, i32), Rgba> = HashMap::new();
                let mut look =
                    |x: i32, y: i32| *seen.entry((x, y)).or_insert_with(|| s.rgba(read(s, x, y)));
                let avgs: Vec<Rgba> = cells
                    .iter()
                    .map(|&(x, y)| {
                        let around: Vec<Rgba> = (-1..=1)
                            .flat_map(|dy| (-1..=1).map(move |dx| (dx, dy)))
                            .filter(|&(dx, dy)| canvas.contains(x + dx, y + dy))
                            .map(|(dx, dy)| look(x + dx, y + dy))
                            .collect();
                        average(&around)
                    })
                    .collect();
                avgs.into_iter().map(|c| s.value(c)).collect()
            }
            Kind::Jumble => {
                let mut v: Vec<u32> = cells.iter().map(|&(x, y)| read(s, x, y)).collect();
                // Fisher-Yates: every order equally likely.
                for i in (1..v.len()).rev() {
                    let j = (self.next() % (i as u64 + 1)) as usize;
                    v.swap(i, j);
                }
                v
            }
        };
        let bounds = cells
            .iter()
            .fold(Rect::default(), |r, &(x, y)| r.union(Rect::new(x, y, 1, 1)));
        if let Some(img) = s.edit(cel.image, bounds.shift(-cel.x, -cel.y)) {
            for (&(x, y), v) in cells.iter().zip(new) {
                img.set(x - cel.x, y - cel.y, v);
            }
        }
        self.dirty = self.dirty.union(bounds);
    }

    /// Stops the stroke and puts back everything it changed, leaving no undo step.
    pub fn cancel(self, s: &mut Sprite) {
        s.rollback();
    }

    /// The area changed since the last call, for recompositing.
    pub fn take_dirty(&mut self) -> Rect {
        std::mem::take(&mut self.dirty)
    }

    /// Ends the stroke and closes its undo step. Returns the area still to redraw.
    pub fn end(mut self, s: &mut Sprite) -> Rect {
        s.commit();
        self.take_dirty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::Shape;
    use xd_art_doc::color::{self, ColorMode};

    fn brush(size: u32) -> Brush {
        Brush {
            shape: Shape::Square,
            size,
        }
    }

    /// An 8x8 RGBA sprite with a white square at 2..6 and `fill` around it.
    fn sprite() -> (Sprite, LayerId) {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 8, 8)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 8, 8)).unwrap();
        for y in 0..8 {
            for x in 0..8 {
                let on = (2..6).contains(&x) && (2..6).contains(&y);
                let v = if on {
                    [255, 255, 255, 255]
                } else {
                    [0, 0, 0, 255]
                };
                img.set(x, y, color::pack(v));
            }
        }
        s.commit();
        (s, l)
    }

    fn px(s: &Sprite, l: LayerId, x: i32, y: i32) -> Rgba {
        color::unpack(s.cel_image(l, 0).unwrap().get(x, y).unwrap())
    }

    fn values(s: &Sprite, l: LayerId) -> Vec<u32> {
        let mut v: Vec<u32> = s.cel_image(l, 0).unwrap().pixels().collect();
        v.sort_unstable();
        v
    }

    #[test]
    fn blur_softens_an_edge_and_leaves_flat_areas() {
        let (mut s, l) = sprite();
        // Inside the square everything around is white: no change.
        let mut r = Retouch::begin(&mut s, l, 0, &brush(1), Kind::Blur, 1).unwrap();
        r.to(&mut s, (4, 4));
        r.end(&mut s);
        assert_eq!(px(&s, l, 4, 4), [255, 255, 255, 255]);
        // On the square's corner: 4 of its 9 neighbours are white.
        let mut r = Retouch::begin(&mut s, l, 0, &brush(1), Kind::Blur, 1).unwrap();
        r.to(&mut s, (2, 2));
        r.end(&mut s);
        assert_eq!(px(&s, l, 2, 2), [113, 113, 113, 255]);
        // One undo step each.
        s.undo();
        assert_eq!(px(&s, l, 2, 2), [255, 255, 255, 255]);
    }

    #[test]
    fn blur_fades_into_clear_pixels_without_darkening() {
        let mut s = Sprite::new(3, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 3, 1)).unwrap();
        s.edit(id, Rect::new(0, 0, 3, 1))
            .unwrap()
            .set(1, 0, color::pack([200, 100, 0, 255]));
        s.commit();
        let mut r = Retouch::begin(&mut s, l, 0, &brush(1), Kind::Blur, 1).unwrap();
        r.to(&mut s, (1, 0));
        r.end(&mut s);
        let c = px(&s, l, 1, 0);
        assert_eq!(&c[..3], &[200, 100, 0], "the color stays, only alpha drops");
        assert_eq!(c[3], 85);
    }

    #[test]
    fn jumble_only_moves_values() {
        for mode in [ColorMode::Rgba, ColorMode::Indexed] {
            let mut s = Sprite::new(8, 8, mode).unwrap();
            let l = s.image_layers()[0];
            s.begin("x");
            let id = s.ensure_cel(l, 0, Rect::new(0, 0, 8, 8)).unwrap();
            let img = s.edit(id, Rect::new(0, 0, 8, 8)).unwrap();
            for y in 0..8 {
                for x in 0..8 {
                    img.set(x, y, ((x * 3 + y * 5) % 4) as u32);
                }
            }
            s.commit();
            let before = values(&s, l);
            let mut r = Retouch::begin(&mut s, l, 0, &brush(3), Kind::Jumble, 7).unwrap();
            r.to(&mut s, (1, 1));
            r.to(&mut s, (6, 5));
            r.end(&mut s);
            assert_eq!(values(&s, l), before, "{mode:?}: same values");
            assert_ne!(
                s.cel_image(l, 0).unwrap().pixels().collect::<Vec<_>>(),
                {
                    s.undo();
                    let v: Vec<u32> = s.cel_image(l, 0).unwrap().pixels().collect();
                    s.redo();
                    v
                },
                "{mode:?}: something moved"
            );
        }
    }

    #[test]
    fn jumble_repeats_with_a_seed_and_keeps_to_the_selection() {
        let run = |seed| {
            let (mut s, l) = sprite();
            let m = xd_art_doc::selection::Mask::rect(8, 8, Rect::new(0, 0, 4, 8));
            s.select(&m, xd_art_doc::selection::Op::Replace).unwrap();
            let mut r = Retouch::begin(&mut s, l, 0, &brush(5), Kind::Jumble, seed).unwrap();
            r.to(&mut s, (3, 3));
            r.end(&mut s);
            let right: Vec<Rgba> = (4..8)
                .flat_map(|x| (0..8).map(move |y| (x, y)))
                .map(|(x, y)| px(&s, l, x, y))
                .collect();
            let all: Vec<u32> = s.cel_image(l, 0).unwrap().pixels().collect();
            (right, all)
        };
        let (right, a) = run(3);
        let (_, b) = run(3);
        assert_eq!(a, b, "same seed, same result");
        let (s0, l0) = sprite();
        let untouched: Vec<Rgba> = (4..8)
            .flat_map(|x| (0..8).map(move |y| (x, y)))
            .map(|(x, y)| px(&s0, l0, x, y))
            .collect();
        assert_eq!(right, untouched, "outside the selection nothing moves");
    }

    #[test]
    fn cancelling_puts_everything_back() {
        let (mut s, l) = sprite();
        let steps = s.history().done().count();
        let mut r = Retouch::begin(&mut s, l, 0, &brush(3), Kind::Jumble, 9).unwrap();
        r.to(&mut s, (2, 2));
        r.cancel(&mut s);
        assert_eq!(px(&s, l, 2, 2), [255, 255, 255, 255]);
        assert_eq!(px(&s, l, 1, 1), [0, 0, 0, 255]);
        assert_eq!(s.history().done().count(), steps);
    }

    #[test]
    fn locked_layers_refuse() {
        let (mut s, l) = sprite();
        s.set_layer(l, None, Some(true), None, None).unwrap();
        assert!(Retouch::begin(&mut s, l, 0, &brush(1), Kind::Blur, 1).is_err());
    }
}
