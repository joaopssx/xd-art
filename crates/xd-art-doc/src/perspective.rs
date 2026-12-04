//! Perspective guides: lines that meet at one or two vanishing points, or a horizon
//! alone, saved with the document like the guides and the grid. They never change a
//! pixel; strokes can be snapped to them (`xd_art_paint::perspective`).
//!
//! Points are in sprite pixels and may lie outside the canvas, which is usual for two
//! point perspective.

use crate::sprite::Sprite;

/// How many vanishing points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// One vanishing point; lines across and up and down stay straight.
    #[default]
    One,
    /// Two vanishing points on the horizon; lines up and down stay straight.
    Two,
    /// The horizon only, a level line to draw against.
    Horizon,
}

/// The perspective guides of a document.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Perspective {
    /// One or two points, or the horizon only.
    pub mode: Mode,
    /// The first vanishing point.
    pub a: (f32, f32),
    /// The second vanishing point (two point mode).
    pub b: (f32, f32),
    /// The horizon's height; the vanishing points sit on it.
    pub horizon: f32,
    /// The guides are drawn over the canvas.
    pub shown: bool,
    /// Lines drawn with the line tool snap to them.
    pub snap: bool,
}

impl Perspective {
    /// Guides for a `w` by `h` canvas: the horizon a third of the way down, one point in
    /// the middle of it, a second one past each side.
    #[must_use]
    pub fn for_canvas(w: u32, h: u32, mode: Mode) -> Self {
        let (w, h) = (w as f32, h as f32);
        let horizon = (h / 3.0).round();
        Self {
            mode,
            a: if mode == Mode::Two {
                (-w * 0.5, horizon)
            } else {
                (w / 2.0, horizon)
            },
            b: (w * 1.5, horizon),
            horizon,
            shown: true,
            snap: true,
        }
    }

    /// The vanishing points in use.
    #[must_use]
    pub fn points(&self) -> Vec<(f32, f32)> {
        match self.mode {
            Mode::One => vec![self.a],
            Mode::Two => vec![self.a, self.b],
            Mode::Horizon => Vec::new(),
        }
    }

    /// Moves the horizon to `y`, the vanishing points with it.
    pub fn set_horizon(&mut self, y: f32) {
        self.horizon = y;
        self.a.1 = y;
        self.b.1 = y;
    }
}

impl Sprite {
    /// The perspective guides, when there are any.
    #[must_use]
    pub fn perspective(&self) -> Option<Perspective> {
        self.s.perspective
    }

    /// Replaces the perspective guides, as one undo step.
    pub fn set_perspective(&mut self, p: Option<Perspective>) {
        if p != self.s.perspective {
            self.change("perspective guides", |this| this.s.perspective = p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn guides_are_an_undo_step_and_follow_the_horizon() {
        let mut s = Sprite::new(30, 30, ColorMode::Rgba).unwrap();
        assert!(s.perspective().is_none());
        let mut p = Perspective::for_canvas(30, 30, Mode::Two);
        assert_eq!(p.points().len(), 2);
        p.set_horizon(5.0);
        assert_eq!((p.a.1, p.b.1), (5.0, 5.0));
        s.set_perspective(Some(p));
        assert_eq!(s.perspective(), Some(p));
        s.undo();
        assert!(s.perspective().is_none());
        assert!(
            Perspective::for_canvas(30, 30, Mode::Horizon)
                .points()
                .is_empty()
        );
    }
}
