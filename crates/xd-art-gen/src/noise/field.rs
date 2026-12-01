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
//! An animated picture loops: time walks round a circle through two more coordinates
//! of the noise, so the frame after the last is the first again. A tileable animation
//! needs the two circles of the tile and the one of time, six coordinates in all.
//!
//! Colors mix in linear light: the two colors are taken out of the sRGB curve, mixed,
//! and put back, which gives an even ramp instead of the dark middle a mix of the
//! stored values gives.

use std::f64::consts::TAU;

use xd_art_core::cancel::Cancel;
use xd_art_core::ok::{from_linear, to_linear};
use xd_art_doc::color::{ColorMode, pack};
use xd_art_doc::image::Image;

use super::fractal::{self, Compose, Octaves};
use super::perlin::Perlin;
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
    /// Which noise.
    pub kind: Kind,
    /// How the octaves go into the total.
    pub compose: Compose,
    /// How much longer features are along `angle`, 1 to 8 (1 for none).
    pub stretch: f64,
    /// The direction features are stretched in, degrees, 0 along x and 90 along y.
    pub angle: f64,
}

/// The noise a picture is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Simplex noise, smooth in every direction.
    #[default]
    Simplex,
    /// Grid noise: a little blockier, its features lined up with the axes.
    Perlin,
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
            kind: Kind::Simplex,
            compose: Compose::Sum,
            stretch: 1.0,
            angle: 0.0,
        }
    }
}

/// The noises a seed gives, made once per picture.
#[derive(Clone, Debug)]
pub struct Noises {
    /// Simplex noise.
    pub simplex: Simplex,
    /// Grid noise.
    pub perlin: Perlin,
}

impl Noises {
    /// Both noises for `seed`.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self {
            simplex: Simplex::new(seed),
            perlin: Perlin::new(seed),
        }
    }
}

/// How an animation moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    /// How many frames one loop has, 1 to [`Motion::MOST`].
    pub frames: u32,
    /// Frames per second, 1 to 60.
    pub fps: f64,
    /// How far through the noise one loop goes: more is faster change from frame to
    /// frame.
    pub speed: f64,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            frames: 16,
            fps: 12.0,
            speed: 2.0,
        }
    }
}

impl Motion {
    /// The most frames.
    pub const MOST: u32 = 256;

    /// How long each frame shows, in milliseconds, from the frame rate.
    #[must_use]
    pub fn duration_ms(&self) -> u32 {
        (1000.0 / self.fps.clamp(1.0, 60.0)).round() as u32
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
    pub fn at(&self, n: &Noises, x: f64, y: f64, size: (u32, u32)) -> f64 {
        self.sample(n, x, y, size, None)
    }

    /// `(x, y)` squeezed along the stretch direction, so features come out longer that
    /// way: the part of the position along the direction is divided by the stretch.
    fn stretched(&self, x: f64, y: f64) -> (f64, f64) {
        let s = self.stretch.clamp(1.0, 8.0);
        if s <= 1.0 {
            return (x, y);
        }
        let (dx, dy) = super::circle(self.angle / 360.0);
        let along = (x * dx + y * dy) * (1.0 - 1.0 / s);
        (x - along * dx, y - along * dy)
    }

    /// Whether the stretch runs along x (`Some(true)`), along y (`Some(false)`), or
    /// another way (`None`); a tile can only be stretched along an axis.
    fn axis(&self) -> Option<bool> {
        let a = self.angle.rem_euclid(180.0);
        if a < 1e-9 || 180.0 - a < 1e-9 {
            Some(true)
        } else if (a - 90.0).abs() < 1e-9 {
            Some(false)
        } else {
            None
        }
    }

    /// [`Field::at`] at a moment of a looping animation: `time` is the moment (a turn,
    /// so 0 and 1 are the same) and how far through the noise one loop goes, or `None`
    /// for a still picture.
    #[must_use]
    pub fn sample(
        &self,
        noises: &Noises,
        x: f64,
        y: f64,
        size: (u32, u32),
        time: Option<(f64, f64)>,
    ) -> f64 {
        let k = self.radius / self.scale.max(1e-6);
        let [ox, oy, oz] = self.origin;
        let torus = self.tile.then(|| {
            let (w, h) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
            let ((cx, sx), (cy, sy)) = (super::circle(x / w), super::circle(y / h));
            // Along an axis a stretch makes that axis's circle shorter: fewer features
            // fit across, so each is longer.
            let s = self.stretch.clamp(1.0, 8.0);
            let (kx, ky) = match self.axis() {
                Some(true) => (s, 1.0),
                Some(false) => (1.0, s),
                None => (1.0, 1.0),
            };
            let (rx, ry) = (w * k / TAU / kx, h * k / TAU / ky);
            [ox + rx * cx, ox + rx * sx, oy + ry * cy, oy + ry * sy]
        });
        let clock = time.map(|(t, speed)| {
            let (c, s) = super::circle(t);
            let r = speed / TAU;
            [oz + r * c, r * s]
        });
        let o = &self.octaves;
        let (x, y) = if self.tile {
            (x, y)
        } else {
            self.stretched(x, y)
        };
        if self.kind == Kind::Perlin {
            // Grid noise goes along a straight line in time; its tiles and loops
            // come from periods instead of circles.
            let z = oz + time.map_or(0.0, |(t, speed)| t * speed);
            let p = [ox + x * k, oy + y * k, z];
            let v = fractal::sum_with(o, self.compose, p, |q| {
                noises.perlin.noise3(q[0], q[1], q[2], [0; 3])
            });
            return quantize(self.compose.unit(v), self.levels);
        }
        let (n, how) = (&noises.simplex, self.compose);
        let v = match (torus, clock) {
            (Some([a, b, c, d]), Some([e, f])) => {
                fractal::sum_with(o, how, [a, b, c, d, e, f], |q| n.noise6(q))
            }
            (Some([a, b, c, d]), None) => fractal::sum_with(o, how, [a, b, c, d + oz], |q| {
                n.noise4(q[0], q[1], q[2], q[3])
            }),
            (None, Some([e, f])) => {
                fractal::sum_with(o, how, [ox + x * k, oy + y * k, e, f], |q| {
                    n.noise4(q[0], q[1], q[2], q[3])
                })
            }
            (None, None) => fractal::sum_with(o, how, [ox + x * k, oy + y * k, oz], |q| {
                n.noise3(q[0], q[1], q[2])
            }),
        };
        quantize(how.unit(v), self.levels)
    }

    /// Every pixel's value for a `w` by `h` picture, row by row, across threads.
    ///
    /// # Errors
    ///
    /// [`crate::Error::Cancelled`] when cancelled.
    pub fn values(&self, size: (u32, u32), cancel: &Cancel) -> Result<Vec<f32>> {
        self.values_at(size, None, cancel)
    }

    /// [`Field::values`] at a moment of an animation, as in [`Field::sample`].
    ///
    /// # Errors
    ///
    /// [`crate::Error::Cancelled`] when cancelled.
    pub fn values_at(
        &self,
        (w, h): (u32, u32),
        time: Option<(f64, f64)>,
        cancel: &Cancel,
    ) -> Result<Vec<f32>> {
        let mut out = vec![0f32; w as usize * h as usize];
        self.values_into(&mut out, (w, h), time, cancel)?;
        Ok(out)
    }

    /// [`Field::values_at`] written into `out`, which must hold `w * h` values, so a
    /// caller making many pictures of one size keeps one buffer.
    ///
    /// # Errors
    ///
    /// `out` is the wrong size, or the work was cancelled.
    pub fn values_into(
        &self,
        out: &mut [f32],
        (w, h): (u32, u32),
        time: Option<(f64, f64)>,
        cancel: &Cancel,
    ) -> Result<()> {
        if out.len() != w as usize * h as usize {
            return Err(crate::Error::Invalid("buffer size"));
        }
        let n = Noises::new(self.seed);
        super::fill(out, w as usize, cancel, |x, y| {
            self.sample(&n, x as f64 + 0.5, y as f64 + 0.5, (w, h), time) as f32
        })
    }

    /// The picture, `w` by `h`, from color `a` (value 0) to `b` (value 1), opaque.
    ///
    /// # Errors
    ///
    /// The size is refused, or the work was cancelled.
    pub fn render(
        &self,
        size: (u32, u32),
        colors: ([u8; 3], [u8; 3]),
        cancel: &Cancel,
    ) -> Result<Image> {
        self.render_at(size, colors, None, cancel)
    }

    /// The frames of a looping animation, each a picture as [`Field::render`] makes.
    ///
    /// # Errors
    ///
    /// The size is refused, or the work was cancelled.
    pub fn render_frames(
        &self,
        size: (u32, u32),
        colors: ([u8; 3], [u8; 3]),
        motion: &Motion,
        cancel: &Cancel,
    ) -> Result<Vec<Image>> {
        let frames = motion.frames.clamp(1, Motion::MOST);
        (0..frames)
            .map(|i| {
                let t = f64::from(i) / f64::from(frames);
                self.render_at(size, colors, Some((t, motion.speed)), cancel)
            })
            .collect()
    }

    /// One moment of a loop: `time` is a turn (frame `i` of `n` is `i / n`) and `speed`
    /// how far through the noise the whole loop goes, as in [`Motion`].
    ///
    /// # Errors
    ///
    /// The size is refused, or the work was cancelled.
    pub fn render_moment(
        &self,
        size: (u32, u32),
        colors: ([u8; 3], [u8; 3]),
        (time, speed): (f64, f64),
        cancel: &Cancel,
    ) -> Result<Image> {
        self.render_at(size, colors, Some((time, speed)), cancel)
    }

    fn render_at(
        &self,
        size: (u32, u32),
        (a, b): ([u8; 3], [u8; 3]),
        time: Option<(f64, f64)>,
        cancel: &Cancel,
    ) -> Result<Image> {
        let values = self.values_at(size, time, cancel)?;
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
        let n = Noises::new(8);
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
    fn an_animation_has_its_frames_and_their_duration() {
        let m = Motion {
            frames: 6,
            fps: 12.0,
            ..Motion::default()
        };
        assert_eq!(m.duration_ms(), 83);
        assert_eq!(Motion { fps: 500.0, ..m }.duration_ms(), 17, "60 at most");
        let f = Field {
            scale: 6.0,
            ..Field::default()
        };
        let colors = ([0; 3], [255; 3]);
        let frames = f
            .render_frames((16, 16), colors, &m, &Cancel::new())
            .unwrap();
        assert_eq!(frames.len(), 6);
        let differ = |a: &Image, b: &Image| {
            (0..16)
                .flat_map(|y| (0..16).map(move |x| (x, y)))
                .filter(|&(x, y)| a.at(x, y) != b.at(x, y))
                .count()
        };
        assert!(differ(&frames[0], &frames[1]) > 0, "it moves");
        let still = f.render((16, 16), colors, &Cancel::new()).unwrap();
        assert!(differ(&frames[0], &still) > 0, "time is another slice");
    }

    /// How close two values that should meet must be: the only difference allowed
    /// is the rounding of a whole turn.
    const MEET: f64 = 1e-12;

    #[test]
    fn the_frame_after_the_last_is_the_first() {
        let n = Noises::new(21);
        for tile in [false, true] {
            let f = Field {
                tile,
                scale: 5.0,
                octaves: Octaves {
                    count: 3,
                    ..Octaves::default()
                },
                ..Field::default()
            };
            for (x, y) in [(0.5, 0.5), (7.5, 3.5), (15.5, 11.5)] {
                let first = f.sample(&n, x, y, (16, 12), Some((0.0, 3.0)));
                let after_last = f.sample(&n, x, y, (16, 12), Some((1.0, 3.0)));
                assert!((first - after_last).abs() < MEET, "tile {tile} at {x} {y}");
                let half = f.sample(&n, x, y, (16, 12), Some((0.5, 3.0)));
                assert!((first - half).abs() > 0.0, "it moves in between");
            }
        }
    }

    #[test]
    fn a_tiled_animation_has_no_seam_at_any_moment() {
        let n = Noises::new(5);
        let f = Field {
            tile: true,
            scale: 4.0,
            ..Field::default()
        };
        let size = (20, 10);
        for frame in 0..5 {
            let time = Some((f64::from(frame) / 5.0, 2.0));
            for i in 0..10 {
                let y = f64::from(i) + 0.5;
                let d =
                    (f.sample(&n, 0.5, y, size, time) - f.sample(&n, 20.5, y, size, time)).abs();
                assert!(d < MEET, "frame {frame}, row {i}");
            }
            for i in 0..20 {
                let x = f64::from(i) + 0.5;
                let d =
                    (f.sample(&n, x, 0.5, size, time) - f.sample(&n, x, 10.5, size, time)).abs();
                assert!(d < MEET, "frame {frame}, column {i}");
            }
        }
    }

    #[test]
    fn rendered_frames_wrap_like_the_samples() {
        let f = Field {
            tile: true,
            scale: 3.0,
            levels: 6,
            ..Field::default()
        };
        let m = Motion {
            frames: 4,
            ..Motion::default()
        };
        let frames = f
            .render_frames((12, 12), ([0; 3], [255; 3]), &m, &Cancel::new())
            .unwrap();
        // Neighbors across the edge differ about as much as neighbors inside.
        let step = |img: &Image, a: (i32, i32), b: (i32, i32)| {
            i64::from(img.at(a.0 as u32, a.1 as u32) & 0xff)
                - i64::from(img.at(b.0 as u32, b.1 as u32) & 0xff)
        };
        for img in &frames {
            let across: i64 = (0..12).map(|y| step(img, (11, y), (0, y)).abs()).sum();
            let inside: i64 = (0..12).map(|y| step(img, (5, y), (6, y)).abs()).sum();
            assert!(across <= inside * 3 + 255, "{across} {inside}");
        }
    }

    #[test]
    fn perlin_pictures_differ_from_simplex_ones_and_keep_their_range() {
        let base = Field {
            scale: 6.0,
            ..Field::default()
        };
        let grid = Field {
            kind: Kind::Perlin,
            ..base
        };
        let a = base.values((24, 24), &Cancel::new()).unwrap();
        let b = grid.values((24, 24), &Cancel::new()).unwrap();
        assert_ne!(a, b);
        assert!(b.iter().all(|v| (0.0..=1.0).contains(v)));
        let n = Noises::new(0);
        let still = grid.sample(&n, 3.5, 2.5, (24, 24), None);
        let moved = grid.sample(&n, 3.5, 2.5, (24, 24), Some((0.5, 2.0)));
        assert_ne!(still, moved, "time moves it");
    }

    #[test]
    fn every_way_of_adding_stays_in_range_and_a_buffer_is_reused() {
        let mut buf = vec![0f32; 20 * 10];
        for kind in [Kind::Simplex, Kind::Perlin] {
            for compose in Compose::ALL {
                let f = Field {
                    kind,
                    compose,
                    scale: 5.0,
                    ..Field::default()
                };
                f.values_into(&mut buf, (20, 10), None, &Cancel::new())
                    .unwrap();
                assert!(
                    buf.iter().all(|v| (0.0..=1.0).contains(v)),
                    "{kind:?} {compose:?}"
                );
                assert_eq!(buf, f.values((20, 10), &Cancel::new()).unwrap());
            }
        }
        let f = Field::default();
        assert!(
            f.values_into(&mut buf, (3, 3), None, &Cancel::new())
                .is_err()
        );
    }

    #[test]
    fn a_stretch_makes_features_longer_that_way() {
        let n = Noises::new(4);
        let flat = Field {
            scale: 8.0,
            ..Field::default()
        };
        let wide = Field {
            stretch: 4.0,
            ..flat
        };
        // Along x, four pixels of the stretched picture are one of the plain one.
        let d = (wide.at(&n, 40.0, 7.0, (1, 1)) - flat.at(&n, 10.0, 7.0, (1, 1))).abs();
        assert!(d < 1e-12);
        let tall = Field {
            stretch: 4.0,
            angle: 90.0,
            ..flat
        };
        let d = (tall.at(&n, 7.0, 40.0, (1, 1)) - flat.at(&n, 7.0, 10.0, (1, 1))).abs();
        assert!(d < 1e-12);
        let slanted = Field {
            stretch: 2.0,
            angle: 30.0,
            ..flat
        };
        assert_ne!(
            slanted.at(&n, 9.0, 3.0, (1, 1)),
            flat.at(&n, 9.0, 3.0, (1, 1))
        );
        assert_eq!(
            Field {
                stretch: 1.0,
                angle: 30.0,
                ..flat
            }
            .at(&n, 9.0, 3.0, (1, 1)),
            flat.at(&n, 9.0, 3.0, (1, 1))
        );
    }

    #[test]
    fn a_stretched_tile_still_wraps() {
        let n = Noises::new(2);
        let f = Field {
            tile: true,
            stretch: 3.0,
            scale: 4.0,
            ..Field::default()
        };
        for i in 0..12 {
            let y = f64::from(i) + 0.5;
            let d = (f.at(&n, 0.5, y, (30, 12)) - f.at(&n, 30.5, y, (30, 12))).abs();
            assert!(d < 1e-12);
        }
        // The torus itself still uses both of its circles' sines.
        let plain = Field { stretch: 1.0, ..f };
        let differ = (0..30)
            .filter(|&i| {
                let x = f64::from(i) + 0.5;
                f.at(&n, x, 3.5, (30, 12)) != plain.at(&n, x, 3.5, (30, 12))
            })
            .count();
        assert!(differ > 20, "{differ}");
    }

    #[test]
    fn the_radius_widens_the_patch_shown() {
        let n = Noises::new(1);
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
