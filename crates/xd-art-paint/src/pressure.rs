//! Pressure: how hard each point of a stroke was pressed, and what that does to the
//! brush.
//!
//! A [`Sample`] is a point with an optional pressure from 0 to 1 (none counts as full).
//! A [`Response`] sends pressure through a curve (the same monotone curve as the color
//! curves, input across, output up, on 0 to 255) and then into the brush size, the
//! opacity, or both. [`draw`] draws a whole stroke of samples as one undo step; since
//! the samples hold their pressures, the same samples always draw the same stroke.
//!
//! The framework does not report pen pressure yet (`docs/decisions.md`), so
//! [`from_speed`] makes pressure out of how fast the stroke moves, which works with a
//! mouse: slow is heavy, fast is light.

use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::brush::{Brush, MAX_SIZE};
use crate::filter::curve::Curve;
use crate::stroke::{Options, Stroke};

/// One point of a stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The pixel.
    pub at: (i32, i32),
    /// How hard, 0 to 1; `None` is full pressure.
    pub pressure: Option<f32>,
}

/// What pressure changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    /// Pressure in, effect out, both 0 to 255.
    pub curve: Curve,
    /// Pressure sets the brush size, from 1 pixel to the brush's own size.
    pub size: bool,
    /// Pressure sets the opacity, from clear to the color's own alpha.
    pub opacity: bool,
}

impl Default for Response {
    fn default() -> Self {
        Self {
            curve: Curve::identity(),
            size: true,
            opacity: false,
        }
    }
}

impl Response {
    /// The effect of `pressure` (none is full), from 0 to 1, through the curve.
    #[must_use]
    pub fn effect(&self, pressure: Option<f32>) -> f32 {
        let p = pressure.unwrap_or(1.0).clamp(0.0, 1.0);
        let t = self.curve.table();
        f32::from(t[(p * 255.0).round() as usize]) / 255.0
    }

    /// The brush size for a brush of `size` pressed with `pressure`: 1 at no effect up to
    /// `size`.
    #[must_use]
    pub fn size_at(&self, size: u32, pressure: Option<f32>) -> u32 {
        if !self.size {
            return size;
        }
        let e = self.effect(pressure);
        (1.0 + (size.max(1) - 1) as f32 * e)
            .round()
            .clamp(1.0, MAX_SIZE as f32) as u32
    }

    /// The alpha for a color of `alpha` pressed with `pressure`.
    #[must_use]
    pub fn alpha_at(&self, alpha: u8, pressure: Option<f32>) -> u8 {
        if !self.opacity {
            return alpha;
        }
        (f32::from(alpha) * self.effect(pressure)).round() as u8
    }
}

/// Draws `samples` on `layer` in `frame` as one undo step called `label`: each piece of
/// the stroke with the brush size and opacity its sample's pressure gives. Returns the
/// area changed. Opacity only changes in an RGBA sprite, where colors have alpha.
///
/// # Errors
///
/// The layer cannot be drawn on, or there is no such frame.
pub fn draw(
    s: &mut Sprite,
    layer: LayerId,
    frame: usize,
    opts: &Options,
    samples: &[Sample],
    r: &Response,
    label: &str,
) -> Result<Rect> {
    let mut st = Stroke::begin(s, layer, frame, opts, label)?;
    let rgba = s.mode() == ColorMode::Rgba;
    let color = s.rgba(opts.color);
    for (i, smp) in samples.iter().enumerate() {
        let size = r.size_at(opts.brush.size, smp.pressure);
        st.set_brush(&Brush {
            size,
            ..opts.brush.clone()
        });
        if rgba && r.opacity {
            let c = [
                color[0],
                color[1],
                color[2],
                r.alpha_at(color[3], smp.pressure),
            ];
            st.set_color(s.value(c));
        }
        if i == 0 {
            st.line(s, smp.at, smp.at);
        } else {
            st.to(s, smp.at);
        }
    }
    Ok(st.end(s))
}

/// Pressure made from speed, a point at a time: slow is heavy, fast is light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    /// Pixels per millisecond at which pressure is at its lightest.
    pub fast: f32,
    /// The lightest pressure, 0 to 1.
    pub light: f32,
    last: Option<((i32, i32), f64)>,
    pressure: f32,
}

impl Speed {
    /// Lightest at `fast` pixels per millisecond and above, with pressure `light`.
    #[must_use]
    pub fn new(fast: f32, light: f32) -> Self {
        Self {
            fast,
            light,
            last: None,
            pressure: 1.0,
        }
    }

    /// The pressure at `at`, reached at `t` milliseconds. The first point is full
    /// pressure; after that each pressure moves a third of the way toward what the speed
    /// asks, so a jerk of the hand does not jump the size.
    pub fn next(&mut self, at: (i32, i32), t: f64) -> f32 {
        if let Some((pa, pt)) = self.last {
            let d = ((at.0 - pa.0) as f32).hypot((at.1 - pa.1) as f32);
            let dt = (t - pt).max(1.0) as f32;
            let want = 1.0 - (d / dt / self.fast.max(1e-3)).min(1.0) * (1.0 - self.light);
            self.pressure += (want - self.pressure) / 3.0;
        }
        self.last = Some((at, t));
        self.pressure
    }
}

/// Pressure made from speed for a whole stroke: `points` with the time each was reached,
/// in milliseconds (see [`Speed`]).
#[must_use]
pub fn from_speed(points: &[((i32, i32), f64)], fast: f32, light: f32) -> Vec<Sample> {
    let mut sp = Speed::new(fast, light);
    points
        .iter()
        .map(|&(at, t)| Sample {
            at,
            pressure: Some(sp.next(at, t)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::pack;

    #[test]
    fn pressure_sets_size_and_alpha_through_the_curve() {
        let r = Response {
            opacity: true,
            ..Response::default()
        };
        assert_eq!(r.size_at(9, Some(1.0)), 9);
        assert_eq!(r.size_at(9, Some(0.0)), 1);
        assert_eq!(r.size_at(9, Some(0.5)), 5);
        assert_eq!(r.size_at(9, None), 9, "no pressure is full");
        assert_eq!(r.alpha_at(200, Some(0.5)), 100);
        let soft = Response {
            curve: Curve::new(vec![(0, 0), (128, 32), (255, 255)]),
            ..Response::default()
        };
        assert!(
            soft.size_at(17, Some(0.5)) < r.size_at(17, Some(0.5)),
            "a softer start"
        );
        let off = Response {
            size: false,
            ..Response::default()
        };
        assert_eq!(off.size_at(9, Some(0.0)), 9);
        assert_eq!(off.alpha_at(200, Some(0.0)), 200);
    }

    #[test]
    fn a_pressure_stroke_is_one_step_and_redraws_the_same() {
        let samples: Vec<Sample> = (0..12)
            .map(|i| Sample {
                at: (2 + i * 2, 10),
                pressure: Some(i as f32 / 11.0),
            })
            .collect();
        let opts = Options {
            brush: Brush {
                size: 7,
                ..Brush::default()
            },
            color: pack([200, 50, 20, 255]),
            ..Options::default()
        };
        let mut seen = Vec::new();
        for _ in 0..2 {
            let mut s = Sprite::new(32, 20, ColorMode::Rgba).unwrap();
            let l = s.image_layers()[0];
            let steps = s.history().done().count();
            draw(
                &mut s,
                l,
                0,
                &opts,
                &samples,
                &Response::default(),
                "pencil",
            )
            .unwrap();
            assert_eq!(s.history().done().count(), steps + 1);
            let img = crate::compose::frame_image(&s, 0);
            // Light at the start, so thin there; heavy at the end, so thick.
            let tall = |x: u32| (0..20).filter(|&y| img.at(x, y) != 0).count();
            assert!(tall(2) < tall(24), "{} then {}", tall(2), tall(24));
            seen.push(img.bytes().to_vec());
        }
        assert_eq!(seen[0], seen[1], "the same samples draw the same stroke");
    }

    #[test]
    fn speed_makes_slow_heavy_and_fast_light() {
        // Slow for five steps, then fast.
        let mut pts = Vec::new();
        let mut t = 0.0;
        for i in 0..5 {
            pts.push(((i, 0), t));
            t += 100.0;
        }
        for i in 0..8 {
            pts.push(((5 + i * 40, 0), t));
            t += 10.0;
        }
        let s = from_speed(&pts, 2.0, 0.2);
        assert_eq!(s[0].pressure, Some(1.0));
        assert!(s[4].pressure.unwrap() > 0.95, "slow stays heavy");
        let end = s.last().unwrap().pressure.unwrap();
        assert!((0.2..0.3).contains(&end), "fast gets light: {end}");
        assert!(
            s.windows(2)
                .all(|w| (w[0].pressure.unwrap() - w[1].pressure.unwrap()).abs() <= 0.3),
            "no jumps"
        );
    }
}
