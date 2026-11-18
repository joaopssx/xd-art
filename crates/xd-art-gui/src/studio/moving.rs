//! The move tool: lifting pixels, moving, scaling and turning them, putting them down.
//!
//! A press inside the selection (anywhere when nothing is selected) lifts the pixels
//! off the layer; a press on a corner handle scales them and one on the handle above
//! turns them. The lifted pixels follow the pointer as an overlay, and the release puts
//! them down: lifting and putting down are one undo step. Scaling and turning always
//! start again from the pixels as they were lifted, so dragging back and forth does not
//! wear them down. Alt at the press copies the pixels instead of cutting them; with
//! wrapping on, pixels moved past an edge come back in from the opposite one.

use xd_art_doc::color::Rgba;
use xd_art_doc::image::Rect;
use xd_art_paint::transform::{Floating, move_selection};

use super::session::Session;

/// What the press grabbed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// The pixels themselves.
    Body,
    /// A corner: 0 top left, 1 top right, 2 bottom right, 3 bottom left.
    Corner(usize),
    /// The turning handle above the top edge.
    Turn,
}

/// The handles around `r` in sprite coordinates: four corners, then the turning
/// handle, `reach` pixels above the top edge's middle.
#[must_use]
pub fn handles(r: Rect, reach: i32) -> [(i32, i32); 5] {
    [
        (r.x, r.y),
        (r.right(), r.y),
        (r.right(), r.bottom()),
        (r.x, r.bottom()),
        (r.x + r.w as i32 / 2, r.y - 3 * reach),
    ]
}

/// Which handle, if any, is at `p`.
#[must_use]
pub fn grip_at(r: Rect, p: (i32, i32), reach: i32) -> Grip {
    let h = handles(r, reach);
    let near = |q: (i32, i32)| (q.0 - p.0).abs() <= reach && (q.1 - p.1).abs() <= reach;
    if near(h[4]) {
        return Grip::Turn;
    }
    // Handles sit on the box's corners, outside its pixels: a press on a pixel of the
    // selection always grabs the pixels, however small the selection is.
    if r.contains(p.0, p.1) {
        return Grip::Body;
    }
    h[..4]
        .iter()
        .position(|&q| near(q))
        .map_or(Grip::Body, Grip::Corner)
}

/// A move in progress.
#[derive(Debug)]
pub struct Moving {
    original: Floating,
    /// The pixels as they are now.
    pub floating: Floating,
    grip: Grip,
    from: (i32, i32),
    /// Bring pixels past an edge back in from the opposite one.
    pub wrap: bool,
    /// How the pixels go down.
    pub paste: xd_art_paint::transform::Paste,
}

/// A move of the selection outline only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outline {
    from: (i32, i32),
}

impl Outline {
    /// Starts at `p`.
    pub fn new(p: (i32, i32)) -> Self {
        Self { from: p }
    }

    /// Moves the selection to follow `p`.
    pub fn moved(&mut self, doc: &mut Session, p: (i32, i32)) {
        move_selection(&mut doc.sprite, p.0 - self.from.0, p.1 - self.from.1);
        self.from = p;
    }
}

impl Moving {
    /// Lifts the pixels under the selection of the active layer at `p`, leaving them on
    /// the layer when `copy`.
    pub fn start(doc: &mut Session, p: (i32, i32), reach: i32, copy: bool) -> Result<Self, String> {
        let layer = doc.layer.ok_or("no layer to move")?;
        let grip = doc
            .sprite
            .selection()
            .and_then(xd_art_doc::selection::Mask::bounds)
            .map_or(Grip::Body, |b| grip_at(b, p, reach));
        let floating =
            Floating::lift(&mut doc.sprite, layer, doc.frame, !copy).map_err(|e| e.to_string())?;
        Ok(Self {
            original: floating.clone(),
            floating,
            grip,
            from: p,
            wrap: false,
            paste: xd_art_paint::transform::Paste::Transparent,
        })
    }

    /// Follows the pointer.
    pub fn moved(&mut self, p: (i32, i32)) {
        let o = self.original.rect();
        match self.grip {
            Grip::Body => {
                self.floating.at = (o.x + p.0 - self.from.0, o.y + p.1 - self.from.1);
            }
            Grip::Corner(c) => {
                // The opposite corner stays put.
                let fixed = [
                    (o.right(), o.bottom()),
                    (o.x, o.bottom()),
                    (o.x, o.y),
                    (o.right(), o.y),
                ][c];
                let r = Rect::from_corners(fixed, p);
                let mut f = self.original.clone();
                if f.resize(r.w.max(1), r.h.max(1)).is_ok() {
                    f.at = (r.x, r.y);
                    self.floating = f;
                }
            }
            Grip::Turn => {
                let c = (o.x as f64 + o.w as f64 / 2.0, o.y as f64 + o.h as f64 / 2.0);
                let angle = |q: (i32, i32)| (f64::from(q.1) - c.1).atan2(f64::from(q.0) - c.0);
                let degrees = (angle(p) - angle(self.from)).to_degrees();
                let mut f = self.original.clone();
                if f.rotate_by(degrees).is_ok() {
                    self.floating = f;
                }
            }
        }
    }

    /// Puts the pixels down on the active layer and returns the area to redraw.
    pub fn finish(self, doc: &mut Session) -> Result<Rect, String> {
        let layer = doc.layer.ok_or("no layer")?;
        let before = self.original.rect();
        let r = self
            .shown(doc)
            .place_as(&mut doc.sprite, layer, doc.frame, self.paste)
            .map_err(|e| e.to_string())?;
        Ok(r.union(before))
    }

    /// Puts the pixels back where they were.
    pub fn cancel(self, doc: &mut Session) {
        self.original.cancel(&mut doc.sprite);
    }

    /// The pixels as they will go down: wrapped around the canvas when wrapping.
    fn shown(&self, doc: &Session) -> Floating {
        if self.wrap {
            self.floating.wrapped(doc.sprite.size())
        } else {
            self.floating.clone()
        }
    }

    /// The lifted pixels as colored runs `(x, y, length, color)`, for the overlay.
    pub fn preview(&self, doc: &Session) -> Vec<(i32, i32, i32, Rgba)> {
        let shown = self.shown(doc);
        let r = shown.rect();
        let mut out: Vec<(i32, i32, i32, Rgba)> = Vec::new();
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let Some(v) = shown.get(x, y) else {
                    continue;
                };
                let c = doc.sprite.rgba(v);
                if c[3] == 0 {
                    continue;
                }
                match out.last_mut() {
                    Some(run) if run.1 == y && run.0 + run.2 == x && run.3 == c => run.2 += 1,
                    _ => out.push((x, y, 1, c)),
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::input::tests::{color, doc};
    use xd_art_doc::selection::{Mask, Op};

    fn dot(d: &mut Session, x: i32, y: i32) {
        let l = d.layer.unwrap();
        d.sprite.begin("dot");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(x, y, 1, 1)).unwrap();
        let c = *d.sprite.cel(l, 0).unwrap();
        let v = d.sprite.value([0, 0, 0, 255]);
        d.sprite
            .edit(id, Rect::new(x - c.x, y - c.y, 1, 1))
            .unwrap()
            .set(x - c.x, y - c.y, v);
        d.sprite.commit();
    }

    #[test]
    fn grips() {
        let r = Rect::new(2, 2, 4, 4);
        assert_eq!(grip_at(r, (3, 3), 1), Grip::Body);
        assert_eq!(grip_at(r, (6, 6), 1), Grip::Corner(2));
        assert_eq!(
            grip_at(r, (2, 2), 1),
            Grip::Body,
            "inside wins over a corner"
        );
        assert_eq!(grip_at(r, (1, 1), 1), Grip::Corner(0));
        assert_eq!(grip_at(r, (4, -1), 1), Grip::Turn);
    }

    #[test]
    fn moving_scaling_and_turning() {
        let mut d = doc();
        dot(&mut d, 2, 2);
        dot(&mut d, 3, 2);
        let sel = Mask::rect(16, 16, Rect::new(2, 2, 2, 1));
        d.sprite.select(&sel, Op::Replace).unwrap();
        let mut m = Moving::start(&mut d, (2, 2), 1, false).unwrap();
        m.moved((5, 7));
        assert_eq!(m.preview(&d).len(), 1, "one run of two pixels");
        m.finish(&mut d).unwrap();
        assert_eq!(color(&d, 2, 2), [0, 0, 0, 0]);
        assert_eq!(color(&d, 5, 7), [0, 0, 0, 255]);
        assert_eq!(color(&d, 6, 7), [0, 0, 0, 255]);
        d.sprite.undo();
        assert_eq!(color(&d, 2, 2), [0, 0, 0, 255], "one step");
        // Scale: drag the bottom right corner from (4, 3) to (8, 5).
        d.sprite.select(&sel, Op::Replace).unwrap();
        let mut s = Moving::start(&mut d, (4, 3), 1, false).unwrap();
        s.moved((8, 5));
        s.finish(&mut d).unwrap();
        assert_eq!(color(&d, 7, 4), [0, 0, 0, 255]);
        // Turn a quarter: the two pixels stand up.
        let mut d = doc();
        dot(&mut d, 4, 4);
        dot(&mut d, 5, 4);
        d.sprite
            .select(&Mask::rect(16, 16, Rect::new(4, 4, 2, 1)), Op::Replace)
            .unwrap();
        let mut t = Moving::start(&mut d, (5, 1), 1, false).unwrap();
        t.moved((8, 4));
        t.finish(&mut d).unwrap();
        let count = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .filter(|&(x, y)| color(&d, x, y)[3] == 255)
            .count();
        assert_eq!(count, 2);
    }

    #[test]
    fn copying_wrapping_and_cancelling() {
        let mut d = doc();
        dot(&mut d, 14, 3);
        dot(&mut d, 15, 3);
        let sel = Mask::rect(16, 16, Rect::new(14, 3, 2, 1));
        d.sprite.select(&sel, Op::Replace).unwrap();
        let steps = d.sprite.history().done().count();
        // Cancelling a cut puts back the pixels and the selection, with no step left.
        let mut m = Moving::start(&mut d, (14, 3), 1, false).unwrap();
        assert_eq!(color(&d, 14, 3)[3], 0, "lifted");
        m.moved((2, 9));
        m.cancel(&mut d);
        assert_eq!(color(&d, 14, 3), [0, 0, 0, 255]);
        assert_eq!(color(&d, 15, 3), [0, 0, 0, 255]);
        assert_eq!(d.sprite.selection(), Some(&sel));
        assert_eq!(d.sprite.history().done().count(), steps);
        // Copy with wrapping: one step right sends (15, 3) round to (0, 3).
        let mut m = Moving::start(&mut d, (14, 3), 1, true).unwrap();
        m.wrap = true;
        m.moved((15, 3));
        m.finish(&mut d).unwrap();
        assert_eq!(
            color(&d, 14, 3),
            [0, 0, 0, 255],
            "the copy left the original"
        );
        assert_eq!(color(&d, 0, 3), [0, 0, 0, 255], "wrapped");
        assert_eq!(color(&d, 15, 3), [0, 0, 0, 255]);
        d.sprite.undo();
        assert_eq!(color(&d, 0, 3)[3], 0, "one step");
    }

    #[test]
    fn opaque_moves_carry_their_clear_pixels() {
        for (paste, kept) in [
            (xd_art_paint::transform::Paste::Transparent, true),
            (xd_art_paint::transform::Paste::Opaque, false),
        ] {
            let mut d = doc();
            dot(&mut d, 2, 2);
            dot(&mut d, 6, 2);
            // A dot and the clear pixel beside it, moved so the clear one lands on (6, 2).
            let sel = Mask::rect(16, 16, Rect::new(2, 2, 2, 1));
            d.sprite.select(&sel, Op::Replace).unwrap();
            let mut m = Moving::start(&mut d, (2, 2), 1, false).unwrap();
            m.paste = paste;
            m.moved((5, 2));
            m.finish(&mut d).unwrap();
            assert_eq!(color(&d, 5, 2), [0, 0, 0, 255]);
            assert_eq!(color(&d, 6, 2)[3] == 255, kept, "{paste:?}");
        }
    }

    #[test]
    fn only_the_outline_moves() {
        let mut d = doc();
        dot(&mut d, 1, 1);
        d.sprite
            .select(&Mask::rect(16, 16, Rect::new(1, 1, 1, 1)), Op::Replace)
            .unwrap();
        let mut o = Outline::new((1, 1));
        o.moved(&mut d, (4, 4));
        assert!(d.sprite.selection().unwrap().contains(4, 4));
        assert_eq!(color(&d, 1, 1), [0, 0, 0, 255]);
    }
}
