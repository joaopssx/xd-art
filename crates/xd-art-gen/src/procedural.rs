//! Procedural generators: noise, repeating patterns and dithered gradients, all in two
//! colors given as parameters (each color is one number, `0xRRGGBB`).
//!
//! The same size, values and seed always give the same image. Noise with `tile` on
//! wraps around both edges, so copies placed side by side join without a seam; the
//! patterns join when the size is a multiple of their period.

// Pattern math on pixel coordinates and small parameters, always in range; x, y, a,
// b, s, t are the names the formulas use.
#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_lossless
)]

use xd_art_core::settings::DitherMode;
use xd_art_doc::color::{ColorMode, pack};
use xd_art_doc::image::Image;

use crate::generator::{Cancel, Generator, Param, Registry};
use crate::{Error, Result};

/// The color parameters every generator here takes.
fn colors() -> [Param; 2] {
    [
        Param::new("color-a", 0.0, f64::from(0xff_ffff), f64::from(0x1a_1c2c)),
        Param::new("color-b", 0.0, f64::from(0xff_ffff), f64::from(0xf4_f4f4)),
    ]
}

fn rgb(v: f64) -> [u8; 3] {
    let n = v as u32;
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

/// `a` to `b` at `t` (0 to 1), opaque.
fn mix(a: [u8; 3], b: [u8; 3], t: f64) -> u32 {
    let t = t.clamp(0.0, 1.0);
    let c = |i: usize| (f64::from(a[i]) + (f64::from(b[i]) - f64::from(a[i])) * t).round() as u8;
    pack([c(0), c(1), c(2), 255])
}

/// Fills an image of `size` with `f(x, y)`, checking `cancel` every row.
fn paint(size: (u32, u32), cancel: &Cancel, f: impl Fn(u32, u32) -> u32) -> Result<Image> {
    let mut img = Image::new(size.0, size.1, ColorMode::Rgba)?;
    for y in 0..size.1 {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        for x in 0..size.0 {
            img.put(x, y, f(x, y));
        }
    }
    Ok(img)
}

/// A number from 0 to 1 for lattice point `(x, y)` of octave `o`.
fn lattice(seed: u64, o: u32, x: i64, y: i64) -> f64 {
    let mut h = seed
        ^ (u64::from(o) << 56)
        ^ (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ (y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Value noise at `(x, y)` for one octave with cells `cell` pixels wide, wrapping every
/// `period` cells when given.
fn octave(seed: u64, o: u32, x: f64, y: f64, cell: f64, period: Option<(i64, i64)>) -> f64 {
    let (fx, fy) = (x / cell, y / cell);
    let (x0, y0) = (fx.floor() as i64, fy.floor() as i64);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let at = |x: i64, y: i64| match period {
        Some((px, py)) => lattice(seed, o, x.rem_euclid(px), y.rem_euclid(py)),
        None => lattice(seed, o, x, y),
    };
    let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * s(tx);
    let bottom = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * s(tx);
    top + (bottom - top) * s(ty)
}

/// Layered value noise from 0 to 1 at a pixel of an image of `size`.
fn noise(seed: u64, size: (u32, u32), x: u32, y: u32, cell: f64, octaves: u32, tile: bool) -> f64 {
    let (mut sum, mut weight, mut amp) = (0.0, 0.0, 1.0);
    for o in 0..octaves {
        let c = (cell / f64::from(1u32 << o)).max(1.0);
        // Whole cells across the image, so the lattice wraps exactly at the edge.
        let period = tile.then(|| {
            let px = (f64::from(size.0) / c).round().max(1.0);
            let py = (f64::from(size.1) / c).round().max(1.0);
            (px as i64, py as i64)
        });
        let (cx, cy) = match period {
            Some((px, py)) => (f64::from(size.0) / px as f64, f64::from(size.1) / py as f64),
            None => (c, c),
        };
        let v = octave(
            seed,
            o,
            f64::from(x) + 0.5,
            f64::from(y) * cx / cy + 0.5,
            cx,
            period,
        );
        sum += v * amp;
        weight += amp;
        amp *= 0.5;
    }
    sum / weight
}

/// Value noise in a number of flat levels between two colors.
pub struct Noise;

impl Generator for Noise {
    fn name(&self) -> &'static str {
        "noise"
    }

    fn params(&self) -> Vec<Param> {
        let mut p = vec![
            Param::new("cell", 1.0, 128.0, 8.0),
            Param::new("octaves", 1.0, 6.0, 3.0),
            Param::new("levels", 2.0, 16.0, 4.0),
            Param::new("tile", 0.0, 1.0, 1.0),
        ];
        p.extend(colors());
        p
    }

    fn generate(&self, size: (u32, u32), v: &[f64], seed: u64, cancel: &Cancel) -> Result<Image> {
        let (cell, octaves, levels, tile) = (v[0], v[1] as u32, v[2] as u32, v[3] >= 0.5);
        let (a, b) = (rgb(v[4]), rgb(v[5]));
        let top = f64::from(levels - 1);
        paint(size, cancel, |x, y| {
            let n = noise(seed, size, x, y, cell, octaves, tile);
            mix(a, b, (n * top).round() / top)
        })
    }
}

/// Repeating two color patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// Squares.
    Checker,
    /// Bands, horizontal, vertical or diagonal.
    Stripes,
    /// Rows of bricks with mortar between them, every other row offset by half.
    Bricks,
    /// A grid of round dots.
    Dots,
}

impl Generator for Pattern {
    fn name(&self) -> &'static str {
        match self {
            Self::Checker => "checker",
            Self::Stripes => "stripes",
            Self::Bricks => "bricks",
            Self::Dots => "dots",
        }
    }

    fn params(&self) -> Vec<Param> {
        let mut p = match self {
            Self::Checker => vec![Param::new("cell", 1.0, 256.0, 4.0)],
            Self::Stripes => vec![
                Param::new("width", 1.0, 256.0, 2.0),
                Param::new("direction", 0.0, 2.0, 0.0),
            ],
            Self::Bricks => vec![
                Param::new("width", 2.0, 256.0, 8.0),
                Param::new("height", 2.0, 256.0, 4.0),
                Param::new("mortar", 1.0, 16.0, 1.0),
            ],
            Self::Dots => vec![
                Param::new("spacing", 2.0, 256.0, 6.0),
                Param::new("radius", 0.5, 128.0, 1.5),
            ],
        };
        p.extend(colors());
        p
    }

    fn generate(&self, size: (u32, u32), v: &[f64], _: u64, cancel: &Cancel) -> Result<Image> {
        let n = v.len();
        let (a, b) = (rgb(v[n - 2]), rgb(v[n - 1]));
        let pick = |on: bool| mix(a, b, if on { 1.0 } else { 0.0 });
        match self {
            Self::Checker => {
                let c = v[0] as u32;
                paint(size, cancel, |x, y| pick((x / c + y / c) % 2 == 1))
            }
            Self::Stripes => {
                let (w, dir) = (v[0] as u32, v[1] as u32);
                paint(size, cancel, |x, y| {
                    let k = match dir {
                        0 => y,
                        1 => x,
                        _ => x + y,
                    };
                    pick(k / w % 2 == 1)
                })
            }
            Self::Bricks => {
                let (w, h, m) = (v[0] as u32, v[1] as u32, v[2] as u32);
                paint(size, cancel, |x, y| {
                    let row = y / h;
                    let x = x + if row % 2 == 1 { w / 2 } else { 0 };
                    pick(y % h < m || x % w < m)
                })
            }
            Self::Dots => {
                let (s, r) = (v[0], v[1]);
                paint(size, cancel, |x, y| {
                    let dx = (f64::from(x) + 0.5) % s - s / 2.0;
                    let dy = (f64::from(y) + 0.5) % s - s / 2.0;
                    pick(dx * dx + dy * dy <= r * r)
                })
            }
        }
    }
}

/// A gradient between two colors in a number of bands, with ordered dithering where
/// bands meet.
pub struct DitherGradient;

/// The ordered dithering choices, by the `matrix` parameter.
const MATRICES: [DitherMode; 4] = [
    DitherMode::None,
    DitherMode::Bayer2,
    DitherMode::Bayer4,
    DitherMode::Bayer8,
];

impl Generator for DitherGradient {
    fn name(&self) -> &'static str {
        "dither-gradient"
    }

    fn params(&self) -> Vec<Param> {
        let mut p = vec![
            Param::new("direction", 0.0, 2.0, 0.0),
            Param::new("steps", 2.0, 32.0, 5.0),
            Param::new("matrix", 0.0, 3.0, 2.0),
        ];
        p.extend(colors());
        p
    }

    fn generate(&self, size: (u32, u32), v: &[f64], _: u64, cancel: &Cancel) -> Result<Image> {
        let (dir, steps) = (v[0] as u32, f64::from(v[1] as u32));
        let map = xd_art_core::dither::threshold_map(MATRICES[(v[2] as usize).min(3)]);
        let (a, b) = (rgb(v[3]), rgb(v[4]));
        let (w, h) = (f64::from(size.0.max(2) - 1), f64::from(size.1.max(2) - 1));
        paint(size, cancel, |x, y| {
            let (fx, fy) = (f64::from(x), f64::from(y));
            let t = match dir {
                0 => fx / w,
                1 => fy / h,
                _ => {
                    let (dx, dy) = (fx / w - 0.5, fy / h - 0.5);
                    ((dx * dx + dy * dy).sqrt() * 2.0).min(1.0)
                }
            };
            let level = t * (steps - 1.0);
            let threshold = map.map_or(0.5, |(n, m)| {
                f64::from(m[(y as usize % n) * n + x as usize % n])
            });
            // A threshold from 0 to 1 rounds a fraction of the pixels between two bands
            // up, as many as the fraction says; without a matrix it rounds to nearest.
            let band = (level + threshold).floor().min(steps - 1.0);
            mix(a, b, band / (steps - 1.0))
        })
    }
}

/// A registry with every generator of this module.
#[must_use]
pub fn registry() -> Registry {
    let mut r = Registry::new();
    r.register(Box::new(Noise));
    for p in [
        Pattern::Checker,
        Pattern::Stripes,
        Pattern::Bricks,
        Pattern::Dots,
    ] {
        r.register(Box::new(p));
    }
    r.register(Box::new(DitherGradient));
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(name: &str, size: (u32, u32), v: &[f64], seed: u64) -> Image {
        registry().run(name, size, v, seed, &Cancel::new()).unwrap()
    }

    #[test]
    fn the_same_seed_gives_the_same_image() {
        for name in registry().names().map(str::to_owned).collect::<Vec<_>>() {
            assert_eq!(
                run(&name, (24, 16), &[], 5),
                run(&name, (24, 16), &[], 5),
                "{name}"
            );
        }
        assert_ne!(
            run("noise", (24, 16), &[], 5),
            run("noise", (24, 16), &[], 6)
        );
    }

    #[test]
    fn tiled_noise_wraps_at_both_edges() {
        let size = (40, 24);
        for (x, y) in [(0, 5), (13, 0), (39, 23)] {
            for o in 0..3 {
                let c = 8.0 / f64::from(1u32 << o);
                let px = (40.0 / c).round() as i64;
                let py = (24.0 / c).round() as i64;
                // The lattice repeats one period on: the point past the right edge is the
                // left edge's point.
                let here = octave(
                    9,
                    o,
                    f64::from(x),
                    f64::from(y),
                    40.0 / px as f64,
                    Some((px, py)),
                );
                let wrapped = octave(
                    9,
                    o,
                    f64::from(x) + 40.0,
                    f64::from(y) + 24.0,
                    40.0 / px as f64,
                    Some((px, py)),
                );
                assert!((here - wrapped).abs() < 1e-9);
            }
        }
        // And the pixels: the left column's neighbour across the seam differs from it
        // no more than neighbours inside the image do.
        let img = run("noise", size, &[8.0, 1.0, 16.0, 1.0], 3);
        let gray = |x: u32, y: u32| xd_art_doc::color::unpack(img.at(x, y))[0] as i32;
        let inside = (0..24)
            .map(|y| (gray(20, y) - gray(21, y)).abs())
            .max()
            .unwrap();
        let seam = (0..24)
            .map(|y| (gray(39, y) - gray(0, y)).abs())
            .max()
            .unwrap();
        assert!(seam <= inside.max(1) * 3, "seam {seam}, inside {inside}");
    }

    #[test]
    fn patterns_repeat() {
        let c = run("checker", (8, 8), &[2.0, 0.0, f64::from(0xff_ffff)], 0);
        assert_eq!(c.at(0, 0), c.at(4, 0));
        assert_ne!(c.at(0, 0), c.at(2, 0));
        let s = run("stripes", (8, 8), &[2.0, 1.0], 0);
        assert_eq!(s.at(0, 3), s.at(0, 7));
        assert_ne!(s.at(0, 0), s.at(2, 0));
        let b = run("bricks", (16, 8), &[8.0, 4.0, 1.0], 0);
        assert_eq!(b.at(3, 0), b.at(10, 0), "mortar row");
        let d = run("dots", (12, 12), &[6.0, 1.5], 0);
        assert_ne!(d.at(3, 3), d.at(0, 0));
        assert_eq!(d.at(3, 3), d.at(9, 9));
    }

    #[test]
    fn gradients_go_from_one_color_to_the_other() {
        let g = run(
            "dither-gradient",
            (32, 4),
            &[0.0, 5.0, 2.0, 0.0, f64::from(0xff_ffff)],
            0,
        );
        assert_eq!(g.at(0, 0), pack([0, 0, 0, 255]));
        assert_eq!(g.at(31, 0), pack([255, 255, 255, 255]));
        // Without dithering, a band is flat.
        let flat = run(
            "dither-gradient",
            (32, 4),
            &[0.0, 2.0, 0.0, 0.0, f64::from(0xff_ffff)],
            0,
        );
        assert_eq!(flat.at(3, 0), flat.at(3, 3));
    }

    #[test]
    fn cancelling_stops() {
        let c = Cancel::new();
        c.cancel();
        assert!(
            Noise
                .generate((4, 4), &[8.0, 1.0, 4.0, 1.0, 0.0, 1.0], 0, &c)
                .is_err()
        );
    }
}
