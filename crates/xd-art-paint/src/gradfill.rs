//! Filling with a keyed gradient (`xd_art_core::gradient`) in one of three shapes.
//!
//! Every pixel's center gets a position from 0 to 1 along the shape, and the gradient
//! gives its color there:
//!
//! - linear: from the start point (0) to the end point (1), constant across;
//! - radial: from the center (0) out to an ellipse with the two radii (1);
//! - conic: round the center, from the start angle (0) once round (1), counter-
//!   clockwise or clockwise.
//!
//! Points are in sprite pixels, angles in degrees with 0 pointing right and growing
//! counterclockwise, as on paper.

use xd_art_core::gradient::Gradient;
use xd_art_doc::color::{ColorMode, pack};
use xd_art_doc::image::Image;

use crate::Result;

/// The shape of a gradient fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// From `from` to `to`.
    Linear {
        /// Where the gradient starts.
        from: (f32, f32),
        /// Where it ends.
        to: (f32, f32),
    },
    /// Rings round `center`, reaching the end at `radius` across and down.
    Radial {
        /// The middle.
        center: (f32, f32),
        /// The radii across and down; equal for a circle.
        radius: (f32, f32),
    },
    /// Round `center` from angle `start`.
    Conic {
        /// The middle.
        center: (f32, f32),
        /// Where the gradient starts, degrees.
        start: f32,
        /// Going clockwise instead of counterclockwise.
        clockwise: bool,
    },
}

impl Shape {
    /// The position of the point `(x, y)` along the shape, not yet brought into
    /// `0..=1` (repeating shapes need the part outside).
    #[must_use]
    pub fn position(&self, x: f32, y: f32) -> f32 {
        match *self {
            Self::Linear { from, to } => {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let len2 = dx * dx + dy * dy;
                if len2 <= f32::EPSILON {
                    return 0.0;
                }
                ((x - from.0) * dx + (y - from.1) * dy) / len2
            }
            Self::Radial { center, radius } => {
                let (rx, ry) = (radius.0.max(1e-3), radius.1.max(1e-3));
                (((x - center.0) / rx).powi(2) + ((y - center.1) / ry).powi(2)).sqrt()
            }
            Self::Conic {
                center,
                start,
                clockwise,
            } => {
                // Screen y grows down, so up on paper is minus y here.
                let a = (center.1 - y).atan2(x - center.0).to_degrees();
                let turn = (a - start).rem_euclid(360.0) / 360.0;
                if clockwise && turn > 0.0 {
                    1.0 - turn
                } else {
                    turn
                }
            }
        }
    }
}

/// A picture `w` by `h` filled with `g` in `shape`, positions outside `0..=1` held at
/// the ends.
///
/// # Errors
///
/// The size is refused.
pub fn paint(w: u32, h: u32, g: &Gradient, shape: &Shape) -> Result<Image> {
    let mut out = Image::new(w, h, ColorMode::Rgba)?;
    for y in 0..h {
        for x in 0..w {
            let t = shape.position(x as f32 + 0.5, y as f32 + 0.5);
            out.set(x as i32, y as i32, pack(g.at(t.clamp(0.0, 1.0))));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::gradient::Key;

    fn bw() -> Gradient {
        Gradient::new(vec![
            Key::new(0.0, [0, 0, 0, 255]),
            Key::new(1.0, [255, 255, 255, 255]),
        ])
    }

    #[test]
    fn linear_runs_from_start_to_end_and_holds_outside() {
        let s = Shape::Linear {
            from: (0.0, 0.0),
            to: (10.0, 0.0),
        };
        assert_eq!(s.position(5.0, 7.0), 0.5, "constant across");
        assert_eq!(s.position(-5.0, 0.0), -0.5);
        let img = paint(12, 1, &bw(), &s).unwrap();
        assert_eq!(img.at(0, 0) & 0xff, 13);
        assert_eq!(img.at(11, 0), pack([255; 4]), "past the end holds the end");
    }

    #[test]
    fn radial_and_elliptical_rings() {
        let circle = Shape::Radial {
            center: (5.0, 5.0),
            radius: (5.0, 5.0),
        };
        assert_eq!(circle.position(5.0, 5.0), 0.0);
        assert!((circle.position(10.0, 5.0) - 1.0).abs() < 1e-6);
        let wide = Shape::Radial {
            center: (0.0, 0.0),
            radius: (10.0, 2.0),
        };
        assert!(
            (wide.position(10.0, 0.0) - wide.position(0.0, 2.0)).abs() < 1e-6,
            "an ellipse"
        );
    }

    #[test]
    fn conic_goes_round_either_way() {
        let ccw = Shape::Conic {
            center: (0.0, 0.0),
            start: 0.0,
            clockwise: false,
        };
        assert!(
            (ccw.position(0.0, -1.0) - 0.25).abs() < 1e-6,
            "up is a quarter turn"
        );
        let cw = Shape::Conic {
            center: (0.0, 0.0),
            start: 0.0,
            clockwise: true,
        };
        assert!((cw.position(0.0, -1.0) - 0.75).abs() < 1e-6);
        let turned = Shape::Conic {
            center: (0.0, 0.0),
            start: 90.0,
            clockwise: false,
        };
        assert!(
            turned.position(0.0, -1.0).abs() < 1e-6,
            "starts where it says"
        );
    }
}
