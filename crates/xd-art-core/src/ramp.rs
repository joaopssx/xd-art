//! Ramps between two colors and whole color wheels, walking the hue circle one of
//! four ways.
//!
//! A hue mode is a wheel: a place on it (a turn, `0..1`) stands for a hue, and equal
//! steps around it are what that wheel calls equal.
//!
//! - [`HueMode::Rgb`]: the light wheel, HSV's hue as it is. Red, green and blue are a
//!   third apart and red's opposite is cyan.
//! - [`HueMode::Ryb`]: the painter's wheel. Red, yellow and blue are a third apart, so
//!   red's opposite is green and yellow's is purple. It is HSV's hue stretched piece by
//!   piece: red 0, orange 30, yellow 60, green 120, blue 240 and violet 300 degrees of
//!   HSV sit at sixths of the wheel.
//! - [`HueMode::Rygb`]: four primaries a quarter apart, red, yellow, green and blue,
//!   the way some color theories draw it.
//! - [`HueMode::Oklab`]: Okhsl's hue, where equal steps look equal.
//!
//! The first three use HSL for saturation and lightness, Oklab uses Okhsl.
//!
//! ```
//! use xd_art_core::ramp::{HueMode, color};
//!
//! assert_eq!(color(HueMode::Ryb, 0.0, 1.0, 0.5), [255, 0, 0]);
//! assert_eq!(color(HueMode::Ryb, 1.0 / 3.0, 1.0, 0.5), [255, 255, 0], "yellow a third on");
//! ```

use crate::hsl::{from_hsl, to_hsl};
use crate::ok::{self, Hsl};

/// A way of walking the hue circle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HueMode {
    /// HSV's hue.
    Rgb,
    /// The painter's wheel.
    Ryb,
    /// Four primaries.
    Rygb,
    /// Okhsl's hue.
    #[default]
    Oklab,
}

impl HueMode {
    /// Every mode, in menu order.
    pub const ALL: [Self; 4] = [Self::Rgb, Self::Ryb, Self::Rygb, Self::Oklab];

    /// Short name.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Rgb => "RGB",
            Self::Ryb => "RYB",
            Self::Rygb => "RYGB",
            Self::Oklab => "Oklab",
        }
    }

    /// The `(wheel, HSV hue)` corners of its stretch, both in turns, `(0, 0)` to
    /// `(1, 1)`; straight lines join them.
    fn corners(self) -> &'static [(f32, f32)] {
        const D: f32 = 1.0 / 360.0;
        match self {
            Self::Rgb | Self::Oklab => &[(0.0, 0.0), (1.0, 1.0)],
            Self::Ryb => &[
                (0.0, 0.0),
                (1.0 / 6.0, 30.0 * D),
                (2.0 / 6.0, 60.0 * D),
                (3.0 / 6.0, 120.0 * D),
                (4.0 / 6.0, 240.0 * D),
                (5.0 / 6.0, 300.0 * D),
                (1.0, 1.0),
            ],
            Self::Rygb => &[
                (0.0, 0.0),
                (0.25, 60.0 * D),
                (0.5, 120.0 * D),
                (0.75, 240.0 * D),
                (1.0, 1.0),
            ],
        }
    }
}

/// Along the straight pieces between `corners`, from the first coordinate to the
/// second (or the reverse with `back`).
fn stretch(corners: &[(f32, f32)], t: f32, back: bool) -> f32 {
    let t = t.rem_euclid(1.0);
    for w in corners.windows(2) {
        let ((x0, y0), (x1, y1)) = if back {
            ((w[0].1, w[0].0), (w[1].1, w[1].0))
        } else {
            (w[0], w[1])
        };
        if t <= x1 {
            return y0 + (t - x0) / (x1 - x0) * (y1 - y0);
        }
    }
    t
}

/// HSV's hue (a turn) for place `t` on `mode`'s wheel. For [`HueMode::Oklab`] the
/// place is Okhsl's hue and is returned as it is.
#[must_use]
pub fn to_hue(mode: HueMode, t: f32) -> f32 {
    stretch(mode.corners(), t, false).rem_euclid(1.0)
}

/// The place on `mode`'s wheel of HSV hue `h`: the reverse of [`to_hue`].
#[must_use]
pub fn from_hue(mode: HueMode, h: f32) -> f32 {
    stretch(mode.corners(), h, true).rem_euclid(1.0)
}

/// The color at place `t` on `mode`'s wheel with saturation `s` and lightness `l`.
#[must_use]
pub fn color(mode: HueMode, t: f32, s: f32, l: f32) -> [u8; 3] {
    if mode == HueMode::Oklab {
        return ok::bytes(ok::okhsl_to_srgb(Hsl {
            h: t.rem_euclid(1.0),
            s,
            l,
        }));
    }
    from_hsl([to_hue(mode, t), s, l])
}

/// Where `c` is on `mode`'s wheel: place, saturation and lightness.
#[must_use]
pub fn place(mode: HueMode, c: [u8; 3]) -> [f32; 3] {
    if mode == HueMode::Oklab {
        let Hsl { h, s, l } = ok::okhsl_from_srgb(ok::unit(c));
        return [h, s, l];
    }
    let [h, s, l] = to_hsl(c);
    [from_hue(mode, h), s, l]
}

/// How a ramp moves from one end to the other.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Curve {
    /// Even steps.
    #[default]
    Linear,
    /// Small steps at the ends and larger ones in the middle.
    Smooth,
}

/// Which way around the circle a ramp's hue goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Path {
    /// The shorter way.
    #[default]
    Short,
    /// The longer way.
    Long,
}

/// A ramp's settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ramp {
    /// The wheel its hue moves on.
    pub mode: HueMode,
    /// How it moves.
    pub curve: Curve,
    /// Which way its hue goes.
    pub path: Path,
}

impl Curve {
    fn at(self, f: f32) -> f32 {
        match self {
            Self::Linear => f,
            Self::Smooth => f * f * (3.0 - 2.0 * f),
        }
    }
}

/// Saturation below this counts as gray, whose hue means nothing.
const GRAY: f32 = 1e-3;

/// `n` colors (at least 2) from `a` to `b`, both included exactly. Hue, saturation,
/// lightness and alpha move together; a gray end takes the other end's hue, so a ramp
/// to white does not turn through red on the way. Two equal ends give `n` copies.
#[must_use]
pub fn ramp(r: Ramp, a: [u8; 4], b: [u8; 4], n: usize) -> Vec<[u8; 4]> {
    let n = n.max(2);
    if a == b {
        return vec![a; n];
    }
    let [mut ha, sa, la] = place(r.mode, [a[0], a[1], a[2]]);
    let [mut hb, sb, lb] = place(r.mode, [b[0], b[1], b[2]]);
    if sa < GRAY {
        ha = hb;
    }
    if sb < GRAY {
        hb = ha;
    }
    let mut d = (hb - ha).rem_euclid(1.0);
    let short = if d > 0.5 { d - 1.0 } else { d };
    d = match r.path {
        Path::Short => short,
        Path::Long if short == 0.0 => 0.0,
        Path::Long => short - short.signum(),
    };
    let lerp = |x: f32, y: f32, f: f32| x + (y - x) * f;
    (0..n)
        .map(|i| {
            if i == 0 {
                return a;
            }
            if i == n - 1 {
                return b;
            }
            let f = r.curve.at(i as f32 / (n - 1) as f32);
            let [cr, cg, cb] = color(r.mode, ha + d * f, lerp(sa, sb, f), lerp(la, lb, f));
            let alpha = lerp(f32::from(a[3]), f32::from(b[3]), f).round() as u8;
            [cr, cg, cb, alpha]
        })
        .collect()
}

/// `n` colors evenly around `mode`'s wheel from place 0, with saturation `s` and
/// lightness `l`: a whole wheel as a palette.
#[must_use]
pub fn wheel(mode: HueMode, n: usize, s: f32, l: f32) -> Vec<[u8; 3]> {
    (0..n)
        .map(|i| color(mode, i as f32 / n as f32, s, l))
        .collect()
}

/// Hues (Okhsl, a fraction of a turn) that shadows and lights lean toward: a cool
/// blue and a warm yellow.
pub const COOL: f32 = 0.733;
/// See [`COOL`].
pub const WARM: f32 = 0.30;

/// The signed fraction of a turn from `from` to `to`, the short way.
fn toward(from: f32, to: f32) -> f32 {
    let d = (to - from).rem_euclid(1.0);
    if d > 0.5 { d - 1.0 } else { d }
}

/// A ramp of `steps` colors (at least 1) around `base`, darkest first, whose hue shifts
/// with the light: the middle step is `base` itself; toward the dark end the hue leans
/// toward a cool blue and toward the light end toward a warm yellow, by up to `shift`
/// (a fraction of a turn, 0 to 0.25) at the ends, never past them. Lightness spreads
/// `spread` (0 to 1) around the base's, held inside 0.04 to 0.96; saturation drops a
/// little toward both ends, as painters do. Works in Okhsl.
#[must_use]
pub fn hue_shifted(base: [u8; 3], steps: usize, shift: f32, spread: f32) -> Vec<[u8; 3]> {
    use crate::ok::{Hsl, bytes, okhsl_from_srgb, okhsl_to_srgb, unit};
    let steps = steps.max(1);
    let b = okhsl_from_srgb(unit(base));
    let (shift, spread) = (shift.clamp(0.0, 0.25), spread.clamp(0.0, 1.0));
    let mid = (steps - 1) as f32 / 2.0;
    (0..steps)
        .map(|i| {
            if mid == 0.0 || (i as f32 - mid).abs() < f32::EPSILON {
                return base;
            }
            // -1 at the dark end, 1 at the light end.
            let t = (i as f32 - mid) / mid;
            let goal = if t < 0.0 { COOL } else { WARM };
            let room = toward(b.h, goal);
            let turn = room.signum() * (shift * t.abs()).min(room.abs());
            let l = (b.l + t * spread / 2.0).clamp(0.04, 0.96);
            let s = (b.s * (1.0 - 0.25 * t.abs())).clamp(0.0, 1.0);
            bytes(okhsl_to_srgb(Hsl {
                h: (b.h + turn).rem_euclid(1.0),
                s,
                l,
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_painters_wheel_has_its_primaries_a_third_apart() {
        assert_eq!(
            color(HueMode::Ryb, 0.0, 1.0, 0.5),
            [255, 0, 0],
            "red at zero"
        );
        assert_eq!(color(HueMode::Ryb, 1.0 / 3.0, 1.0, 0.5), [255, 255, 0]);
        assert_eq!(color(HueMode::Ryb, 2.0 / 3.0, 1.0, 0.5), [0, 0, 255]);
        assert_eq!(
            color(HueMode::Ryb, 0.5, 1.0, 0.5),
            [0, 255, 0],
            "red's opposite"
        );
        assert_eq!(color(HueMode::Rygb, 0.5, 1.0, 0.5), [0, 255, 0]);
        assert_eq!(color(HueMode::Rygb, 0.75, 1.0, 0.5), [0, 0, 255]);
        assert_eq!(color(HueMode::Rgb, 0.5, 1.0, 0.5), [0, 255, 255]);
    }

    #[test]
    fn places_and_hues_go_back_and_forth() {
        for mode in HueMode::ALL {
            for i in 0..36 {
                let t = i as f32 / 36.0;
                assert!(
                    (from_hue(mode, to_hue(mode, t)) - t).abs() < 1e-5,
                    "{mode:?} {t}"
                );
            }
        }
    }

    #[test]
    fn ramps_keep_their_ends_and_equal_ends_stay_put() {
        let (a, b) = ([200, 30, 40, 255], [20, 60, 220, 100]);
        for mode in HueMode::ALL {
            for path in [Path::Short, Path::Long] {
                let r = Ramp {
                    mode,
                    curve: Curve::Smooth,
                    path,
                };
                let out = ramp(r, a, b, 7);
                assert_eq!(out.len(), 7);
                assert_eq!((out[0], out[6]), (a, b), "{mode:?} {path:?}");
            }
            let same = ramp(
                Ramp {
                    mode,
                    ..Ramp::default()
                },
                a,
                a,
                5,
            );
            assert_eq!(same, vec![a; 5]);
        }
    }

    #[test]
    fn the_long_way_turns_through_the_other_hues() {
        let r = |path| Ramp {
            mode: HueMode::Rgb,
            curve: Curve::Linear,
            path,
        };
        let (red, yellow) = ([255, 0, 0, 255], [255, 255, 0, 255]);
        let short = ramp(r(Path::Short), red, yellow, 3)[1];
        assert_eq!(&short[..3], &[255, 128, 0], "orange between them");
        let long = ramp(r(Path::Long), red, yellow, 3)[1];
        let [h, _, _] = to_hsl([long[0], long[1], long[2]]);
        // Half of the five sixths the other way from red: 210 degrees, a blue.
        assert!((h - 7.0 / 12.0).abs() < 0.01, "blue the other way: {h}");
    }

    #[test]
    fn a_ramp_to_white_keeps_the_hue() {
        let out = ramp(Ramp::default(), [40, 80, 200, 255], [255; 4], 5);
        let [h0, _, _] = place(HueMode::Oklab, [40, 80, 200]);
        let [h2, _, _] = place(HueMode::Oklab, [out[2][0], out[2][1], out[2][2]]);
        assert!((h0 - h2).abs() < 0.02);
    }

    #[test]
    fn a_wheel_starts_at_red() {
        let w = wheel(HueMode::Ryb, 12, 1.0, 0.5);
        assert_eq!(w.len(), 12);
        assert_eq!(w[0], [255, 0, 0]);
        assert_eq!(w[4], [255, 255, 0]);
    }

    #[test]
    fn hue_shifted_ramps_keep_the_middle_and_lean_apart_at_the_ends() {
        use crate::ok::{okhsl_from_srgb, unit};
        let base = [200, 60, 60];
        let r = hue_shifted(base, 7, 0.08, 0.7);
        assert_eq!(r.len(), 7);
        assert_eq!(r[3], base, "the middle step is the starting color");
        let h = |c: [u8; 3]| okhsl_from_srgb(unit(c)).h;
        let (dark, light) = (toward(h(base), h(r[0])), toward(h(base), h(r[6])));
        assert!(
            dark * light < 0.0,
            "the ends lean to opposite sides: {dark} {light}"
        );
        assert!(
            toward(h(base), COOL).signum() == dark.signum(),
            "shadows toward blue"
        );
        let l = |c: [u8; 3]| okhsl_from_srgb(unit(c)).l;
        assert!(r.windows(2).all(|w| l(w[0]) < l(w[1])), "darkest first");
        assert_eq!(hue_shifted(base, 1, 0.1, 0.5), vec![base]);
        assert_eq!(hue_shifted([10, 200, 90], 4, 0.0, 0.0).len(), 4);
    }
}
