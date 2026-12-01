//! Color adjust: exposure, gamma, contrast and brightness on every channel, then hue,
//! saturation and lightness.
//!
//! The channel part is one table of 256 values worked out once per run, so the cost is
//! a lookup per channel whatever the picture's size. In order, a value `v` (0 to 1):
//!
//! 1. exposure, in stops: multiplied by `2^stops` in linear light (the sRGB curve taken
//!    off and put back), as a camera's exposure would;
//! 2. gamma: raised to `1 / gamma`, so above 1 lightens the middle and keeps the ends;
//! 3. contrast, around the middle: either straight, `(v - 0.5) * k + 0.5`, or along an
//!    S curve (a logistic sigmoid scaled so 0 and 1 stay put), which softens instead of
//!    clipping where a straight line would cut (below 1 both flatten toward gray the
//!    same way);
//! 4. brightness, added.
//!
//! Hue, saturation and lightness then move as in the hue filter (`super::hue`). Alpha
//! stays. In an indexed sprite the palette changes, and every pixel using a color
//! follows it.

use xd_art_doc::color::{ColorMode, Rgba, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::hue::{Shift, Space, shift_color};
use super::{Target, apply, recolor_palette};
use crate::Result;

/// How contrast is applied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Contrast {
    /// A straight line through the middle.
    #[default]
    Linear,
    /// An S curve through the middle, gentle at the ends.
    Sigmoid,
}

/// The settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adjust {
    /// Stops of exposure, -4 to 4.
    pub exposure: f32,
    /// Gamma, 0.2 to 5; 1 changes nothing.
    pub gamma: f32,
    /// Contrast, 0 to 4; 1 changes nothing.
    pub contrast: f32,
    /// How contrast is applied.
    pub curve: Contrast,
    /// Brightness, -1 to 1.
    pub brightness: f32,
    /// Degrees of hue, -180 to 180.
    pub hue: f32,
    /// Points of saturation, -100 to 100.
    pub saturation: f32,
    /// Points of lightness, -100 to 100.
    pub lightness: f32,
}

impl Default for Adjust {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            gamma: 1.0,
            contrast: 1.0,
            curve: Contrast::Linear,
            brightness: 0.0,
            hue: 0.0,
            saturation: 0.0,
            lightness: 0.0,
        }
    }
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// The S curve of strength `k` (more than 1 steepens, less flattens), through
/// (0, 0), (0.5, 0.5) and (1, 1).
fn sigmoid(v: f32, k: f32) -> f32 {
    if (k - 1.0).abs() < 1e-6 {
        return v;
    }
    let s = 4.0 * k;
    let f = |x: f32| 1.0 / (1.0 + (-s * (x - 0.5)).exp());
    let (lo, hi) = (f(0.0), f(1.0));
    (f(v) - lo) / (hi - lo)
}

impl Adjust {
    /// The table every channel value goes through.
    #[must_use]
    pub fn table(&self) -> [u8; 256] {
        let gain = 2f32.powf(self.exposure.clamp(-4.0, 4.0));
        let gamma = self.gamma.clamp(0.2, 5.0);
        let k = self.contrast.clamp(0.0, 4.0);
        let b = self.brightness.clamp(-1.0, 1.0);
        std::array::from_fn(|i| {
            let mut v = i as f32 / 255.0;
            if gain != 1.0 {
                v = from_linear((to_linear(v) * gain).min(1.0));
            }
            v = v.powf(1.0 / gamma);
            v = match self.curve {
                Contrast::Sigmoid if k > 1.0 => sigmoid(v, k),
                // Lowering contrast flattens toward gray the same either way.
                _ => (v - 0.5) * k + 0.5,
            };
            ((v + b).clamp(0.0, 1.0) * 255.0).round() as u8
        })
    }

    fn shift(&self) -> Shift {
        Shift {
            space: Space::Hsl,
            hue: self.hue,
            saturation: self.saturation,
            lightness: self.lightness,
            ..Shift::default()
        }
    }

    /// Whether it changes nothing.
    #[must_use]
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

/// `c` adjusted with `table` (from [`Adjust::table`]) and `a`'s hue shift.
#[must_use]
pub fn adjust_color(a: &Adjust, table: &[u8; 256], c: Rgba) -> Rgba {
    let t = [
        table[usize::from(c[0])],
        table[usize::from(c[1])],
        table[usize::from(c[2])],
        c[3],
    ];
    let sh = a.shift();
    if sh.is_none() { t } else { shift_color(&sh, t) }
}

/// `img` (RGBA) adjusted.
#[must_use]
pub fn adjust(img: &Image, a: &Adjust) -> Image {
    let table = a.table();
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            out.set(x as i32, y as i32, pack(adjust_color(a, &table, c)));
        }
    }
    out
}

/// Adjusts the cels of `target` (the palette of an indexed sprite) as one undo step.
/// Returns how many pixels or palette colors changed.
///
/// # Errors
///
/// A layer cannot be drawn on, or a frame is past the end.
pub fn adjust_in(s: &mut Sprite, target: &Target, a: &Adjust) -> Result<usize> {
    if s.mode() == ColorMode::Indexed {
        let table = a.table();
        return recolor_palette(s, "color adjust", target, |c| adjust_color(a, &table, c));
    }
    apply(s, "color adjust", target, |img| adjust(img, a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_change_nothing() {
        let t = Adjust::default().table();
        assert!((0..256).all(|i| t[i] == i as u8));
        let c = [12, 200, 99, 7];
        assert_eq!(adjust_color(&Adjust::default(), &t, c), c);
    }

    #[test]
    fn each_part_moves_values_the_right_way() {
        let t = |a: Adjust| a.table();
        let lighter = t(Adjust {
            exposure: 1.0,
            ..Adjust::default()
        });
        assert!(lighter[128] > 128 && lighter[0] == 0);
        let gamma = t(Adjust {
            gamma: 2.0,
            ..Adjust::default()
        });
        assert!(
            gamma[64] > 64 && gamma[0] == 0 && gamma[255] == 255,
            "ends kept"
        );
        let flat = t(Adjust {
            contrast: 0.0,
            ..Adjust::default()
        });
        assert!(flat.iter().all(|&v| v == 128));
        let bright = t(Adjust {
            brightness: 0.5,
            ..Adjust::default()
        });
        assert_eq!(bright[0], 128);
        assert_eq!(bright[200], 255);
    }

    #[test]
    fn the_s_curve_steepens_the_middle_and_keeps_the_ends() {
        let s = Adjust {
            contrast: 2.0,
            curve: Contrast::Sigmoid,
            ..Adjust::default()
        }
        .table();
        let line = Adjust {
            contrast: 2.0,
            ..Adjust::default()
        }
        .table();
        assert_eq!((s[0], s[255]), (0, 255));
        assert!(
            (128..=129).contains(&s[128]),
            "128 is a hair above the middle"
        );
        assert!(s[100] < 100 && s[160] > 160, "steeper in the middle");
        assert!(
            s[40] > line[40],
            "softer than the straight line near the dark end"
        );
        assert!(s.windows(2).all(|w| w[0] <= w[1]), "never goes back down");
    }

    #[test]
    fn hue_saturation_and_lightness_follow_the_table() {
        let a = Adjust {
            hue: 120.0,
            ..Adjust::default()
        };
        assert_eq!(
            adjust_color(&a, &a.table(), [255, 0, 0, 255]),
            [0, 255, 0, 255]
        );
    }
}
