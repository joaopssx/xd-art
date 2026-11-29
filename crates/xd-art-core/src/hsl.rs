//! HSL and HSV: the cheap cylinders around RGB, for bars and wheels that follow the
//! way screens mix light. Hue is a turn, saturation, lightness and value `0..=1`.
//!
//! ```
//! use xd_art_core::hsl::{from_hsl, to_hsl};
//!
//! assert_eq!(to_hsl([0, 0, 255]), [2.0 / 3.0, 1.0, 0.5]);
//! assert_eq!(from_hsl([0.0, 1.0, 0.5]), [255, 0, 0]);
//! ```

use crate::ok;

/// HSL from 8-bit RGB: hue a turn, saturation and lightness `0..=1`.
#[must_use]
pub fn to_hsl(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = ok::unit(c);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = f32::midpoint(max, min);
    let d = max - min;
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    [hue(r, g, b, max, d), s.clamp(0.0, 1.0), l]
}

/// 8-bit RGB from HSL.
#[must_use]
pub fn from_hsl([h, s, l]: [f32; 3]) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    sector(h, c, l - c / 2.0)
}

/// HSV from 8-bit RGB: hue a turn, saturation and value `0..=1`.
#[must_use]
pub fn to_hsv(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = ok::unit(c);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    if d <= 0.0 {
        return [0.0, 0.0, max];
    }
    [hue(r, g, b, max, d), d / max, max]
}

/// 8-bit RGB from HSV.
#[must_use]
pub fn from_hsv([h, s, v]: [f32; 3]) -> [u8; 3] {
    let c = v * s;
    sector(h, c, v - c)
}

fn hue(r: f32, g: f32, b: f32, max: f32, d: f32) -> f32 {
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0).rem_euclid(1.0)
}

/// The color of hue `h` with chroma `c`, every channel raised by `m`.
fn sector(h: f32, c: f32, m: f32) -> [u8; 3] {
    let h6 = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (h6 % 2.0 - 1.0).abs());
    let [r, g, b] = match h6 as u32 {
        0 => [c, x, 0.0],
        1 => [x, c, 0.0],
        2 => [0.0, c, x],
        3 => [0.0, x, c],
        4 => [x, 0.0, c],
        _ => [c, 0.0, x],
    };
    ok::bytes([r + m, g + m, b + m])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_and_hsv_round_trip() {
        for c in [
            [255, 0, 0],
            [12, 200, 90],
            [128, 128, 128],
            [0, 0, 0],
            [250, 240, 10],
        ] {
            assert_eq!(from_hsl(to_hsl(c)), c, "hsl {c:?}");
            assert_eq!(from_hsv(to_hsv(c)), c, "hsv {c:?}");
        }
    }
}
