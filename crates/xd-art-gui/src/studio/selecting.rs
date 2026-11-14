//! Selection tools.
//!
//! Shift adds to the selection, Alt takes away, both keep only the overlap; without
//! them the tool's own setting applies (replace by default). The outline of the
//! selection is drawn as a dashed line whose dashes move a step a few times a second,
//! and stand still when transitions are off.

use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::selection::{Mask, Op};
use xd_art_paint::fill::Area;
use xd_art_paint::select::{ellipse, polygon, rect, wand};
use xd_art_paint::shape::drag;

use super::input::Pointer;
use super::session::Session;

/// The shape of a selection being made.
#[derive(Clone, Debug, PartialEq)]
pub enum Making {
    /// A box from `start` to `end`.
    Rect((i32, i32), (i32, i32)),
    /// An ellipse in the box from `start` to `end`.
    Ellipse((i32, i32), (i32, i32)),
    /// A freehand outline.
    Lasso(Vec<(i32, i32)>),
}

/// The operation for a press with these modifiers, or the tool's default.
#[must_use]
pub fn op(p: &Pointer, default: Op) -> Op {
    match (p.shift, p.alt) {
        (true, true) => Op::Intersect,
        (true, false) => Op::Add,
        (false, true) => Op::Subtract,
        (false, false) => default,
    }
}

impl Making {
    /// Follows the pointer.
    pub fn moved(&mut self, p: (i32, i32)) {
        match self {
            Self::Rect(_, end) | Self::Ellipse(_, end) => *end = p,
            Self::Lasso(path) => {
                if path.last() != Some(&p) {
                    path.push(p);
                }
            }
        }
    }

    /// The mask it makes on `doc`.
    pub fn mask(&self, doc: &Session) -> Mask {
        let s = &doc.sprite;
        match self {
            Self::Rect(a, b) => rect(s, drag(*a, *b, false, false)),
            Self::Ellipse(a, b) => ellipse(s, drag(*a, *b, false, false)),
            Self::Lasso(path) => polygon(s, path),
        }
    }

    /// Outline pixels for the preview.
    pub fn preview(&self) -> Vec<(i32, i32)> {
        match self {
            Self::Rect(a, b) => xd_art_paint::shape::rect(drag(*a, *b, false, false), false, 0),
            Self::Ellipse(a, b) => xd_art_paint::shape::ellipse(drag(*a, *b, false, false), false),
            Self::Lasso(path) => xd_art_paint::polygon::polygon(path, false),
        }
    }
}

/// Combines `mask` into the selection of `doc`. Returns the sprite area to redraw (the
/// whole sprite: the outline can change anywhere).
pub fn apply(doc: &mut Session, mask: &Mask, op: Op) -> Rect {
    let (w, h) = doc.sprite.size();
    // A mask the size of the sprite cannot be refused.
    let _ = doc.sprite.select(mask, op);
    Rect::new(0, 0, w, h)
}

/// The magic wand at `p`.
pub fn wand_at(doc: &mut Session, layer: LayerId, area: Area, p: (i32, i32), op: Op) -> Rect {
    let m = wand(&doc.sprite, layer, doc.frame, p, area);
    apply(doc, &m, op)
}

/// The selection outline as dashes in canvas coordinates: `(x, y, w, h, on)`, where
/// `on` picks one of the two dash colors. `phase` moves the dashes along.
#[must_use]
pub fn ants(
    segments: &[super::session::Segment],
    zoom: f32,
    origin: (f32, f32),
    phase: u32,
) -> Vec<(f32, f32, f32, f32, bool)> {
    const DASH: f32 = 4.0;
    let mut out = Vec::new();
    for &((x0, y0), (x1, y1)) in segments {
        let (sx, sy) = (origin.0 + x0 as f32 * zoom, origin.1 + y0 as f32 * zoom);
        let horizontal = y0 == y1;
        let len = if horizontal {
            (x1 - x0) as f32 * zoom
        } else {
            (y1 - y0) as f32 * zoom
        };
        let mut at = 0.0;
        // Dashes are counted from the canvas origin, so neighbouring segments line up.
        let start = if horizontal { sx } else { sy };
        while at < len {
            let pos = start + at;
            let n = ((pos / DASH).floor() as i64 + i64::from(phase)).rem_euclid(2) == 0;
            let next = ((pos / DASH).floor() + 1.0) * DASH - start;
            let piece = (next - at).min(len - at);
            out.push(if horizontal {
                (sx + at, sy, piece, 1.0, n)
            } else {
                (sx, sy + at, 1.0, piece, n)
            });
            at += piece;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::input::tests::{at, doc};

    #[test]
    fn modifiers_pick_the_operation() {
        assert_eq!(op(&at(0.0, 0.0), Op::Replace), Op::Replace);
        assert_eq!(
            op(
                &Pointer {
                    shift: true,
                    ..at(0.0, 0.0)
                },
                Op::Replace
            ),
            Op::Add
        );
        assert_eq!(
            op(
                &Pointer {
                    alt: true,
                    ..at(0.0, 0.0)
                },
                Op::Replace
            ),
            Op::Subtract
        );
        assert_eq!(
            op(
                &Pointer {
                    alt: true,
                    shift: true,
                    ..at(0.0, 0.0)
                },
                Op::Replace
            ),
            Op::Intersect
        );
    }

    #[test]
    fn boxes_and_lassos_select() {
        let mut d = doc();
        let mut m = Making::Rect((2, 2), (2, 2));
        m.moved((5, 4));
        let mask = m.mask(&d);
        apply(&mut d, &mask, Op::Replace);
        assert_eq!(d.sprite.selection().unwrap().count(), 12);
        let mut l = Making::Lasso(vec![(0, 0)]);
        for p in [(6, 0), (6, 6), (0, 6)] {
            l.moved(p);
        }
        let mask = l.mask(&d);
        apply(&mut d, &mask, Op::Subtract);
        assert_eq!(
            d.sprite.selection().map(Mask::count),
            None,
            "all of it was inside the lasso"
        );
    }

    #[test]
    fn dashes_alternate_and_move() {
        let seg = [((0, 0), (2, 0))];
        let a = ants(&seg, 8.0, (0.0, 0.0), 0);
        assert_eq!(a.len(), 4);
        assert!(a[0].4 && !a[1].4);
        let b = ants(&seg, 8.0, (0.0, 0.0), 1);
        assert!(!b[0].4, "the next phase swaps the colors");
        let total: f32 = a.iter().map(|d| d.2).sum();
        assert_eq!(total, 16.0);
    }
}
