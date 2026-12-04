//! Gradients made of color keys: colors at positions from 0 to 1, mixed between
//! neighbours in a chosen color space.
//!
//! Before the first key the gradient is the first color, after the last the last one.
//! Between two keys the colors mix in:
//!
//! - RGB: the stored numbers, straight (quick, and what most programs do);
//! - linear light: the sRGB curve taken off, which keeps the middle of a ramp from
//!   going dark;
//! - CIELAB or Oklab: straight lines in a space made to look even;
//! - LCH: lightness, chroma and hue each on their own, the hue going the short way
//!   round, the long way, clockwise or counterclockwise.
//!
//! Alpha always mixes straight. A color at exactly a key's position is that key's color.
//!
//! ```
//! use xd_art_core::gradient::{Gradient, Key, Space};
//!
//! let g = Gradient::new(vec![Key::new(0.0, [0, 0, 0, 255]), Key::new(1.0, [255, 255, 255, 255])]);
//! assert_eq!(g.at(0.0), [0, 0, 0, 255]);
//! assert_eq!(g.at(1.0), [255, 255, 255, 255]);
//! let mut light = g.clone();
//! light.space = Space::Linear;
//! assert!(light.at(0.5)[0] > g.at(0.5)[0], "linear light is lighter in the middle");
//! ```

use crate::cielab::{self, Lab, Lch};
use crate::ok;

/// Which way round the hue turns between two LCH keys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hue {
    /// The shorter way.
    #[default]
    Short,
    /// The longer way.
    Long,
    /// Toward lower angles.
    Clockwise,
    /// Toward higher angles.
    Counterclockwise,
}

/// The space two keys mix in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Space {
    /// The stored RGB numbers.
    #[default]
    Rgb,
    /// Linear light.
    Linear,
    /// CIELAB.
    Lab,
    /// LCH, the hue turning as said.
    Lch(Hue),
    /// Oklab.
    Oklab,
}

/// How the segment after a key moves toward the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ease {
    /// Evenly.
    #[default]
    Linear,
    /// Slow at both ends, quick in the middle.
    Smooth,
    /// Slow at the start.
    In,
    /// Slow at the end.
    Out,
    /// Not at all: the key's color holds up to the next key.
    Step,
}

impl Ease {
    /// Every easing, in menu order.
    pub const ALL: [Self; 5] = [Self::Linear, Self::Smooth, Self::In, Self::Out, Self::Step];

    /// How far along the colors are at `f` of the way, both 0 to 1.
    #[must_use]
    pub fn at(self, f: f32) -> f32 {
        match self {
            Self::Linear => f,
            Self::Smooth => f * f * (3.0 - 2.0 * f),
            Self::In => f * f,
            Self::Out => 1.0 - (1.0 - f) * (1.0 - f),
            Self::Step => 0.0,
        }
    }
}

/// A color at a position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    /// Where, 0 to 1.
    pub at: f32,
    /// The color.
    pub color: [u8; 4],
    /// How the segment after it moves.
    pub ease: Ease,
}

impl Key {
    /// `color` at `at`, brought into `0..=1`.
    #[must_use]
    pub fn new(at: f32, color: [u8; 4]) -> Self {
        Self {
            at: if at.is_finite() {
                at.clamp(0.0, 1.0)
            } else {
                0.0
            },
            color,
            ease: Ease::Linear,
        }
    }
}

/// A gradient.
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
    /// The keys, kept in order of position.
    keys: Vec<Key>,
    /// The space between keys.
    pub space: Space,
}

impl Gradient {
    /// A gradient of `keys` (any order) in RGB. With no keys it is clear black.
    #[must_use]
    pub fn new(mut keys: Vec<Key>) -> Self {
        keys.sort_by(|a, b| a.at.total_cmp(&b.at));
        Self {
            keys,
            space: Space::Rgb,
        }
    }

    /// The keys, in order.
    #[must_use]
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }

    /// Adds a key, keeping the order.
    pub fn add(&mut self, k: Key) {
        let i = self.keys.partition_point(|x| x.at <= k.at);
        self.keys.insert(i, k);
    }

    /// Removes key `i`, unless it is the only one.
    pub fn remove(&mut self, i: usize) {
        if self.keys.len() > 1 && i < self.keys.len() {
            self.keys.remove(i);
        }
    }

    /// Moves key `i` to `at`, keeping the order; returns where it is now.
    pub fn move_key(&mut self, i: usize, at: f32) -> usize {
        let Some(mut k) = (i < self.keys.len()).then(|| self.keys.remove(i)) else {
            return i;
        };
        k.at = Key::new(at, k.color).at;
        let j = self.keys.partition_point(|x| x.at <= k.at);
        self.keys.insert(j, k);
        j
    }

    /// Sets how the segment after key `i` moves.
    pub fn set_ease(&mut self, i: usize, ease: Ease) {
        if let Some(k) = self.keys.get_mut(i) {
            k.ease = ease;
        }
    }

    /// Sets key `i`'s color.
    pub fn recolor(&mut self, i: usize, color: [u8; 4]) {
        if let Some(k) = self.keys.get_mut(i) {
            k.color = color;
        }
    }

    /// The color at `t` (0 to 1).
    #[must_use]
    pub fn at(&self, t: f32) -> [u8; 4] {
        let (Some(first), Some(last)) = (self.keys.first(), self.keys.last()) else {
            return [0; 4];
        };
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if t <= first.at {
            return first.color;
        }
        if t >= last.at {
            return last.color;
        }
        let i = self.keys.partition_point(|k| k.at <= t);
        let (a, b) = (self.keys[i - 1], self.keys[i]);
        let span = b.at - a.at;
        if span <= 0.0 {
            return b.color;
        }
        mix(a.color, b.color, a.ease.at((t - a.at) / span), self.space)
    }
}

/// `a` and `b` mixed `f` (0 is `a`) in `space`.
#[must_use]
pub fn mix(a: [u8; 4], b: [u8; 4], f: f32, space: Space) -> [u8; 4] {
    let f = f.clamp(0.0, 1.0);
    let lerp = |x: f32, y: f32| x + (y - x) * f;
    let alpha = lerp(f32::from(a[3]), f32::from(b[3])).round() as u8;
    let (ra, rb) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let rgb: [u8; 3] = match space {
        Space::Rgb => {
            std::array::from_fn(|i| lerp(f32::from(ra[i]), f32::from(rb[i])).round() as u8)
        }
        Space::Linear => {
            let (la, lb) = (
                ok::unit(ra).map(ok::to_linear),
                ok::unit(rb).map(ok::to_linear),
            );
            ok::bytes(std::array::from_fn(|i| ok::from_linear(lerp(la[i], lb[i]))))
        }
        Space::Oklab => {
            let (la, lb) = (ok::from_srgb(ok::unit(ra)), ok::from_srgb(ok::unit(rb)));
            let m = ok::Lab {
                l: lerp(la.l, lb.l),
                a: lerp(la.a, lb.a),
                b: lerp(la.b, lb.b),
            };
            ok::bytes(ok::to_srgb(m).0)
        }
        Space::Lab | Space::Lch(_) => {
            let f = f64::from(f);
            let (la, lb) = (
                cielab::from_srgb(cielab::unit(ra)),
                cielab::from_srgb(cielab::unit(rb)),
            );
            let lerp = |x: f64, y: f64| x + (y - x) * f;
            let m = match space {
                Space::Lch(way) => {
                    let (ca, cb) = (cielab::lch(la), cielab::lch(lb));
                    // A gray has no hue of its own: it takes the other end's.
                    let ha = if ca.c < 1e-6 { cb.h } else { ca.h };
                    let hb = if cb.c < 1e-6 { ha } else { cb.h };
                    cielab::lab(Lch {
                        l: lerp(ca.l, cb.l),
                        c: lerp(ca.c, cb.c),
                        h: ha + turn(ha, hb, way) * f,
                    })
                }
                _ => Lab {
                    l: lerp(la.l, lb.l),
                    a: lerp(la.a, lb.a),
                    b: lerp(la.b, lb.b),
                },
            };
            cielab::bytes(cielab::to_srgb(m).0)
        }
    };
    if f <= 0.0 {
        return a;
    }
    if f >= 1.0 {
        return b;
    }
    [rgb[0], rgb[1], rgb[2], alpha]
}

/// The degrees hue `from` turns to reach `to` the way `h` says.
#[must_use]
pub fn turn(from: f64, to: f64, h: Hue) -> f64 {
    let d = (to - from).rem_euclid(360.0);
    let short = if d > 180.0 { d - 360.0 } else { d };
    match h {
        Hue::Short => short,
        Hue::Long if short == 0.0 => 0.0,
        Hue::Long => short - 360.0 * short.signum(),
        Hue::Counterclockwise => d,
        Hue::Clockwise if d == 0.0 => 0.0,
        Hue::Clockwise => d - 360.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn two(a: [u8; 4], b: [u8; 4]) -> Gradient {
        Gradient::new(vec![Key::new(0.0, a), Key::new(1.0, b)])
    }

    #[test]
    fn the_ends_are_exact_in_every_space() {
        let (a, b) = ([200, 30, 40, 255], [20, 60, 220, 90]);
        for space in [
            Space::Rgb,
            Space::Linear,
            Space::Lab,
            Space::Lch(Hue::Short),
            Space::Lch(Hue::Long),
            Space::Oklab,
        ] {
            let g = Gradient { space, ..two(a, b) };
            assert_eq!((g.at(0.0), g.at(1.0)), (a, b), "{space:?}");
            assert_eq!((g.at(-3.0), g.at(9.0)), (a, b), "outside the range");
        }
    }

    #[test]
    fn one_key_is_one_color_and_none_is_clear() {
        let g = Gradient::new(vec![Key::new(0.4, [9, 8, 7, 6])]);
        assert!([0.0, 0.4, 0.9].iter().all(|&t| g.at(t) == [9, 8, 7, 6]));
        assert_eq!(Gradient::new(Vec::new()).at(0.5), [0; 4]);
    }

    #[test]
    fn a_gradient_read_backwards_is_its_mirror() {
        let (a, b) = ([255, 0, 0, 255], [0, 0, 255, 255]);
        for space in [Space::Rgb, Space::Lab, Space::Oklab] {
            let g = Gradient { space, ..two(a, b) };
            let m = Gradient { space, ..two(b, a) };
            for i in 0..=10 {
                let t = i as f32 / 10.0;
                let (x, y) = (g.at(t), m.at(1.0 - t));
                assert!((0..4).all(|k| x[k].abs_diff(y[k]) <= 1), "{space:?} {t}");
            }
        }
    }

    #[test]
    fn keys_stay_in_order_while_edited() {
        let mut g = two([0; 4], [255; 4]);
        g.add(Key::new(0.5, [255, 0, 0, 255]));
        assert_eq!(
            g.at(0.5),
            [255, 0, 0, 255],
            "a key's own color at its place"
        );
        let j = g.move_key(1, 0.9);
        assert_eq!(j, 1);
        let j = g.move_key(0, 0.95);
        assert_eq!((j, g.keys()[0].color), (1, [255, 0, 0, 255]));
        g.remove(0);
        g.remove(0);
        g.remove(0);
        assert_eq!(g.keys().len(), 1, "the last key stays");
    }

    #[test]
    fn lch_hue_paths_differ() {
        let (red, blue) = ([220, 40, 40, 255], [40, 40, 220, 255]);
        let short = Gradient {
            space: Space::Lch(Hue::Short),
            ..two(red, blue)
        }
        .at(0.5);
        let long = Gradient {
            space: Space::Lch(Hue::Long),
            ..two(red, blue)
        }
        .at(0.5);
        assert_ne!(short, long);
        assert_eq!(turn(350.0, 10.0, Hue::Short), 20.0);
        assert_eq!(turn(10.0, 350.0, Hue::Clockwise), -20.0);
    }

    #[test]
    fn easings_keep_their_ends_and_step_holds() {
        for e in Ease::ALL {
            if e != Ease::Step {
                assert_eq!((e.at(0.0), e.at(1.0)), (0.0, 1.0), "{e:?}");
            }
        }
        assert!(Ease::In.at(0.5) < 0.5 && Ease::Out.at(0.5) > 0.5);
        assert_eq!(Ease::Smooth.at(0.5), 0.5);
        let mut g = two([0, 0, 0, 255], [200, 200, 200, 255]);
        g.set_ease(0, Ease::Step);
        assert_eq!(g.at(0.99), [0, 0, 0, 255], "held");
        assert_eq!(g.at(1.0), [200, 200, 200, 255]);
        g.set_ease(0, Ease::In);
        assert!(g.at(0.5)[0] < 100);
    }
}
