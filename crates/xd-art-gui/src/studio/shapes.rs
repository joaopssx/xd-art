//! Shapes being dragged: line, rectangle, ellipse.
//!
//! While the button is held the shape is only a preview: the pixels it would set are
//! drawn over the canvas and the document is untouched. The release draws it, as one
//! undo step, with the brush (outlines) or pixel by pixel (filled shapes).

use xd_art_doc::image::Rect;
use xd_art_paint::line::{line, snap_to};
use xd_art_paint::shape::{drag, ellipse, rect};
use xd_art_paint::stroke::{Options, Stroke};

use super::input::Pointer;
use super::session::Session;

/// What is being dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A straight line.
    Line,
    /// A rectangle.
    Rect,
    /// An ellipse.
    Ellipse,
}

impl Kind {
    /// The undo step's name.
    pub fn label(self) -> &'static str {
        match self {
            Self::Line => "line",
            Self::Rect => "rectangle",
            Self::Ellipse => "ellipse",
        }
    }
}

/// A shape drag in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Drag {
    /// The shape.
    pub kind: Kind,
    /// Where the press was.
    pub start: (i32, i32),
    /// Where the pointer is now.
    pub end: (i32, i32),
    /// Shift: square shapes, snapped line angles.
    pub lock: bool,
    /// Alt: the press is the center.
    pub centered: bool,
    /// Filled rather than outlined (rectangles and ellipses).
    pub filled: bool,
    /// Corner radius of rectangles.
    pub radius: u32,
    /// Stroke options for drawing it.
    pub opts: Options,
    /// The angles a locked line snaps to (see `line::snap_to`).
    pub angles: Vec<f64>,
    /// Perspective guides lines follow when not locked.
    pub perspective: Option<xd_art_doc::perspective::Perspective>,
}

impl Drag {
    /// A drag starting at `p`.
    pub fn new(kind: Kind, p: Pointer, filled: bool, radius: u32, opts: Options) -> Self {
        Self {
            kind,
            start: p.pixel(),
            end: p.pixel(),
            lock: p.shift,
            centered: p.alt,
            filled,
            radius,
            opts,
            angles: xd_art_paint::line::ANGLES.to_vec(),
            perspective: None,
        }
    }

    /// The end with the lock applied.
    fn snapped(&self) -> (i32, i32) {
        snap_to(self.start, self.end, &self.angles)
    }

    /// The end of a line as it will be drawn: locked to the angles with Shift, else
    /// following the perspective guides when there are any.
    fn line_end(&self) -> (i32, i32) {
        match (self.lock, &self.perspective) {
            (true, _) => self.snapped(),
            (false, Some(p)) => xd_art_paint::perspective::snap(p, self.start, self.end),
            (false, None) => self.end,
        }
    }

    /// Follows the pointer.
    pub fn update(&mut self, p: Pointer) {
        self.end = p.pixel();
        self.lock = p.shift;
        self.centered = p.alt;
    }

    /// Moves the whole shape by `(dx, dy)`, for Space while dragging.
    pub fn shift(&mut self, dx: i32, dy: i32) {
        self.start = (self.start.0 + dx, self.start.1 + dy);
        self.end = (self.end.0 + dx, self.end.1 + dy);
    }

    fn area(&self) -> Rect {
        drag(self.start, self.end, self.lock, self.centered)
    }

    /// The line being dragged, its end snapped as it will be drawn; `None` for boxes.
    #[must_use]
    pub fn line_ends(&self) -> Option<((i32, i32), (i32, i32))> {
        (self.kind == Kind::Line).then(|| (self.start, self.line_end()))
    }

    /// What the shape measures, for the status bar: a line's pixel count, its run and
    /// rise and its angle in degrees (counterclockwise from the right, up being
    /// positive); a box's width and height.
    #[must_use]
    pub fn measure(&self) -> String {
        match self.kind {
            Kind::Line => {
                let end = self.line_end();
                let r = xd_art_paint::line::readout(self.start, end);
                xd_art_text::fill(
                    xd_art_text::tr("{0} px, {1} by {2}, {3} degrees"),
                    &[&r.pixels, &r.run, &-r.rise, &format!("{:.1}", r.degrees)],
                )
            }
            Kind::Rect | Kind::Ellipse => {
                let r = self.area();
                xd_art_text::fill(xd_art_text::tr("{0} x {1}"), &[&r.w, &r.h])
            }
        }
    }

    /// The points of the shape: an outline to stamp the brush on, or (second value
    /// true) the exact pixels of a filled shape.
    pub fn points(&self) -> (Vec<(i32, i32)>, bool) {
        match self.kind {
            Kind::Line => {
                let end = self.line_end();
                (line(self.start, end), false)
            }
            Kind::Rect => (rect(self.area(), self.filled, self.radius), self.filled),
            Kind::Ellipse => (ellipse(self.area(), self.filled), self.filled),
        }
    }

    /// The pixels the shape would set, for the preview.
    pub fn preview(&self) -> Vec<(i32, i32)> {
        let (pts, exact) = self.points();
        if exact {
            return pts;
        }
        let mask = self.opts.brush.mask();
        let mut px: Vec<(i32, i32)> = pts
            .iter()
            .flat_map(|&(x, y)| mask.at(x, y).collect::<Vec<_>>())
            .collect();
        px.sort_unstable();
        px.dedup();
        px
    }

    /// Draws the shape on `doc` as one undo step; returns the area changed.
    pub fn commit(&self, doc: &mut Session, label: &str) -> Result<Rect, String> {
        let layer = doc.layer.ok_or("no layer to draw on")?;
        let mut st = Stroke::begin(&mut doc.sprite, layer, doc.frame, &self.opts, label)
            .map_err(|e| e.to_string())?;
        let (pts, exact) = self.points();
        if exact {
            st.pixels(&mut doc.sprite, &pts);
        } else {
            st.stamp(&mut doc.sprite, &pts);
        }
        Ok(st.end(&mut doc.sprite))
    }
}

/// Joins pixels into horizontal runs `(x, y, length)`, so a preview is a few quads
/// instead of one per pixel.
#[must_use]
pub fn runs(px: &[(i32, i32)]) -> Vec<(i32, i32, i32)> {
    let mut sorted: Vec<(i32, i32)> = px.iter().map(|&(x, y)| (y, x)).collect();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out: Vec<(i32, i32, i32)> = Vec::new();
    for (y, x) in sorted {
        match out.last_mut() {
            Some(r) if r.1 == y && r.0 + r.2 == x => r.2 += 1,
            _ => out.push((x, y, 1)),
        }
    }
    out
}

#[cfg(test)]
mod tests {

    #[test]
    fn measures_lines_and_boxes() {
        let p = |x: f32, y: f32| Pointer {
            at: (x, y),
            ..Pointer::default()
        };
        let mut d = Drag::new(Kind::Line, p(0.0, 0.0), false, 0, Options::default());
        d.update(p(4.0, -4.0));
        assert_eq!(d.measure(), "5 px, 4 by -4, 45.0 degrees");
        d.update(p(9.0, -1.0));
        d.lock = true;
        assert_eq!(d.measure(), "10 px, 9 by 0, 0.0 degrees", "snapped");
        let mut b = Drag::new(Kind::Rect, p(1.0, 1.0), false, 0, Options::default());
        b.update(p(4.0, 2.0));
        assert_eq!(b.measure(), "4 x 2");
    }
    use super::*;
    use crate::studio::input::tests::{at, color, doc};

    #[test]
    fn previews_do_not_touch_the_document() {
        let mut d = doc();
        let opts = crate::studio::input::Tools::default()
            .options(&d, crate::studio::input::Button::Primary);
        let mut s = Drag::new(Kind::Rect, at(1.0, 1.0), false, 0, opts);
        s.update(at(4.0, 3.0));
        assert_eq!(s.preview().len(), 10);
        assert_eq!(color(&d, 1, 1), [0, 0, 0, 0]);
        s.commit(&mut d, "rectangle").unwrap();
        assert_eq!(color(&d, 1, 1), [0, 0, 0, 255]);
        assert_eq!(color(&d, 2, 2), [0, 0, 0, 0], "outline only");
        assert_eq!(d.sprite.history().done().count(), 1);
    }

    #[test]
    fn locks_and_centers() {
        let d = doc();
        let opts = crate::studio::input::Tools::default()
            .options(&d, crate::studio::input::Button::Primary);
        let mut l = Drag::new(Kind::Line, at(0.0, 0.0), false, 0, opts.clone());
        l.update(Pointer {
            shift: true,
            ..at(10.0, 1.0)
        });
        assert_eq!(l.points().0.last(), Some(&(10, 0)));
        let mut e = Drag::new(Kind::Ellipse, at(5.0, 5.0), true, 0, opts);
        e.update(Pointer {
            alt: true,
            ..at(7.0, 6.0)
        });
        let px = e.points().0;
        assert!(px.contains(&(3, 5)) && px.contains(&(7, 5)) && !px.contains(&(2, 5)));
    }

    #[test]
    fn runs_join_neighbours() {
        assert_eq!(
            runs(&[(3, 1), (1, 1), (2, 1), (5, 1), (0, 2)]),
            [(1, 1, 3), (5, 1, 1), (0, 2, 1)]
        );
    }
}
