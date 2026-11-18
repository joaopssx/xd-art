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
//! formulas are the standard ones from the W3C compositing specification, including
//! its four non-separable modes (hue, saturation, color, luminosity), which work on the
//! three channels together through the spec's lightness `0.3 r + 0.59 g + 0.11 b`.

use xd_art_doc::color::Rgba;
use xd_art_doc::layer::Blend;

/// The mode's formula on one channel, `b` below and `s` on top, both in `0..=1`.
#[must_use]
pub fn channel(mode: Blend, b: f32, s: f32) -> f32 {
    match mode {
        // The non-separable ones are worked out on whole colors in `mixed`; per channel
        // they act like normal.
        Blend::Normal | Blend::Hue | Blend::Saturation | Blend::Color | Blend::Luminosity => s,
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
        Blend::HardLight => channel(Blend::Overlay, s, b),
        Blend::SoftLight => {
            if s <= 0.5 {
                b - (1.0 - 2.0 * s) * b * (1.0 - b)
            } else {
                let d = if b <= 0.25 {
                    ((16.0 * b - 12.0) * b + 4.0) * b
                } else {
                    b.sqrt()
                };
                b + (2.0 * s - 1.0) * (d - b)
            }
        }
        Blend::Exclusion => b + s - 2.0 * b * s,
    }
}

fn lum(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn clip_color(c: [f32; 3]) -> [f32; 3] {
    let l = lum(c);
    let n = c[0].min(c[1]).min(c[2]);
    let x = c[0].max(c[1]).max(c[2]);
    let mut out = c;
    for v in &mut out {
        if n < 0.0 {
            *v = l + (*v - l) * l / (l - n);
        }
        if x > 1.0 {
            *v = l + (*v - l) * (1.0 - l) / (x - l);
        }
    }
    out
}

fn set_lum(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - lum(c);
    clip_color([c[0] + d, c[1] + d, c[2] + d])
}

fn sat(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn set_sat(c: [f32; 3], s: f32) -> [f32; 3] {
    let (mn, mx) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if mx <= mn {
        return [0.0; 3];
    }
    c.map(|v| (v - mn) * s / (mx - mn))
}

/// The mode's result on a whole color, `b` below and `s` on top, channels in `0..=1`.
#[must_use]
pub fn mixed(mode: Blend, b: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    match mode {
        Blend::Hue => set_lum(set_sat(s, sat(b)), lum(b)),
        Blend::Saturation => set_lum(set_sat(b, sat(s)), lum(b)),
        Blend::Color => set_lum(s, lum(b)),
        Blend::Luminosity => set_lum(b, lum(s)),
        m => [
            channel(m, b[0], s[0]),
            channel(m, b[1], s[1]),
            channel(m, b[2], s[2]),
        ],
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
    let unit = |c: Rgba| [0, 1, 2].map(|i| f32::from(c[i]) / 255.0);
    let (cs, cb) = (unit(top), unit(bottom));
    let m = mixed(mode, cb, cs);
    let mut out = [0; 4];
    for i in 0..3 {
        let c = (a_s * (1.0 - a_b) * cs[i] + a_s * a_b * m[i] + (1.0 - a_s) * a_b * cb[i]) / a;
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

    /// Values worked out from the W3C formulas by hand, opaque over opaque.
    #[test]
    fn the_newer_modes_match_the_spec() {
        let c = |m, b: Rgba, s: Rgba| blend(m, b, s, 255);
        // Hard light with a light top screens: 0.4 under 0.8 gives 1 - 0.6 * 0.4 = 0.76.
        assert_eq!(
            c(Blend::HardLight, [102, 102, 102, 255], [204, 204, 204, 255])[0],
            194
        );
        // Soft light with a dark top darkens a little: 0.5 under 0.25 gives 0.375.
        assert_eq!(
            c(Blend::SoftLight, [128, 128, 128, 255], [64, 64, 64, 255])[0],
            96
        );
        // Exclusion of 128 and 128 is 127.5 before rounding.
        assert_eq!(c(Blend::Exclusion, GRAY, GRAY)[0], 127);
        // Luminosity of white over red keeps red's hue at white's lightness: clipped
        // to white.
        assert_eq!(c(Blend::Luminosity, RED, [255; 4]), [255, 255, 255, 255]);
        // Color of pure blue over mid gray: blue's hue and saturation at gray's
        // lightness 0.5: (0, 0, 1) moved up by 0.39 and clipped.
        let col = c(Blend::Color, GRAY, [0, 0, 255, 255]);
        assert!(col[2] > col[0] && col[0] == col[1], "{col:?}");
        let l = |p: Rgba| 0.3 * f32::from(p[0]) + 0.59 * f32::from(p[1]) + 0.11 * f32::from(p[2]);
        assert!((l(col) - 128.0).abs() < 2.0, "lightness kept: {col:?}");
        // Saturation of a gray top makes the bottom gray.
        let g = c(Blend::Saturation, RED, GRAY);
        assert_eq!((g[0], g[1]), (g[1], g[2]), "{g:?}");
        // Hue of green over red: green's hue at red's saturation and lightness.
        let h = c(Blend::Hue, RED, [0, 255, 0, 255]);
        assert!(h[1] > h[0] && h[1] > h[2], "{h:?}");
    }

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
