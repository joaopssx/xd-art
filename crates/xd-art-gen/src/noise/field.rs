//! A noise picture's settings and how its values become colors.
//!
//! A pixel `(x, y)` samples the 3D simplex noise at `origin + (x, y, 0) / scale *
//! radius`: `scale` is about how many pixels a feature spans, `radius` grows or
//! shrinks the patch of noise the picture shows (with the same scale), and the third
//! coordinate of `origin` picks a slice, which is how the same settings give another
//! picture without changing the seed. The value goes through the octaves, is brought
//! to `0..=1` and, with `levels` of 2 or more, cut into that many flat steps.
//!
//! A tileable picture repeats without a seam on both axes. Each axis becomes a circle
//! in 4D noise: the picture's x walks round one circle, its y round another, so the
//! last column leads back into the first and the last row into the top one. The
//! circles are as long as the patch the picture would cover flat, so a feature keeps
//! its size.
//!
//! Colors mix in linear light: the two colors are taken out of the sRGB curve, mixed,
//! and put back, which gives an even ramp instead of the dark middle a mix of the
//! stored values gives.

use std::f64::consts::TAU;

use xd_art_core::cancel::Cancel;
use xd_art_core::ok::{from_linear, to_linear};
use xd_art_doc::color::{ColorMode, pack};
use xd_art_doc::image::Image;

use super::fractal::{self, Octaves};
use super::simplex::Simplex;
use crate::Result;

/// A noise picture's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// The seed.
    pub seed: u64,
    /// About how many pixels a feature spans, more than 0.
    pub scale: f64,
    /// Where the picture starts in the noise, and the slice it shows.
    pub origin: [f64; 3],
    /// How large a patch of noise the picture covers, 1 as is.
    pub radius: f64,
    /// The octaves.
    pub octaves: Octaves,
    /// How many flat levels the values are cut into; 0 or 1 for none.
    pub levels: u32,
    /// Repeats without a seam on both axes.
    pub tile: bool,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            seed: 0,
            scale: 32.0,
            origin: [0.0; 3],
            radius: 1.0,
            octaves: Octaves::default(),
            levels: 0,
            tile: false,
        }
    }
}

/// `v` (`0..=1`) cut into `levels` flat steps from 0 to 1, both ends included; with
/// fewer than 2 levels it is left as it is.
///
/// ```
/// use xd_art_gen::noise::field::quantize;
///
/// assert_eq!(quantize(0.1, 3), 0.0);
/// assert_eq!(quantize(0.5, 3), 0.5);
/// assert_eq!(quantize(0.99, 3), 1.0);
/// ```
#[must_use]
pub fn quantize(v: f64, levels: u32) -> f64 {
    if levels < 2 {
        return v;
    }
    let n = f64::from(levels);
    ((v.clamp(0.0, 1.0) * n).floor().min(n - 1.0)) / (n - 1.0)
}

/// `a` and `b` mixed in linear light, `t` from 0 (`a`) to 1 (`b`).
#[must_use]
pub fn mix_linear(a: [u8; 3], b: [u8; 3], t: f64) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0) as f32;
    std::array::from_fn(|i| {
        let (x, y) = (
            to_linear(f32::from(a[i]) / 255.0),
            to_linear(f32::from(b[i]) / 255.0),
        );
        let v = from_linear(x + (y - x) * t);
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    })
}

impl Field {
    /// The value at pixel `(x, y)` of a picture of `size`, `0..=1`, with the levels
    /// applied. The size only matters for a tileable picture, whose circles it sets.
    #[must_use]
    pub fn at(&self, n: &Simplex, x: f64, y: f64, size: (u32, u32)) -> f64 {
        let k = self.radius / self.scale.max(1e-6);
        let [ox, oy, oz] = self.origin;
        let v = if self.tile {
            let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
            let ((cx, sx), (cy, sy)) = (super::circle(x / w), super::circle(y / h));
            let (rx, ry) = (w * k / TAU, h * k / TAU);
            let p = [ox + rx * cx, ox + rx * sx, oy + ry * cy, oy + oz + ry * sy];
            fractal::sum(&self.octaves, p, |q| n.noise4(q[0], q[1], q[2], q[3]))
        } else {
            let p = [ox + x * k, oy + y * k, oz];
            fractal::sum(&self.octaves, p, |q| n.noise3(q[0], q[1], q[2]))
        };
        quantize(super::unit(v), self.levels)
    }

    /// Every pixel's value for a `w` by `h` picture, row by row, across threads.
    ///
    /// # Errors
    ///
    /// [`crate::Error::Cancelled`] when cancelled.
    pub fn values(&self, (w, h): (u32, u32), cancel: &Cancel) -> Result<Vec<f32>> {
        let n = Simplex::new(self.seed);
        let mut out = vec![0f32; w as usize * h as usize];
        super::fill(&mut out, w as usize, cancel, |x, y| {
            self.at(&n, x as f64 + 0.5, y as f64 + 0.5, (w, h)) as f32
        })?;
        Ok(out)
    }

    /// The picture, `w` by `h`, from color `a` (value 0) to `b` (value 1), opaque.
    ///
    /// # Errors
    ///
    /// The size is refused, or the work was cancelled.
    pub fn render(
        &self,
        size: (u32, u32),
        (a, b): ([u8; 3], [u8; 3]),
        cancel: &Cancel,
    ) -> Result<Image> {
        let values = self.values(size, cancel)?;
        let mut img = Image::new(size.0, size.1, ColorMode::Rgba)?;
        for (i, &v) in values.iter().enumerate() {
            let [r, g, bl] = mix_linear(a, b, f64::from(v));
            let (x, y) = ((i as u32 % size.0) as i32, (i as u32 / size.0) as i32);
            img.set(x, y, pack([r, g, bl, 255]));
        }
        Ok(img)
    }
}

#[cfg(test)]
// The same value through two paths is meant to be the very same bits.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn levels_give_exactly_that_many_values() {
        let f = Field {
            levels: 3,
            seed: 3,
            scale: 6.0,
            ..Field::default()
        };
        let v = f.values((96, 96), &Cancel::new()).unwrap();
        let mut seen: Vec<u32> = v.iter().map(|x| (x * 1000.0).round() as u32).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen, [0, 500, 1000]);
        for levels in [0, 1] {
            assert_eq!(quantize(0.37, levels), 0.37);
        }
    }

    #[test]
    fn linear_light_mixing_keeps_the_ends_and_lifts_the_middle() {
        let (black, white) = ([0; 3], [255; 3]);
        assert_eq!(mix_linear(black, white, 0.0), black);
        assert_eq!(mix_linear(black, white, 1.0), white);
        // Half the light is about 73% of the stored range, not 50%.
        assert_eq!(mix_linear(black, white, 0.5), [188; 3]);
        assert_eq!(mix_linear([10, 20, 30], [10, 20, 30], 0.7), [10, 20, 30]);
    }

    #[test]
    fn the_picture_runs_between_the_two_colors() {
        let f = Field {
            levels: 2,
            ..Field::default()
        };
        let (a, b) = ([200, 10, 10], [10, 10, 200]);
        let img = f.render((32, 32), (a, b), &Cancel::new()).unwrap();
        let mut colors = std::collections::BTreeSet::new();
        for y in 0..32 {
            for x in 0..32 {
                colors.insert(img.at(x, y));
            }
        }
        let want: std::collections::BTreeSet<u32> =
            [pack([200, 10, 10, 255]), pack([10, 10, 200, 255])].into();
        assert_eq!(colors, want);
    }

    #[test]
    fn a_tileable_picture_wraps_round_both_edges() {
        // One turn and the start differ by a rounding step of the turn itself.
        let n = Simplex::new(8);
        let f = Field {
            tile: true,
            scale: 7.0,
            ..Field::default()
        };
        let size = (40, 24);
        for i in 0..24 {
            let y = f64::from(i) + 0.5;
            let d = (f.at(&n, 0.5, y, size) - f.at(&n, 40.5, y, size)).abs();
            assert!(d < 1e-12, "row {i}");
        }
        for i in 0..40 {
            let x = f64::from(i) + 0.5;
            let d = (f.at(&n, x, 0.5, size) - f.at(&n, x, 24.5, size)).abs();
            assert!(d < 1e-12, "column {i}");
        }
    }

    #[test]
    fn the_radius_widens_the_patch_shown() {
        let n = Simplex::new(1);
        let wide = Field {
            radius: 2.0,
            ..Field::default()
        };
        let base = Field::default();
        assert_eq!(
            wide.at(&n, 10.0, 5.0, (1, 1)),
            base.at(&n, 20.0, 10.0, (1, 1))
        );
    }
}
