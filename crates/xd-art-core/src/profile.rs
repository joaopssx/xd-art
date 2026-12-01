//! Color profiles: what the numbers of a picture mean as light.
//!
//! The same RGB triple is a different color in sRGB, in linear sRGB (the same
//! primaries without the curve) and in Display P3 (wider primaries, the sRGB curve).
//! Assigning a profile only says how to read the numbers; converting changes the
//! numbers so the colors look the same under the new profile. Conversion goes through
//! CIE XYZ with the D65 white: each profile's curve is taken off, its primaries' matrix
//! applied, and the other profile's inverse matrix and curve put on. Colors the target
//! cannot hold are clamped.
//!
//! ```
//! use xd_art_core::profile::{Profile, convert};
//!
//! let c = [200, 120, 40, 255];
//! assert_eq!(convert(c, Profile::Srgb, Profile::Srgb), c);
//! let lin = convert(c, Profile::Srgb, Profile::LinearSrgb);
//! assert!(lin[1] < c[1], "linear numbers are smaller in the middle");
//! ```

/// A color profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Profile {
    /// sRGB, the screen standard and what pixel art is made in.
    #[default]
    Srgb,
    /// sRGB primaries, no curve: numbers proportional to light.
    LinearSrgb,
    /// Display P3: wider primaries, the sRGB curve.
    DisplayP3,
    /// No profile: the numbers are taken as sRGB when they must be read as light.
    None,
}

impl Profile {
    /// Every profile, in menu order.
    pub const ALL: [Self; 4] = [Self::Srgb, Self::LinearSrgb, Self::DisplayP3, Self::None];

    /// Its name as stored with a sprite.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::LinearSrgb => "linear-srgb",
            Self::DisplayP3 => "display-p3",
            Self::None => "none",
        }
    }

    /// The profile stored under `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }

    fn curved(self) -> bool {
        !matches!(self, Self::LinearSrgb)
    }

    fn to_xyz(self) -> [[f64; 3]; 3] {
        match self {
            Self::DisplayP3 => P3_TO_XYZ,
            _ => SRGB_TO_XYZ,
        }
    }
}

const SRGB_TO_XYZ: [[f64; 3]; 3] = [
    [0.412_456_4, 0.357_576_1, 0.180_437_5],
    [0.212_672_9, 0.715_152_2, 0.072_175_0],
    [0.019_333_9, 0.119_192_0, 0.950_304_1],
];

/// Display P3 with the D65 white, from its published primaries.
const P3_TO_XYZ: [[f64; 3]; 3] = [
    [0.486_570_9, 0.265_667_7, 0.198_217_3],
    [0.228_974_6, 0.691_738_5, 0.079_286_9],
    [0.0, 0.045_113_4, 1.043_944_4],
];

fn inverse(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    let k = 1.0 / det;
    [
        [
            (e * i - f * h) * k,
            (c * h - b * i) * k,
            (b * f - c * e) * k,
        ],
        [
            (f * g - d * i) * k,
            (a * i - c * g) * k,
            (c * d - a * f) * k,
        ],
        [
            (d * h - e * g) * k,
            (b * g - a * h) * k,
            (a * e - b * d) * k,
        ],
    ]
}

fn times(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

fn to_linear(v: f64) -> f64 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(v: f64) -> f64 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// `c` with its color moved from profile `from` to `to`, alpha kept.
#[must_use]
pub fn convert(c: [u8; 4], from: Profile, to: Profile) -> [u8; 4] {
    if from == to || (from.to_xyz() == to.to_xyz() && from.curved() == to.curved()) {
        return c;
    }
    let mut v = [c[0], c[1], c[2]].map(|x| f64::from(x) / 255.0);
    if from.curved() {
        v = v.map(to_linear);
    }
    let xyz = times(&from.to_xyz(), v);
    let mut out = times(&inverse(to.to_xyz()), xyz).map(|x| x.clamp(0.0, 1.0));
    if to.curved() {
        out = out.map(from_linear);
    }
    let [r, g, b] = out.map(|x| (x * 255.0).round() as u8);
    [r, g, b, c[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_back_and_forth() {
        for p in Profile::ALL {
            assert_eq!(Profile::from_name(p.name()), Some(p));
        }
        assert_eq!(Profile::from_name("adobe-rgb"), None);
    }

    #[test]
    fn the_inverse_matrices_undo_their_matrices() {
        for m in [SRGB_TO_XYZ, P3_TO_XYZ] {
            let back = times(&inverse(m), times(&m, [0.3, 0.6, 0.9]));
            assert!((0..3).all(|i| (back[i] - [0.3, 0.6, 0.9][i]).abs() < 1e-12));
        }
    }

    #[test]
    fn going_there_and_back_keeps_colors_within_a_measured_tolerance() {
        let mut worst = [0u8; 2];
        for r in (0..=255u8).step_by(17) {
            for g in (0..=255u8).step_by(17) {
                for b in (0..=255u8).step_by(51) {
                    let c = [r, g, b, 200];
                    for (k, p) in [Profile::DisplayP3, Profile::LinearSrgb]
                        .into_iter()
                        .enumerate()
                    {
                        let back = convert(convert(c, Profile::Srgb, p), p, Profile::Srgb);
                        assert_eq!(back[3], 200);
                        let d = (0..3).map(|i| back[i].abs_diff(c[i])).max().unwrap_or(0);
                        worst[k] = worst[k].max(d);
                    }
                }
            }
        }
        // Measured on this grid: P3 7, linear 4. Both are 8-bit rounding of the
        // stored numbers, not lost colors: a strong green with no red has a little red
        // in P3, and red there comes from the difference of two large terms, so one
        // step of rounding shows as a few on the way back. Linear loses the darkest
        // steps the curve keeps.
        assert!(worst[0] <= 7, "{worst:?}");
        assert!(worst[1] <= 4, "{worst:?}");
    }

    #[test]
    fn white_and_black_stay_and_no_profile_reads_as_srgb() {
        for p in Profile::ALL {
            assert_eq!(
                convert([255, 255, 255, 9], Profile::Srgb, p),
                [255, 255, 255, 9]
            );
            assert_eq!(convert([0, 0, 0, 9], Profile::Srgb, p), [0, 0, 0, 9]);
        }
        assert_eq!(
            convert([10, 200, 30, 255], Profile::None, Profile::Srgb),
            [10, 200, 30, 255]
        );
        let p3 = convert([255, 0, 0, 255], Profile::Srgb, Profile::DisplayP3);
        assert!(p3[0] < 255 && p3[1] > 0, "sRGB red sits inside P3: {p3:?}");
    }
}
