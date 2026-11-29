//! Color harmonies: colors placed around the hue circle from a base color.
//!
//! The hues are turns (`0..1`) and wrap, so any space with a hue works; the color
//! window uses Okhsl's, where equal steps of hue look like equal steps. Every scheme
//! keeps the base color's saturation and lightness, except the monochromatic one,
//! which keeps the hue and steps the lightness instead.
//!
//! ```
//! use xd_art_core::harmony::{Scheme, hues};
//!
//! let h = hues(Scheme::Triad, 0.9, 0.0);
//! assert_eq!(h.len(), 3);
//! assert!((h[1] - 0.2333).abs() < 1e-3, "a third of a turn on, past the zero");
//! ```

use crate::ok::Hsl;

/// A way of picking colors around the circle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// The opposite hue.
    Complementary,
    /// The hues on each side, `spread` away.
    Analogous,
    /// Thirds of the circle.
    Triad,
    /// Two pairs of opposites, `spread` apart: a rectangle in the circle.
    Rectangle,
    /// Quarters of the circle.
    Square,
    /// The two hues on each side of the opposite one, `spread` away from it.
    SplitComplementary,
    /// The same hue, lighter and darker.
    Monochromatic,
}

impl Scheme {
    /// Every scheme, in the order a menu lists them.
    pub const ALL: [Self; 7] = [
        Self::Complementary,
        Self::Analogous,
        Self::Triad,
        Self::Rectangle,
        Self::Square,
        Self::SplitComplementary,
        Self::Monochromatic,
    ];

    /// Short English name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Complementary => "complementary",
            Self::Analogous => "analogous",
            Self::Triad => "triad",
            Self::Rectangle => "rectangle",
            Self::Square => "square",
            Self::SplitComplementary => "split complementary",
            Self::Monochromatic => "monochromatic",
        }
    }

    /// Whether `spread` changes it, so a marker can be dragged to widen it.
    #[must_use]
    pub fn spreads(self) -> bool {
        matches!(
            self,
            Self::Analogous | Self::Rectangle | Self::SplitComplementary
        )
    }

    /// The spread it starts with, in turns: 30 degrees, and 60 for the rectangle.
    #[must_use]
    pub fn default_spread(self) -> f32 {
        match self {
            Self::Rectangle => 1.0 / 6.0,
            _ => 1.0 / 12.0,
        }
    }
}

/// The hues of `scheme` from `base`, base first, each in `0..1`. `spread` (a turn)
/// is used by the schemes that [`Scheme::spreads`]; the monochromatic scheme gives
/// the base hue alone.
#[must_use]
pub fn hues(scheme: Scheme, base: f32, spread: f32) -> Vec<f32> {
    let d = spread.clamp(0.0, 0.5);
    let offsets: &[f32] = match scheme {
        Scheme::Complementary => &[0.0, 0.5],
        Scheme::Analogous => &[0.0, -d, d],
        Scheme::Triad => &[0.0, 1.0 / 3.0, 2.0 / 3.0],
        Scheme::Rectangle => &[0.0, d, 0.5, 0.5 + d],
        Scheme::Square => &[0.0, 0.25, 0.5, 0.75],
        Scheme::SplitComplementary => &[0.0, 0.5 - d, 0.5 + d],
        Scheme::Monochromatic => &[0.0],
    };
    offsets.iter().map(|o| (base + o).rem_euclid(1.0)).collect()
}

/// The colors of `scheme` from `base`, base first. The monochromatic scheme gives the
/// base and four others a fifth of the lightness range apart, kept inside it.
#[must_use]
pub fn colors(scheme: Scheme, base: Hsl, spread: f32) -> Vec<Hsl> {
    if scheme == Scheme::Monochromatic {
        let mut out = vec![base];
        out.extend([-0.4, -0.2, 0.2, 0.4].map(|d| Hsl {
            l: (base.l + d).clamp(0.0, 1.0),
            ..base
        }));
        return out;
    }
    hues(scheme, base.h, spread)
        .into_iter()
        .map(|h| Hsl { h, ..base })
        .collect()
}

/// The spread that puts a marker of `scheme` at hue `at`, for dragging one: the
/// distance from where that marker's offset is measured, as a turn.
#[must_use]
pub fn spread_at(scheme: Scheme, base: f32, at: f32) -> f32 {
    let from = match scheme {
        Scheme::SplitComplementary => base + 0.5,
        _ => base,
    };
    let d = (at - from).rem_euclid(1.0);
    d.min(1.0 - d).clamp(0.0, 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    #[test]
    fn every_scheme_starts_at_the_base_and_stays_in_range() {
        for s in Scheme::ALL {
            for base in [0.0, 0.3, 0.99] {
                let h = hues(s, base, s.default_spread());
                assert!((h[0] - base).abs() < 1e-6, "{s:?}");
                assert!(h.iter().all(|v| (0.0..1.0).contains(v)), "{s:?} {h:?}");
            }
        }
    }

    #[test]
    fn hues_wrap_past_the_zero() {
        assert!(close(
            &hues(Scheme::Complementary, 0.75, 0.0),
            &[0.75, 0.25]
        ));
        assert!(close(
            &hues(Scheme::Analogous, 0.02, 0.05),
            &[0.02, 0.97, 0.07]
        ));
        assert!(close(
            &hues(Scheme::Square, 0.9, 0.0),
            &[0.9, 0.15, 0.4, 0.65]
        ));
        assert!(close(
            &hues(Scheme::SplitComplementary, 0.6, 1.0 / 12.0),
            &[0.6, 0.016_666_7, 0.183_333_3]
        ));
        let t = hues(Scheme::Triad, 0.0, 0.0);
        assert!(close(&t, &[0.0, 1.0 / 3.0, 2.0 / 3.0]));
    }

    #[test]
    fn dragging_a_marker_gives_back_its_spread() {
        for s in [
            Scheme::Analogous,
            Scheme::Rectangle,
            Scheme::SplitComplementary,
        ] {
            let h = hues(s, 0.95, 0.1);
            assert!((spread_at(s, 0.95, h[1]) - 0.1).abs() < 1e-5, "{s:?}");
        }
    }

    #[test]
    fn monochromatic_keeps_the_hue_and_steps_lightness() {
        let base = Hsl {
            h: 0.4,
            s: 0.7,
            l: 0.9,
        };
        let c = colors(Scheme::Monochromatic, base, 0.0);
        assert_eq!(c.len(), 5);
        assert!(c.iter().all(|x| x.h == 0.4 && x.s == 0.7));
        assert_eq!(c[4].l, 1.0, "kept inside the range");
        assert!((c[1].l - 0.5).abs() < 1e-6);
    }
}
