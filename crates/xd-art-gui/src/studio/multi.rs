//! Tools that take more than one press: polygon and curve, plus the freehand outline.
//!
//! - Polygon: each click adds a corner; clicking the first corner again or pressing
//!   Enter draws it. Before that, dragging an existing corner moves it, and Backspace
//!   takes back the last corner (the last one gone, the polygon is dropped).
//! - Curve: the first drag sets the two ends; after that, dragging near an end or a
//!   control point moves it, and Enter draws the curve.
//! - Outline: drawn freehand while the button is held, closed and filled on release.
//!
//! Until they are drawn, these are only previews over the canvas.

use xd_art_doc::image::Rect;
use xd_art_paint::curve::bezier;
use xd_art_paint::polygon::{Rule, hit, polygon, polygon_with};
use xd_art_paint::stroke::{Options, Stroke};

use super::session::Session;

/// A polygon or freehand outline in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Poly {
    /// The corners so far.
    pub corners: Vec<(i32, i32)>,
    /// Where the pointer is, shown as the next corner.
    pub hover: Option<(i32, i32)>,
    /// Filled or outlined.
    pub filled: bool,
    /// How a filled polygon that crosses itself is filled.
    pub rule: Rule,
    /// The corner being dragged.
    pub moving: Option<usize>,
    /// Stroke options for drawing it.
    pub opts: Options,
}

/// What a press on a polygon did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Added a corner or picked one up.
    Edit,
    /// Clicked the first corner: draw it.
    Close,
}

impl Poly {
    /// An empty polygon.
    pub fn new(filled: bool, opts: Options) -> Self {
        Self {
            corners: Vec::new(),
            hover: None,
            filled,
            rule: Rule::EvenOdd,
            moving: None,
            opts,
        }
    }

    /// Takes back the last corner; returns whether any are left.
    pub fn back(&mut self) -> bool {
        self.corners.pop();
        self.moving = None;
        !self.corners.is_empty()
    }

    /// A press at `p`; `reach` is how close, in sprite pixels, counts as on a corner.
    pub fn press(&mut self, p: (i32, i32), reach: i32) -> Press {
        match hit(&self.corners, p, reach) {
            Some(0) if self.corners.len() >= 3 => Press::Close,
            Some(i) => {
                self.moving = Some(i);
                Press::Edit
            }
            None => {
                self.corners.push(p);
                Press::Edit
            }
        }
    }

    /// The pointer moved, with the button held or not.
    pub fn moved(&mut self, p: (i32, i32)) {
        match self.moving {
            Some(i) => self.corners[i] = p,
            None => self.hover = Some(p),
        }
    }

    /// The pixels it would set. While open, the outline runs to the pointer.
    pub fn preview(&self) -> Vec<(i32, i32)> {
        let mut c = self.corners.clone();
        c.extend(self.hover);
        polygon_with(&c, self.filled && c.len() >= 3, self.rule)
    }

    /// Draws it on `doc` as one undo step.
    pub fn commit(&self, doc: &mut Session, label: &str) -> Result<Rect, String> {
        let px = polygon_with(&self.corners, self.filled, self.rule);
        draw(doc, &self.opts, label, &px, !self.filled)
    }
}

fn draw(
    doc: &mut Session,
    opts: &Options,
    label: &str,
    px: &[(i32, i32)],
    brush: bool,
) -> Result<Rect, String> {
    let layer = doc.layer.ok_or("no layer to draw on")?;
    let mut st =
        Stroke::begin(&mut doc.sprite, layer, doc.frame, opts, label).map_err(|e| e.to_string())?;
    if brush {
        st.stamp(&mut doc.sprite, px);
    } else {
        st.pixels(&mut doc.sprite, px);
    }
    Ok(st.end(&mut doc.sprite))
}

/// A freehand outline: the path while drawing, filled on release.
pub fn outline_commit(
    doc: &mut Session,
    opts: &Options,
    path: &[(i32, i32)],
) -> Result<Rect, String> {
    draw(doc, opts, "filled outline", &polygon(path, true), false)
}

/// A curve in progress: ends `a`, `b` and controls `c1`, `c2`.
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    /// Ends and controls, in the order a, c1, c2, b.
    pub points: [(i32, i32); 4],
    /// Which point is being dragged.
    pub moving: Option<usize>,
    /// Whether the ends are set and the controls are being edited.
    pub shaping: bool,
    /// Stroke options for drawing it.
    pub opts: Options,
}

impl Curve {
    /// A curve whose first end is at `p`.
    pub fn new(p: (i32, i32), opts: Options) -> Self {
        Self {
            points: [p; 4],
            moving: Some(3),
            shaping: false,
            opts,
        }
    }

    /// A press while shaping: picks up the closest point within `reach`.
    pub fn press(&mut self, p: (i32, i32), reach: i32) {
        self.moving = hit(&self.points, p, reach);
    }

    /// The pointer moved with the button held.
    pub fn moved(&mut self, p: (i32, i32)) {
        match (self.moving, self.shaping) {
            // Setting the ends: the controls follow at the thirds of the line.
            (Some(3), false) => {
                let a = self.points[0];
                self.points = [a, third(a, p, 1), third(a, p, 2), p];
            }
            (Some(i), _) => self.points[i] = p,
            (None, _) => {}
        }
    }

    /// The button went up: after the first drag, the controls can be shaped.
    pub fn released(&mut self) {
        self.moving = None;
        self.shaping = true;
    }

    /// The pixels it would set.
    pub fn preview(&self) -> Vec<(i32, i32)> {
        let [a, c1, c2, b] = self.points;
        let mask = self.opts.brush.mask();
        let mut px: Vec<(i32, i32)> = bezier(a, c1, c2, b)
            .into_iter()
            .flat_map(|(x, y)| mask.at(x, y).collect::<Vec<_>>())
            .collect();
        px.sort_unstable();
        px.dedup();
        px
    }

    /// Draws it on `doc` as one undo step.
    pub fn commit(&self, doc: &mut Session) -> Result<Rect, String> {
        let [a, c1, c2, b] = self.points;
        draw(doc, &self.opts, "curve", &bezier(a, c1, c2, b), true)
    }
}

fn third(a: (i32, i32), b: (i32, i32), k: i32) -> (i32, i32) {
    (a.0 + (b.0 - a.0) * k / 3, a.1 + (b.1 - a.1) * k / 3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::input::tests::{color, doc};
    use crate::studio::input::{Button, Tools};

    fn opts(d: &Session) -> Options {
        Tools::default().options(d, Button::Primary)
    }

    #[test]
    fn polygons_close_on_the_first_corner_and_corners_move() {
        let mut d = doc();
        let mut p = Poly::new(true, opts(&d));
        for c in [(1, 1), (10, 1), (10, 10)] {
            assert_eq!(p.press(c, 1), Press::Edit);
        }
        assert_eq!(p.press((10, 9), 1), Press::Edit, "picked up a corner");
        p.moved((12, 12));
        p.moving = None;
        assert_eq!(p.corners[2], (12, 12));
        assert_eq!(p.press((2, 2), 1), Press::Close);
        p.commit(&mut d, "polygon").unwrap();
        assert_eq!(color(&d, 9, 5), [0, 0, 0, 255]);
        assert_eq!(color(&d, 2, 9), [0, 0, 0, 0]);
    }

    #[test]
    fn backspace_takes_back_corners() {
        let d = doc();
        let mut p = Poly::new(true, opts(&d));
        for c in [(1, 1), (10, 1), (10, 10)] {
            p.press(c, 1);
        }
        assert!(p.back());
        assert_eq!(p.corners, [(1, 1), (10, 1)]);
        assert!(p.back());
        assert!(!p.back(), "none left");
        assert!(!p.back(), "and again is harmless");
    }

    #[test]
    fn curves_take_ends_then_controls() {
        let mut d = doc();
        let mut c = Curve::new((0, 8), opts(&d));
        c.moved((15, 8));
        assert_eq!(c.points, [(0, 8), (5, 8), (10, 8), (15, 8)]);
        c.released();
        c.press((5, 8), 1);
        c.moved((5, 0));
        c.released();
        c.press((10, 8), 1);
        c.moved((10, 0));
        assert!(!c.preview().contains(&(7, 8)), "the middle is pulled up");
        c.commit(&mut d).unwrap();
        assert_eq!(color(&d, 0, 8), [0, 0, 0, 255]);
        assert_eq!(color(&d, 15, 8), [0, 0, 0, 255]);
    }

    #[test]
    fn outlines_fill_on_release() {
        let mut d = doc();
        let path = [(2, 2), (8, 2), (8, 8), (2, 8)];
        let o = opts(&d);
        outline_commit(&mut d, &o, &path).unwrap();
        assert_eq!(color(&d, 5, 5), [0, 0, 0, 255]);
    }
}
