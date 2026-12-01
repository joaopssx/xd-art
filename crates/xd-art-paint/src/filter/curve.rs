//! Color curves: each channel value goes through a curve drawn by points.
//!
//! A curve is a list of points `(in, out)` from 0 to 255. Between them it follows a
//! monotone cubic spline (the Fritsch and Carlson method): smooth, through every point,
//! and never above or below its neighbours, so a curve whose points only go up never
//! dips and never overshoots past 0 or 255. Before the first point and after the last
//! the curve stays flat. It is turned into a table of 256 values once, and applying it
//! is one table lookup per channel.
//!
//! [`Curves`] holds one curve for red, green and blue together and one for each channel
//! and alpha. A color goes through the shared curve first, then through its channel's.
//!
//! In an indexed sprite the curves change the palette colors ([`curves_in`]): a curve
//! is a smooth change of every value, which pixels moved to the closest palette color
//! would lose. Every pixel using a color changes with it, in the target or not.
//!
//! ```
//! use xd_art_paint::filter::curve::Curve;
//!
//! let straight = Curve::identity().table();
//! assert!((0..=255).all(|v| straight[v] == v as u8));
//! let flipped = Curve::new(vec![(0, 255), (255, 0)]).table();
//! assert_eq!((flipped[0], flipped[100], flipped[255]), (255, 155, 0));
//! ```

use std::fmt::Write as _;

use xd_art_doc::color::{ColorMode, Rgba, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::{Target, apply, recolor_palette};
use crate::Result;

/// A curve through points `(in, out)`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Curve {
    points: Vec<(u8, u8)>,
}

impl Default for Curve {
    fn default() -> Self {
        Self::identity()
    }
}

impl Curve {
    /// The straight line that changes nothing.
    #[must_use]
    pub fn identity() -> Self {
        Self {
            points: vec![(0, 0), (255, 255)],
        }
    }

    /// A curve through `points`, sorted by input. Of points with the same input the
    /// last one counts. With no points it is the identity.
    #[must_use]
    pub fn new(mut points: Vec<(u8, u8)>) -> Self {
        points.sort_by_key(|p| p.0);
        let mut kept: Vec<(u8, u8)> = Vec::with_capacity(points.len());
        for p in points {
            match kept.last_mut() {
                Some(last) if last.0 == p.0 => *last = p,
                _ => kept.push(p),
            }
        }
        if kept.is_empty() {
            return Self::identity();
        }
        Self { points: kept }
    }

    /// The points, sorted by input.
    #[must_use]
    pub fn points(&self) -> &[(u8, u8)] {
        &self.points
    }

    /// Whether the curve changes nothing.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        let t = self.table();
        (0..=255).all(|v| t[v] == v as u8)
    }

    /// The curve's value for every input.
    #[must_use]
    pub fn table(&self) -> [u8; 256] {
        let p: Vec<(f64, f64)> = self
            .points
            .iter()
            .map(|&(x, y)| (f64::from(x), f64::from(y)))
            .collect();
        let mut out = [0u8; 256];
        if p.len() == 1 {
            out.fill(self.points[0].1);
            return out;
        }
        let slopes = tangents(&p);
        let mut seg = 0;
        for (v, o) in out.iter_mut().enumerate() {
            let x = v as f64;
            let y = if x <= p[0].0 {
                p[0].1
            } else if x >= p[p.len() - 1].0 {
                p[p.len() - 1].1
            } else {
                while x > p[seg + 1].0 {
                    seg += 1;
                }
                hermite(p[seg], p[seg + 1], slopes[seg], slopes[seg + 1], x)
            };
            *o = y.round().clamp(0.0, 255.0) as u8;
        }
        out
    }
}

/// The tangent at each point, limited so that every piece stays between its ends
/// (Fritsch and Carlson, 1980).
fn tangents(p: &[(f64, f64)]) -> Vec<f64> {
    let n = p.len();
    let d: Vec<f64> = p
        .windows(2)
        .map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0))
        .collect();
    let mut m = vec![0.0; n];
    m[0] = d[0];
    m[n - 1] = d[n - 2];
    for i in 1..n - 1 {
        m[i] = if d[i - 1] * d[i] <= 0.0 {
            0.0
        } else {
            f64::midpoint(d[i - 1], d[i])
        };
    }
    for i in 0..n - 1 {
        if d[i] == 0.0 {
            m[i] = 0.0;
            m[i + 1] = 0.0;
            continue;
        }
        let (a, b) = (m[i] / d[i], m[i + 1] / d[i]);
        // Outside this circle the piece would overshoot; scale back onto it.
        let s = a * a + b * b;
        if s > 9.0 {
            let t = 3.0 / s.sqrt();
            m[i] = t * a * d[i];
            m[i + 1] = t * b * d[i];
        }
    }
    m
}

/// The cubic Hermite piece from `a` to `b` with end tangents `ma` and `mb`, at `x`.
fn hermite(a: (f64, f64), b: (f64, f64), ma: f64, mb: f64, x: f64) -> f64 {
    let h = b.0 - a.0;
    let t = (x - a.0) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * a.1
        + (t3 - 2.0 * t2 + t) * h * ma
        + (-2.0 * t3 + 3.0 * t2) * b.1
        + (t3 - t2) * h * mb
}

/// One curve for red, green and blue together, and one for each channel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Curves {
    /// Red, green and blue, applied first.
    pub rgb: Curve,
    /// Red.
    pub red: Curve,
    /// Green.
    pub green: Curve,
    /// Blue.
    pub blue: Curve,
    /// Alpha.
    pub alpha: Curve,
}

/// The four tables of [`Curves`], each channel's already through the shared curve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tables([[u8; 256]; 4]);

impl Curves {
    /// The tables to apply.
    #[must_use]
    pub fn tables(&self) -> Tables {
        let all = self.rgb.table();
        let through = |c: &Curve| {
            let t = c.table();
            let mut out = [0u8; 256];
            for (o, &v) in out.iter_mut().zip(&all) {
                *o = t[usize::from(v)];
            }
            out
        };
        Tables([
            through(&self.red),
            through(&self.green),
            through(&self.blue),
            self.alpha.table(),
        ])
    }
}

impl Tables {
    /// `c` through the tables.
    #[must_use]
    pub fn color(&self, c: Rgba) -> Rgba {
        [0, 1, 2, 3].map(|i| self.0[i][usize::from(c[i])])
    }
}

/// `img` with every pixel through `curves`. Fully clear pixels stay clear.
#[must_use]
pub fn curves(img: &Image, curves: &Curves) -> Image {
    let t = curves.tables();
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            if c[3] > 0 {
                out.put(x, y, pack(t.color(c)));
            }
        }
    }
    out
}

/// The curves that come with xd-art, by name: more contrast, lighter shadows, an S
/// curve, invert and solarize. All on red, green and blue together.
#[must_use]
pub fn presets() -> Vec<(&'static str, Curves)> {
    let rgb = |points: Vec<(u8, u8)>| Curves {
        rgb: Curve::new(points),
        ..Curves::default()
    };
    vec![
        (
            "more contrast",
            rgb(vec![(0, 0), (64, 48), (192, 208), (255, 255)]),
        ),
        ("lighter shadows", rgb(vec![(0, 0), (64, 96), (255, 255)])),
        (
            "s curve",
            rgb(vec![(0, 0), (64, 40), (128, 128), (192, 216), (255, 255)]),
        ),
        ("invert", rgb(vec![(0, 255), (255, 0)])),
        // Up to full at the middle and back down: the light half comes out inverted,
        // the darkroom effect of exposing a print to light while it develops.
        ("solarize", rgb(vec![(0, 0), (128, 255), (255, 0)])),
    ]
}

impl Curves {
    /// The curves as text, one line per channel that is not straight: the channel's
    /// name and its points as `in out` pairs, for example `rgb 0 0 64 96 255 255`.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (name, c) in self.named() {
            if c.points() == Curve::identity().points() {
                continue;
            }
            out.push_str(name);
            for (x, y) in c.points() {
                let _ = write!(out, " {x} {y}");
            }
            out.push('\n');
        }
        out
    }

    /// Curves written by [`Curves::to_text`]. Channels not named are straight. `None`
    /// when a line names no known channel, a value is not a number from 0 to 255, or a
    /// point has no output.
    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let mut out = Self::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let mut words = line.split_whitespace();
            let name = words.next()?;
            let values: Vec<u8> = words.map(|w| w.parse().ok()).collect::<Option<_>>()?;
            if !values.len().is_multiple_of(2) || values.is_empty() {
                return None;
            }
            let curve = Curve::new(values.chunks(2).map(|p| (p[0], p[1])).collect());
            *out.named_mut().into_iter().find(|(n, _)| *n == name)?.1 = curve;
        }
        Some(out)
    }

    fn named(&self) -> [(&'static str, &Curve); 5] {
        [
            ("rgb", &self.rgb),
            ("red", &self.red),
            ("green", &self.green),
            ("blue", &self.blue),
            ("alpha", &self.alpha),
        ]
    }

    fn named_mut(&mut self) -> [(&'static str, &mut Curve); 5] {
        [
            ("rgb", &mut self.rgb),
            ("red", &mut self.red),
            ("green", &mut self.green),
            ("blue", &mut self.blue),
            ("alpha", &mut self.alpha),
        ]
    }
}

/// Puts the cels of `target` through `c` as one undo step, or the palette in an
/// indexed sprite. Returns how many pixels or palette colors changed.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on, or a frame is past the end.
pub fn curves_in(s: &mut Sprite, target: &Target, c: &Curves) -> Result<usize> {
    if s.mode() != ColorMode::Indexed {
        return apply(s, "curves", target, |img| curves(img, c));
    }
    let t = c.tables();
    recolor_palette(s, "curves", target, |old| t.color(old))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::invert::{Invert, invert};
    use xd_art_doc::color::ColorMode;

    fn picture() -> Image {
        let mut img = Image::new(16, 16, ColorMode::Rgba).unwrap();
        for y in 0..16 {
            for x in 0..16 {
                let c = [(x * 17) as u8, (y * 16) as u8, ((x * y) % 256) as u8, 200];
                img.set(x, y, pack(c));
            }
        }
        img
    }

    #[test]
    fn solarize_peaks_in_the_middle_and_inverts_the_light_half() {
        let (name, c) = presets().into_iter().last().unwrap();
        assert_eq!(name, "solarize");
        let t = c.rgb.table();
        assert_eq!((t[0], t[128], t[255]), (0, 255, 0));
        assert!(t[64] > 64 && t[192] < 192);
        assert!(
            t[..=128].windows(2).all(|w| w[0] <= w[1]),
            "up to the middle"
        );
        assert!(t[128..].windows(2).all(|w| w[0] >= w[1]), "down after it");
    }

    #[test]
    fn the_identity_changes_nothing() {
        let img = picture();
        assert_eq!(curves(&img, &Curves::default()).bytes(), img.bytes());
        assert!(Curve::identity().is_identity());
        assert!(Curve::new(vec![(0, 0), (128, 128), (255, 255)]).is_identity());
        assert!(!Curve::new(vec![(0, 10), (255, 255)]).is_identity());
    }

    #[test]
    fn the_flipped_curve_is_the_invert_filter() {
        let img = picture();
        let flip = Curves {
            rgb: Curve::new(vec![(0, 255), (255, 0)]),
            ..Curves::default()
        };
        assert_eq!(
            curves(&img, &flip).bytes(),
            invert(&img, Invert::Channels).bytes()
        );
    }

    #[test]
    fn rising_points_never_dip_or_overshoot() {
        let shapes = [
            vec![(0, 0), (64, 40), (128, 200), (192, 210), (255, 255)],
            vec![(0, 0), (10, 250), (20, 252), (255, 255)],
            vec![(30, 20), (31, 220), (200, 230)],
            vec![(0, 0), (100, 100), (101, 100), (200, 255)],
        ];
        for pts in shapes {
            let c = Curve::new(pts.clone());
            let t = c.table();
            assert!(t.windows(2).all(|w| w[0] <= w[1]), "{pts:?}");
            // Through every point, flat before the first and after the last.
            for &(x, y) in c.points() {
                assert_eq!(t[usize::from(x)], y, "{pts:?}");
            }
            let (lo, hi) = (pts[0].1, pts[pts.len() - 1].1);
            assert!(t.iter().all(|&v| (lo..=hi).contains(&v)), "{pts:?}");
        }
    }

    #[test]
    fn points_are_sorted_and_deduplicated() {
        let c = Curve::new(vec![(200, 9), (10, 1), (200, 3)]);
        assert_eq!(c.points(), [(10, 1), (200, 3)]);
        assert_eq!(Curve::new(vec![]).points(), Curve::identity().points());
        assert!(Curve::new(vec![(50, 70)]).table().iter().all(|&v| v == 70));
    }

    #[test]
    fn an_indexed_sprite_changes_its_palette() {
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        let mut p = xd_art_doc::palette::Palette::new([[0; 4], [100, 100, 100, 255]]);
        p.set_transparent(Some(0));
        s.set_palette(p).unwrap();
        let l = s.image_layers()[0];
        let darker = Curves {
            rgb: Curve::new(vec![(0, 0), (255, 128)]),
            ..Curves::default()
        };
        assert_eq!(curves_in(&mut s, &Target::cel(l, 0), &darker).unwrap(), 1);
        assert_eq!(s.palette().get(1), [50, 50, 50, 255]);
        assert_eq!(s.palette().get(0), [0; 4], "the transparent index stays");
    }

    #[test]
    fn presets_and_saved_curves_round_trip_as_text() {
        let mut names = Vec::new();
        for (name, c) in presets() {
            names.push(name);
            assert_eq!(Curves::from_text(&c.to_text()), Some(c), "{name}");
        }
        assert_eq!(names.len(), 5);
        let own = Curves {
            red: Curve::new(vec![(0, 20), (255, 230)]),
            alpha: Curve::new(vec![(0, 0), (100, 255)]),
            ..Curves::default()
        };
        let text = own.to_text();
        assert_eq!(text, "red 0 20 255 230\nalpha 0 0 100 255\n");
        assert_eq!(Curves::from_text(&text), Some(own));
        assert_eq!(Curves::from_text(""), Some(Curves::default()));
        assert_eq!(Curves::from_text("hue 0 0"), None);
        assert_eq!(Curves::from_text("rgb 0 0 300 1"), None);
        assert_eq!(Curves::from_text("rgb 0 0 9"), None);
        // The S curve darkens the shadows and lightens the highlights.
        let s = &presets()[2].1.rgb.table();
        assert!(s[64] < 64 && s[192] > 192);
    }

    #[test]
    fn channel_curves_follow_the_shared_one() {
        let c = Curves {
            rgb: Curve::new(vec![(0, 0), (255, 128)]),
            red: Curve::new(vec![(0, 255), (255, 0)]),
            ..Curves::default()
        };
        let t = c.tables();
        // Red 255 goes to 128 through the shared curve, then to 127 through its own.
        assert_eq!(t.color([255, 255, 0, 10]), [127, 128, 0, 10]);
    }
}
