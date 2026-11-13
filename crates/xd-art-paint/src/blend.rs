//! Blend modes: how a layer's color combines with the color below it.
//!
//! Colors are straight (not premultiplied) RGBA with 8 bits per channel. With `s` the
//! layer's pixel, `b` the pixel below and `B` the mode's formula on channels in `0..=1`,
//! the result is the usual separable compositing:
//!
//! ```text
//! a = as + ab (1 - as)
//! c = (as (1 - ab) cs + as ab B(cb, cs) + (1 - as) ab cb) / a
//! ```
//!
//! So where nothing is below, the layer shows as it is; where the layer is transparent,
//! the bottom shows as it is; and the formula only matters where both are there. The
//! formulas are the standard ones from the W3C compositing specification.

use xd_art_doc::color::Rgba;
use xd_art_doc::layer::Blend;

/// The mode's formula on one channel, `b` below and `s` on top, both in `0..=1`.
#[must_use]
pub fn channel(mode: Blend, b: f32, s: f32) -> f32 {
    match mode {
        Blend::Normal => s,
        Blend::Multiply => b * s,
        Blend::Screen => b + s - b * s,
        Blend::Overlay => {
            if b <= 0.5 {
                2.0 * b * s
            } else {
                let s2 = 2.0 * b - 1.0;
                s2 + s - s2 * s
            }
        }
        Blend::Darken => b.min(s),
        Blend::Lighten => b.max(s),
        Blend::Addition => (b + s).min(1.0),
        Blend::Subtract => (b - s).max(0.0),
        Blend::Difference => (b - s).abs(),
        Blend::ColorDodge => {
            if b == 0.0 {
                0.0
            } else if s >= 1.0 {
                1.0
            } else {
                (b / (1.0 - s)).min(1.0)
            }
        }
        Blend::ColorBurn => {
            if b >= 1.0 {
                1.0
            } else if s <= 0.0 {
                0.0
            } else {
                1.0 - ((1.0 - b) / s).min(1.0)
            }
        }
    }
}

/// `top` over `bottom` with `mode`, the top's alpha first scaled by `opacity`.
///
/// ```
/// use xd_art_doc::layer::Blend;
/// use xd_art_paint::blend::blend;
///
/// // Half transparent red over opaque blue.
/// assert_eq!(blend(Blend::Normal, [0, 0, 255, 255], [255, 0, 0, 128], 255), [128, 0, 127, 255]);
/// // Multiply with white changes nothing.
/// assert_eq!(blend(Blend::Multiply, [10, 20, 30, 255], [255, 255, 255, 255], 255), [10, 20, 30, 255]);
/// ```
#[must_use]
pub fn blend(mode: Blend, bottom: Rgba, top: Rgba, opacity: u8) -> Rgba {
    let a_s = f32::from(top[3]) * f32::from(opacity) / (255.0 * 255.0);
    if a_s <= 0.0 {
        return bottom;
    }
    let a_b = f32::from(bottom[3]) / 255.0;
    if a_b <= 0.0 && opacity == 255 {
        return top;
    }
    let a = a_s + a_b * (1.0 - a_s);
    let mut out = [0; 4];
    for i in 0..3 {
        let cs = f32::from(top[i]) / 255.0;
        let cb = f32::from(bottom[i]) / 255.0;
        let mixed = channel(mode, cb, cs);
        let c = (a_s * (1.0 - a_b) * cs + a_s * a_b * mixed + (1.0 - a_s) * a_b * cb) / a;
        out[i] = to_byte(c);
    }
    out[3] = to_byte(a);
    out
}

fn to_byte(v: f32) -> u8 {
    (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = [255, 0, 0, 255];
    const GRAY: Rgba = [128, 128, 128, 255];
    const CLEAR: Rgba = [0; 4];

    #[test]
    fn every_mode_leaves_empty_areas_alone() {
        for mode in Blend::ALL {
            assert_eq!(blend(mode, GRAY, CLEAR, 255), GRAY, "{mode:?}");
            assert_eq!(blend(mode, CLEAR, RED, 255), RED, "{mode:?}");
            assert_eq!(blend(mode, GRAY, RED, 0), GRAY, "{mode:?}");
        }
    }

    #[test]
    fn opaque_results() {
        let b = [200, 100, 50, 255];
        let s = [100, 200, 50, 255];
        let r = |m| blend(m, b, s, 255);
        assert_eq!(r(Blend::Normal), s);
        assert_eq!(r(Blend::Multiply), [78, 78, 10, 255]);
        assert_eq!(r(Blend::Screen), [222, 222, 90, 255]);
        assert_eq!(r(Blend::Overlay), [188, 157, 20, 255]);
        assert_eq!(r(Blend::Darken), [100, 100, 50, 255]);
        assert_eq!(r(Blend::Lighten), [200, 200, 50, 255]);
        assert_eq!(r(Blend::Addition), [255, 255, 100, 255]);
        assert_eq!(r(Blend::Subtract), [100, 0, 0, 255]);
        assert_eq!(r(Blend::Difference), [100, 100, 0, 255]);
        assert_eq!(r(Blend::ColorDodge), [255, 255, 62, 255]);
        assert_eq!(r(Blend::ColorBurn), [115, 57, 0, 255]);
    }

    #[test]
    fn opacity_scales_the_top() {
        assert_eq!(
            blend(Blend::Normal, [0, 0, 0, 255], [255, 255, 255, 255], 51),
            [51, 51, 51, 255]
        );
        let half = blend(Blend::Normal, CLEAR, RED, 128);
        assert_eq!(half, [255, 0, 0, 128]);
    }

    #[test]
    fn transparent_over_transparent_adds_alpha() {
        let out = blend(Blend::Normal, [0, 0, 255, 128], [255, 0, 0, 128], 255);
        assert_eq!(out[3], 192);
    }
}
