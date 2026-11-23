//! Symmetry: every pixel a tool draws is also drawn at its mirror images.
//!
//! Symmetry is applied inside [`crate::stroke::Stroke`], after a tool has worked out its
//! pixels, so every tool that draws through a stroke gets it: pencil, shapes, fills,
//! gradients, spray.
//!
//! Axes sit on pixel edges or pixel centers. Positions are kept doubled (`2 * x`) so
//! both are whole numbers: an axis at doubled position 8 runs along the edge between
//! pixels 3 and 4, one at 9 through the middle of pixel 4.

/// Which mirrors are on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// No symmetry.
    #[default]
    Off,
    /// Mirrored left to right, across a vertical axis.
    Horizontal,
    /// Mirrored top to bottom, across a horizontal axis.
    Vertical,
    /// Both, so four copies.
    Both,
    /// Turned around the center, this many copies in all (2 to 32).
    Radial(u8),
}

/// Symmetry settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Symmetry {
    /// Which mirrors.
    pub mode: Mode,
    /// The axes, doubled: the vertical axis at `x / 2`, the horizontal one at `y / 2`,
    /// and the center of radial symmetry where they cross.
    pub axis: (i32, i32),
}

impl Symmetry {
    /// `mode` with its axes through the middle of a `w` by `h` sprite.
    #[must_use]
    pub fn centered(mode: Mode, w: u32, h: u32) -> Self {
        Self {
            mode,
            axis: (w as i32, h as i32),
        }
    }

    /// `mode` with its axes through sprite position `p` (with fractions), on the
    /// nearest pixel edge or center: for putting them where the view is looking.
    #[must_use]
    pub fn around(mode: Mode, p: (f32, f32)) -> Self {
        Self {
            mode,
            axis: ((2.0 * p.0).round() as i32, (2.0 * p.1).round() as i32),
        }
    }

    /// `p` and its mirror images, without repeats.
    #[must_use]
    pub fn points(&self, p: (i32, i32)) -> Vec<(i32, i32)> {
        let (ax, ay) = self.axis;
        let fx = |x: i32| ax - 1 - x;
        let fy = |y: i32| ay - 1 - y;
        let mut out = match self.mode {
            Mode::Off => return vec![p],
            Mode::Horizontal => vec![p, (fx(p.0), p.1)],
            Mode::Vertical => vec![p, (p.0, fy(p.1))],
            Mode::Both => vec![p, (fx(p.0), p.1), (p.0, fy(p.1)), (fx(p.0), fy(p.1))],
            Mode::Radial(n) => {
                let n = n.clamp(2, 32);
                // Pixel centers relative to the center, turned in n equal steps.
                let (cx, cy) = (f64::from(ax) / 2.0, f64::from(ay) / 2.0);
                let (dx, dy) = (f64::from(p.0) + 0.5 - cx, f64::from(p.1) + 0.5 - cy);
                (0..n)
                    .map(|k| {
                        let a = f64::from(k) * std::f64::consts::TAU / f64::from(n);
                        let (s, c) = a.sin_cos();
                        let x = cx + dx * c - dy * s - 0.5;
                        let y = cy + dx * s + dy * c - 0.5;
                        (x.round() as i32, y.round() as i32)
                    })
                    .collect()
            }
        };
        out.sort_unstable();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrors_across_edges_and_centers() {
        let edge = Symmetry::centered(Mode::Horizontal, 8, 8);
        assert_eq!(edge.points((1, 2)), [(1, 2), (6, 2)]);
        let center = Symmetry {
            mode: Mode::Horizontal,
            axis: (9, 0),
        };
        assert_eq!(center.points((2, 0)), [(2, 0), (6, 0)]);
        assert_eq!(center.points((4, 0)), [(4, 0)], "on the axis");
        let both = Symmetry::centered(Mode::Both, 4, 4);
        assert_eq!(both.points((0, 0)), [(0, 0), (0, 3), (3, 0), (3, 3)]);
        assert_eq!(Symmetry::default().points((5, 5)), [(5, 5)]);
    }

    #[test]
    fn axes_go_through_the_nearest_edge_or_center() {
        assert_eq!(Symmetry::around(Mode::Both, (4.1, 7.6)).axis, (8, 15));
        assert_eq!(Symmetry::around(Mode::Both, (4.3, -1.0)).axis, (9, -2));
    }

    #[test]
    fn two_and_four_radial_copies_turn_pixels_exactly() {
        // On an even and an odd square, around its middle.
        for side in [8u32, 9] {
            let s = side as i32;
            let two = Symmetry::centered(Mode::Radial(2), side, side);
            let four = Symmetry::centered(Mode::Radial(4), side, side);
            let mut hit = std::collections::HashSet::new();
            for y in 0..s {
                for x in 0..s {
                    let half = two.points((x, y));
                    assert!(
                        half.contains(&(s - 1 - x, s - 1 - y)),
                        "half turn of {x},{y}"
                    );
                    let quarter = four.points((x, y));
                    // A quarter turn about the middle: (x, y) goes to (s-1-y, x).
                    assert!(quarter.contains(&(s - 1 - y, x)), "quarter turn of {x},{y}");
                    assert!(
                        quarter
                            .iter()
                            .all(|&(a, b)| (0..s).contains(&a) && (0..s).contains(&b))
                    );
                    hit.extend(quarter);
                }
            }
            assert_eq!(
                hit.len(),
                (s * s) as usize,
                "every pixel is some pixel's turn"
            );
        }
    }

    #[test]
    fn a_mirrored_stroke_is_an_exact_mirror_image_in_one_step() {
        use crate::stroke::{Options, Stroke};
        use xd_art_doc::color::{ColorMode, pack};
        use xd_art_doc::sprite::Sprite;
        // An even width (axis on an edge) and an odd one (axis through a column).
        for w in [12u32, 13] {
            for mode in [Mode::Horizontal, Mode::Vertical, Mode::Both] {
                let mut s = Sprite::new(w, 9, ColorMode::Rgba).unwrap();
                let l = s.image_layers()[0];
                let opts = Options {
                    color: pack([200, 40, 10, 255]),
                    symmetry: Symmetry::centered(mode, w, 9),
                    ..Options::default()
                };
                let steps = s.history().done().count();
                let mut st = Stroke::begin(&mut s, l, 0, &opts, "pencil").unwrap();
                for p in [(1, 1), (3, 2), (4, 6), (2, 7), (5, 8)] {
                    st.to(&mut s, p);
                }
                st.end(&mut s);
                assert_eq!(
                    s.history().done().count(),
                    steps + 1,
                    "one step, not one per copy"
                );
                let img = crate::compose::frame_image(&s, 0);
                let check = |flip: bool| {
                    let m = img.flipped(flip);
                    assert_eq!(m.bytes(), img.bytes(), "w {w} {mode:?} flipped {flip}");
                };
                match mode {
                    Mode::Horizontal => check(true),
                    Mode::Vertical => check(false),
                    _ => {
                        check(true);
                        check(false);
                    }
                }
                assert!(img.pixels().any(|v| v != 0), "something was drawn");
            }
        }
    }

    #[test]
    fn radial_copies() {
        let r = Symmetry::centered(Mode::Radial(4), 8, 8);
        assert_eq!(r.points((1, 1)), [(1, 1), (1, 6), (6, 1), (6, 6)]);
        let six = Symmetry::centered(Mode::Radial(6), 32, 32);
        assert_eq!(six.points((16, 2)).len(), 6);
    }
}
