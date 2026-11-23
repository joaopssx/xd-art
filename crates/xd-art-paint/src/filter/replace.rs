//! Replace color: pixels close to one color become another.
//!
//! A pixel matches when its color is within the tolerance of the "from" color and its
//! alpha is too. Tolerance runs from 0 (only the exact color) to 255 (everything), on
//! one of two scales:
//!
//! - **RGB**: the straight line distance between the two colors in RGB, scaled so that
//!   black to white is 255;
//! - **perceptual**: the CIELAB distance (CIE76), scaled so that black to white (100
//!   apart in lightness) is 255. Two colors the same RGB distance apart can be far
//!   apart here or close, the way the eye sees them.
//!
//! A matching pixel takes the "to" color, or only its red, green and blue when the
//! pixel's own alpha is kept.
//!
//! ```
//! use xd_art_paint::filter::replace::{Distance, Replace, replace};
//! use xd_art_doc::color::{ColorMode, pack};
//! use xd_art_doc::image::Image;
//!
//! let mut img = Image::new(2, 1, ColorMode::Rgba).unwrap();
//! img.set(0, 0, pack([255, 0, 0, 255]));
//! img.set(1, 0, pack([0, 0, 255, 255]));
//! let r = Replace::new([255, 0, 0, 255], [0, 255, 0, 255]);
//! let out = replace(&img, &r);
//! assert_eq!(out.at(0, 0), pack([0, 255, 0, 255]));
//! assert_eq!(out.at(1, 0), pack([0, 0, 255, 255]));
//! ```

use xd_art_core::color::to_lab;
use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::Image;

/// How far apart two colors are taken to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Distance {
    /// Straight line distance in RGB.
    #[default]
    Rgb,
    /// CIELAB distance, closer to what the eye sees.
    Perceptual,
}

/// The settings of a color replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replace {
    /// The color to look for.
    pub from: Rgba,
    /// The color it becomes.
    pub to: Rgba,
    /// How far from `from` a color may be and still match, 0 to 255.
    pub tolerance: u8,
    /// How the distance is measured.
    pub distance: Distance,
    /// Matching pixels keep their own alpha.
    pub keep_alpha: bool,
}

impl Replace {
    /// Exactly `from` becomes `to`.
    #[must_use]
    pub fn new(from: Rgba, to: Rgba) -> Self {
        Self {
            from,
            to,
            tolerance: 0,
            distance: Distance::Rgb,
            keep_alpha: false,
        }
    }
}

/// The distance from `a` to `b` on `scale`, 0 to 255.
#[must_use]
pub fn distance(scale: Distance, a: Rgba, b: Rgba) -> f32 {
    let (a3, b3) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let d = match scale {
        Distance::Rgb => {
            let sq: f32 = a3
                .iter()
                .zip(b3)
                .map(|(&x, y)| (f32::from(x) - f32::from(y)).powi(2))
                .sum();
            sq.sqrt() / 3f32.sqrt()
        }
        Distance::Perceptual => {
            let (la, lb) = (to_lab(a3), to_lab(b3));
            let sq: f32 = la.iter().zip(lb).map(|(x, y)| (x - y).powi(2)).sum();
            sq.sqrt() * 2.55
        }
    };
    d.min(255.0)
}

/// Whether `c` matches `r.from` within the tolerance.
#[must_use]
pub fn matches(r: &Replace, c: Rgba) -> bool {
    if c == r.from {
        return true;
    }
    if r.tolerance == 0 {
        return false;
    }
    let tol = f32::from(r.tolerance);
    // A small margin so that rounding in the color spaces never drops the exact edge.
    c[3].abs_diff(r.from[3]) <= r.tolerance && distance(r.distance, c, r.from) <= tol + 1e-3
}

/// What `c` becomes.
fn swap(r: &Replace, c: Rgba) -> Rgba {
    if r.keep_alpha {
        [r.to[0], r.to[1], r.to[2], c[3]]
    } else {
        r.to
    }
}

/// `img` with every matching pixel replaced.
#[must_use]
pub fn replace(img: &Image, r: &Replace) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            if matches(r, c) {
                out.put(x, y, pack(swap(r, c)));
            }
        }
    }
    out
}

/// Which pixels of `img` match, row by row, for showing them before applying.
#[must_use]
pub fn affected(img: &Image, r: &Replace) -> Vec<bool> {
    img.pixels().map(|v| matches(r, unpack(v))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    const RED: Rgba = [200, 30, 30, 255];
    const NEAR_RED: Rgba = [205, 30, 30, 255];
    const BLUE: Rgba = [20, 40, 220, 255];

    fn three() -> Image {
        let mut img = Image::new(3, 2, ColorMode::Rgba).unwrap();
        for (i, c) in [RED, NEAR_RED, BLUE, BLUE, RED, [0; 4]]
            .into_iter()
            .enumerate()
        {
            img.set(i as i32 % 3, i as i32 / 3, pack(c));
        }
        img
    }

    fn colors(img: &Image) -> Vec<Rgba> {
        img.pixels().map(unpack).collect()
    }

    #[test]
    fn zero_tolerance_takes_only_the_exact_color() {
        let r = Replace::new(RED, [0, 255, 0, 255]);
        let g = [0, 255, 0, 255];
        assert_eq!(
            colors(&replace(&three(), &r)),
            [g, NEAR_RED, BLUE, BLUE, g, [0; 4]]
        );
        assert_eq!(
            affected(&three(), &r),
            [true, false, false, false, true, false]
        );
    }

    #[test]
    fn tolerance_takes_close_colors_on_either_scale() {
        let g = [0, 255, 0, 255];
        for distance in [Distance::Rgb, Distance::Perceptual] {
            let r = Replace {
                tolerance: 10,
                distance,
                ..Replace::new(RED, g)
            };
            assert_eq!(
                colors(&replace(&three(), &r)),
                [g, g, BLUE, BLUE, g, [0; 4]],
                "{distance:?}"
            );
        }
        // 5 apart in red is 2.9 on the RGB scale.
        assert!((distance(Distance::Rgb, RED, NEAR_RED) - 5.0 / 3f32.sqrt()).abs() < 1e-4);
        assert!(distance(Distance::Rgb, [0, 0, 0, 255], [255; 4]) > 254.9);
        assert!(distance(Distance::Perceptual, [0, 0, 0, 255], [255; 4]) > 254.0);
    }

    #[test]
    fn alpha_is_kept_or_replaced() {
        let half = [200, 30, 30, 128];
        let mut img = Image::new(1, 1, ColorMode::Rgba).unwrap();
        img.set(0, 0, pack(half));
        let r = Replace {
            tolerance: 200,
            keep_alpha: true,
            ..Replace::new(RED, [1, 2, 3, 255])
        };
        assert_eq!(unpack(replace(&img, &r).at(0, 0)), [1, 2, 3, 128]);
        let r = Replace {
            keep_alpha: false,
            ..r
        };
        assert_eq!(unpack(replace(&img, &r).at(0, 0)), [1, 2, 3, 255]);
        // Alpha counts toward the match too.
        let strict = Replace {
            tolerance: 100,
            ..r
        };
        assert!(!matches(&strict, half));
    }
}
