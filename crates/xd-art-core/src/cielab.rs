//! CIE XYZ, CIELAB and its cylinder LCH, by the CIE formulas with the D65 white.
//!
//! [`crate::color::to_lab`] keeps the original converter's simplifications, on purpose,
//! so its palette matching stays the same; this module is the plain standard, for
//! blending and measuring colors in Studio. Colors are `f64`; sRGB is gamma encoded,
//! `0..=1`; L runs 0 to 100, a and b about -128 to 127, hue in degrees `0..360`.
//!
//! ```
//! use xd_art_core::cielab::{from_srgb, to_srgb};
//!
//! let red = from_srgb([1.0, 0.0, 0.0]);
//! assert!((red.l - 53.24).abs() < 0.01);
//! let tan = [0.5, 0.4, 0.3];
//! let (back, clipped) = to_srgb(from_srgb(tan));
//! assert!(!clipped && (0..3).all(|i| (back[i] - tan[i]).abs() < 1e-6));
//! ```

/// The D65 white point in XYZ, Y = 1.
pub const WHITE: [f64; 3] = [0.950_47, 1.0, 1.088_83];

/// Linear sRGB to XYZ, rows of the matrix.
const TO_XYZ: [[f64; 3]; 3] = [
    [0.412_456_4, 0.357_576_1, 0.180_437_5],
    [0.212_672_9, 0.715_152_2, 0.072_175_0],
    [0.019_333_9, 0.119_192_0, 0.950_304_1],
];

/// XYZ to linear sRGB, the inverse of [`TO_XYZ`].
const FROM_XYZ: [[f64; 3]; 3] = [
    [3.240_454_2, -1.537_138_5, -0.498_531_4],
    [-0.969_266_0, 1.876_010_8, 0.041_556_0],
    [0.055_643_4, -0.204_025_9, 1.057_225_2],
];

/// A CIELAB color.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lab {
    /// Lightness, 0 to 100.
    pub l: f64,
    /// Green (negative) to red (positive).
    pub a: f64,
    /// Blue (negative) to yellow (positive).
    pub b: f64,
}

/// A CIELAB color as lightness, chroma and hue angle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lch {
    /// Lightness, 0 to 100.
    pub l: f64,
    /// Chroma, the distance from gray.
    pub c: f64,
    /// Hue, degrees `0..360`.
    pub h: f64,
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

fn times(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// Gamma encoded sRGB to XYZ.
#[must_use]
pub fn xyz(rgb: [f64; 3]) -> [f64; 3] {
    times(&TO_XYZ, rgb.map(to_linear))
}

/// XYZ to gamma encoded sRGB, possibly outside `0..=1`.
#[must_use]
pub fn xyz_to_srgb(xyz: [f64; 3]) -> [f64; 3] {
    times(&FROM_XYZ, xyz).map(|v| {
        if v < 0.0 {
            -from_linear(-v)
        } else {
            from_linear(v)
        }
    })
}

const E: f64 = 216.0 / 24_389.0;
const K: f64 = 24_389.0 / 27.0;

/// XYZ to CIELAB.
#[must_use]
pub fn lab_of_xyz(v: [f64; 3]) -> Lab {
    let f = |t: f64| {
        if t > E {
            t.cbrt()
        } else {
            (K * t + 16.0) / 116.0
        }
    };
    let [fx, fy, fz] = [0, 1, 2].map(|i| f(v[i] / WHITE[i]));
    Lab {
        l: 116.0 * fy - 16.0,
        a: 500.0 * (fx - fy),
        b: 200.0 * (fy - fz),
    }
}

/// CIELAB to XYZ.
#[must_use]
pub fn xyz_of_lab(c: Lab) -> [f64; 3] {
    let fy = (c.l + 16.0) / 116.0;
    let (fx, fz) = (fy + c.a / 500.0, fy - c.b / 200.0);
    let inv = |f: f64| {
        let t = f * f * f;
        if t > E { t } else { (116.0 * f - 16.0) / K }
    };
    let y = if c.l > K * E { fy * fy * fy } else { c.l / K };
    [inv(fx) * WHITE[0], y * WHITE[1], inv(fz) * WHITE[2]]
}

/// Gamma encoded sRGB to CIELAB.
#[must_use]
pub fn from_srgb(rgb: [f64; 3]) -> Lab {
    lab_of_xyz(xyz(rgb))
}

/// CIELAB to gamma encoded sRGB, inside `0..=1`. A color outside sRGB keeps its
/// lightness and hue while its chroma is reduced until it fits (by halving the step
/// twenty times); the flag says whether that happened.
#[must_use]
pub fn to_srgb(c: Lab) -> ([f64; 3], bool) {
    // The two matrices are the published ones, seven digits each, and are inverses
    // only to about 1e-7, so colors on the edge of sRGB come back a hair outside.
    const EPS: f64 = 1e-6;
    let fits = |c: Lab| {
        let v = xyz_to_srgb(xyz_of_lab(c));
        v.iter()
            .all(|x| (-EPS..=1.0 + EPS).contains(x))
            .then_some(v)
    };
    let c = Lab {
        l: c.l.clamp(0.0, 100.0),
        ..c
    };
    if let Some(v) = fits(c) {
        return (v.map(|x| x.clamp(0.0, 1.0)), false);
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..20 {
        let mid = f64::midpoint(lo, hi);
        let t = Lab {
            l: c.l,
            a: c.a * mid,
            b: c.b * mid,
        };
        if fits(t).is_some() {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let v = xyz_to_srgb(xyz_of_lab(Lab {
        l: c.l,
        a: c.a * lo,
        b: c.b * lo,
    }));
    (v.map(|x| x.clamp(0.0, 1.0)), true)
}

/// CIELAB to LCH.
#[must_use]
pub fn lch(c: Lab) -> Lch {
    Lch {
        l: c.l,
        c: c.a.hypot(c.b),
        h: c.b.atan2(c.a).to_degrees().rem_euclid(360.0),
    }
}

/// LCH to CIELAB.
#[must_use]
pub fn lab(c: Lch) -> Lab {
    let h = c.h.to_radians();
    Lab {
        l: c.l,
        a: c.c * h.cos(),
        b: c.c * h.sin(),
    }
}

/// 8-bit sRGB as `0..=1`.
#[must_use]
pub fn unit(c: [u8; 3]) -> [f64; 3] {
    c.map(|v| f64::from(v) / 255.0)
}

/// `0..=1` as 8-bit sRGB, rounded.
#[must_use]
pub fn bytes(c: [f64; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reference_colors_have_their_published_values() {
        // Worked out separately from the CIE formulas in double precision.
        let cases = [
            ([1.0, 1.0, 1.0], [100.0, 0.0, 0.0]),
            ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [53.241, 80.092, 67.203]),
            ([0.0, 1.0, 0.0], [87.735, -86.183, 83.179]),
            ([0.0, 0.0, 1.0], [32.297, 79.188, -107.860]),
            ([0.5, 0.5, 0.5], [53.389, 0.0, 0.0]),
        ];
        for (rgb, [l, a, b]) in cases {
            let c = from_srgb(rgb);
            assert!(
                (c.l - l).abs() < 0.005 && (c.a - a).abs() < 0.005 && (c.b - b).abs() < 0.005,
                "{rgb:?}: {c:?}"
            );
        }
        let w = xyz([1.0; 3]);
        assert!(
            (0..3).all(|i| (w[i] - WHITE[i]).abs() < 1e-4),
            "white is D65: {w:?}"
        );
    }

    #[test]
    fn every_8_bit_color_on_a_grid_comes_back() {
        for r in (0..=255u8).step_by(17) {
            for g in (0..=255u8).step_by(15) {
                for b in (0..=255u8).step_by(51) {
                    let c = [r, g, b];
                    let (back, clipped) = to_srgb(lab(lch(from_srgb(unit(c)))));
                    assert!(!clipped, "{c:?}");
                    assert_eq!(bytes(back), c);
                }
            }
        }
    }

    #[test]
    fn colors_outside_srgb_keep_lightness_and_hue() {
        let wild = Lch {
            l: 60.0,
            c: 150.0,
            h: 140.0,
        };
        let (rgb, clipped) = to_srgb(lab(wild));
        assert!(clipped);
        let back = lch(from_srgb(rgb));
        assert!(
            (back.l - 60.0).abs() < 0.5 && (back.h - 140.0).abs() < 1.0,
            "{back:?}"
        );
        assert!(back.c < 150.0);
        assert_eq!(lch(Lab::default()).c, 0.0);
    }
}
