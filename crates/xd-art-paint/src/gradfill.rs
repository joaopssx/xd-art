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

/// What happens past the ends of the shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Repeat {
    /// The end colors hold.
    #[default]
    None,
    /// The gradient starts again.
    Repeat,
    /// The gradient goes back and forth.
    Mirror,
}

impl Repeat {
    /// `t` brought into `0..=1` as this says.
    #[must_use]
    pub fn wrap(self, t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        match self {
            Self::None => t.clamp(0.0, 1.0),
            Self::Repeat => t.rem_euclid(1.0),
            Self::Mirror => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 { 2.0 - m } else { m }
            }
        }
    }
}

/// A gradient fill: the shape, what happens past its ends, bands and dithering.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fill {
    /// The shape.
    pub shape: Shape,
    /// Past the ends.
    pub repeat: Repeat,
    /// Flat bands, 0 or 1 for a smooth gradient.
    pub steps: u16,
    /// How neighbouring bands mix: none, a Bayer matrix or seeded noise (other kinds
    /// read as none). Only with bands.
    pub dither: crate::reduce::Dither,
    /// How far the dither reaches into a band, 0 to 1.
    pub intensity: f32,
}

impl Fill {
    /// A smooth fill in `shape` with nothing else.
    #[must_use]
    pub fn plain(shape: Shape) -> Self {
        Self {
            shape,
            repeat: Repeat::None,
            steps: 0,
            dither: crate::reduce::Dither::None,
            intensity: 1.0,
        }
    }

    /// The position along the gradient for the pixel at `(x, y)`, after repeating,
    /// banding and dithering.
    #[must_use]
    pub fn position(&self, x: u32, y: u32, matrix: &[f32], side: usize) -> f32 {
        let t = self
            .repeat
            .wrap(self.shape.position(x as f32 + 0.5, y as f32 + 0.5));
        if self.steps < 2 {
            return t;
        }
        let last = f32::from(self.steps - 1);
        let scaled = t * last;
        let low = scaled.floor();
        let frac = scaled - low;
        let thr = match self.dither {
            crate::reduce::Dither::Bayer(_) if side > 0 => {
                matrix[(y as usize % side) * side + x as usize % side]
            }
            crate::reduce::Dither::Random(seed) => noise(seed, x, y),
            _ => 0.5,
        };
        let k = self.intensity.clamp(0.0, 1.0);
        let up = frac > 0.5 + (thr - 0.5) * k;
        ((low + f32::from(u8::from(up))) / last).min(1.0)
    }
}

/// A seeded value from 0 to 1 for a pixel.
fn noise(seed: u64, x: u32, y: u32) -> f32 {
    let mut h = seed ^ (u64::from(x) << 32 | u64::from(y)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// The Bayer thresholds for `d`, 0 to 1 and centered in their cells, with the side.
fn matrix(d: crate::reduce::Dither) -> (Vec<f32>, usize) {
    match d {
        crate::reduce::Dither::Bayer(n) => {
            let side = usize::from(n.clamp(2, 8)).next_power_of_two();
            let cells = (side * side) as f32;
            (
                crate::reduce::bayer(side)
                    .into_iter()
                    .map(|v| (v as f32 + 0.5) / cells)
                    .collect(),
                side,
            )
        }
        _ => (Vec::new(), 0),
    }
}

/// A picture `w` by `h` filled with `g` as `fill` says.
///
/// # Errors
///
/// The size is refused.
pub fn paint_fill(w: u32, h: u32, g: &Gradient, fill: &Fill) -> Result<Image> {
    let mut out = Image::new(w, h, ColorMode::Rgba)?;
    let (m, side) = matrix(fill.dither);
    for y in 0..h {
        for x in 0..w {
            out.set(
                x as i32,
                y as i32,
                pack(g.at(fill.position(x, y, &m, side))),
            );
        }
    }
    Ok(out)
}

/// Writes `img` (the canvas's size) onto `layer` in `frame`, or onto a new layer
/// called `name` above `above` when `layer` is `None`, only inside the selection
/// when there is one, as one undo step called "gradient fill". Returns the layer.
///
/// # Errors
///
/// `img` is not the canvas's size, the layer cannot be drawn on, or a frame past the
/// end; nothing changes then.
pub fn put(
    s: &mut xd_art_doc::sprite::Sprite,
    img: &Image,
    layer: Option<xd_art_doc::layer::LayerId>,
    above: Option<xd_art_doc::layer::LayerId>,
    frame: usize,
    name: &str,
) -> Result<xd_art_doc::layer::LayerId> {
    use xd_art_doc::image::Rect;
    use xd_art_doc::layer::Kind;
    let (w, h) = s.size();
    let invalid = |m| crate::Error::Doc(xd_art_doc::Error::Invalid(m));
    if (img.width(), img.height()) != (w, h) {
        return Err(invalid("the fill is not the canvas's size"));
    }
    if frame >= s.frame_count() {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(frame)));
    }
    if let Some(l) = layer
        && !s
            .layer(l)
            .is_some_and(|x| x.kind == Kind::Image && !x.locked)
    {
        return Err(invalid("layer to draw on"));
    }
    s.begin("gradient fill");
    let r = (|| {
        let layer = if let Some(l) = layer {
            l
        } else {
            let parent = above.and_then(|l| s.layer(l)).and_then(|l| l.parent);
            let at = above
                .and_then(|a| s.children(parent).iter().position(|&c| c == a))
                .map_or_else(|| s.children(parent).len(), |i| i + 1);
            s.add_layer(name, parent, at)?
        };
        let pixels: Vec<(i32, i32, u32)> = (0..h as i32)
            .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| s.selection().is_none_or(|m| m.contains(x, y)))
            .map(|(x, y)| {
                (
                    x,
                    y,
                    s.value(xd_art_doc::color::unpack(img.at(x as u32, y as u32))),
                )
            })
            .collect();
        let id = s.ensure_cel(layer, frame, Rect::new(0, 0, w, h))?;
        if let Some(at) = s.cel(layer, frame).copied()
            && let Some(cel) = s.edit(id, Rect::new(-at.x, -at.y, w, h))
        {
            for &(x, y, v) in &pixels {
                cel.set(x - at.x, y - at.y, v);
            }
        }
        Ok(layer)
    })();
    match r {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    r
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

    #[test]
    fn repeats_bands_and_dither() {
        assert_eq!(Repeat::Repeat.wrap(1.25), 0.25);
        assert_eq!(Repeat::Mirror.wrap(1.25), 0.75);
        assert_eq!(Repeat::None.wrap(-2.0), 0.0);
        let shape = Shape::Linear {
            from: (0.0, 0.0),
            to: (16.0, 0.0),
        };
        let banded = Fill {
            steps: 4,
            ..Fill::plain(shape)
        };
        let img = paint_fill(16, 1, &bw(), &banded).unwrap();
        let mut seen: Vec<u32> = img.pixels().collect();
        seen.dedup();
        assert_eq!(seen.len(), 4, "four flat bands");
        let dithered = Fill {
            dither: crate::reduce::Dither::Bayer(4),
            ..banded
        };
        let a = paint_fill(16, 4, &bw(), &dithered).unwrap();
        assert_eq!(
            a,
            paint_fill(16, 4, &bw(), &dithered).unwrap(),
            "the same every time"
        );
        let colors: std::collections::HashSet<u32> = a.pixels().collect();
        assert!(colors.len() <= 4, "still only band colors");
        assert_ne!(
            a,
            paint_fill(16, 4, &bw(), &banded).unwrap(),
            "the edges mix"
        );
    }

    #[test]
    fn put_makes_one_step_on_a_new_layer() {
        let mut s = xd_art_doc::sprite::Sprite::new(4, 4, ColorMode::Rgba).unwrap();
        let below = s.image_layers()[0];
        let img = paint(
            4,
            4,
            &bw(),
            &Shape::Linear {
                from: (0.0, 0.0),
                to: (4.0, 0.0),
            },
        )
        .unwrap();
        let l = put(&mut s, &img, None, Some(below), 0, "gradient").unwrap();
        assert_ne!(l, below);
        assert_eq!(s.image_layers().len(), 2);
        s.undo();
        assert_eq!(s.image_layers().len(), 1, "one undo step");
        assert!(
            put(
                &mut s,
                &paint(
                    3,
                    4,
                    &bw(),
                    &Shape::Linear {
                        from: (0.0, 0.0),
                        to: (1.0, 0.0)
                    }
                )
                .unwrap(),
                None,
                None,
                0,
                "gradient"
            )
            .is_err()
        );
    }
}
