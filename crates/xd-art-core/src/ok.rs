//! Oklab and the two picker spaces built on it, Okhsl and Okhsv.
//!
//! Oklab is the perceptual space Björn Ottosson published in 2020 ("A perceptual color
//! space for image processing"); Okhsl and Okhsv come from his follow-up ("Two new
//! color spaces for color picking"). Both articles give the matrices and the gamut
//! math; everything here is written from them. Okhsl's lightness and hue match what a
//! person sees far better than HSL's, which is why the color picker uses it.
//!
//! Colors are `f32`. sRGB here is gamma encoded, `0..=1` per channel; "linear" is
//! the same light without the curve. Hue is a turn, `0..1`.
//!
//! Not every Oklab color fits in sRGB. [`to_srgb`] brings one back inside by keeping
//! its lightness and hue and cutting its chroma where it meets the edge of sRGB, and
//! says whether it had to; [`Cusps`] keeps the edge's corner for many hues so a
//! picker can draw the gamut without working it out for every pixel.
//!
//! ```
//! use xd_art_core::ok::{self, Hsl};
//!
//! let red = ok::okhsl_from_srgb([1.0, 0.0, 0.0]);
//! let back = ok::okhsl_to_srgb(red);
//! assert!((back[0] - 1.0).abs() < 1e-3 && back[1].abs() < 1e-3);
//! assert_eq!(ok::okhsl_to_srgb(Hsl { h: 0.3, s: 0.5, l: 1.0 }), [1.0; 3]);
//! ```

use std::f32::consts::PI;

/// A color in Oklab: lightness `l` (0 black to 1 white) and the two opponent axes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lab {
    /// Lightness.
    pub l: f32,
    /// Green (negative) to red (positive).
    pub a: f32,
    /// Blue (negative) to yellow (positive).
    pub b: f32,
}

/// A color in Okhsl or Okhsv: hue as a turn, then saturation and lightness (or value),
/// each `0..=1`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsl {
    /// Hue, `0..1` of a turn.
    pub h: f32,
    /// Saturation.
    pub s: f32,
    /// Lightness (Okhsl) or value (Okhsv).
    pub l: f32,
}

/// Chroma below this is gray. The matrices in `f32` leave about 1e-6 of chroma on a
/// neutral gray, so the threshold sits well above that and well below any visible
/// color (a just noticeable chroma is around 0.002).
const GRAY: f32 = 1e-4;

/// The sRGB curve: gamma encoded to linear.
#[must_use]
pub fn to_linear(v: f32) -> f32 {
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The sRGB curve the other way: linear to gamma encoded.
#[must_use]
pub fn from_linear(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Linear sRGB to Oklab.
#[must_use]
pub fn from_linear_srgb([r, g, b]: [f32; 3]) -> Lab {
    let l = 0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    Lab {
        l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    }
}

/// Oklab to linear sRGB, possibly outside `0..=1`.
#[must_use]
pub fn to_linear_srgb(c: Lab) -> [f32; 3] {
    let l = c.l + 0.396_337_78 * c.a + 0.215_803_76 * c.b;
    let m = c.l - 0.105_561_346 * c.a - 0.063_854_17 * c.b;
    let s = c.l - 0.089_484_18 * c.a - 1.291_485_5 * c.b;
    let (l, m, s) = (l * l * l, m * m * m, s * s * s);
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

/// Gamma encoded sRGB to Oklab.
#[must_use]
pub fn from_srgb(c: [f32; 3]) -> Lab {
    from_linear_srgb(c.map(to_linear))
}

/// The linear channels of the color at lightness 1 and saturation `s` along hue
/// `(a, b)`; a negative one means outside sRGB.
fn channels(a: f32, b: f32, s: f32) -> [f32; 3] {
    to_linear_srgb(Lab {
        l: 1.0,
        a: s * a,
        b: s * b,
    })
}

/// Past this saturation every hue is outside sRGB (the most saturated, blue, is
/// about 0.7).
const TOP: f32 = 2.0;

/// The largest saturation (chroma over lightness) sRGB reaches along hue `(a, b)`,
/// a unit vector.
///
/// The edge is where a channel goes negative for good. That is not always the first
/// place a channel goes negative: at the hue of pure blue the slice of sRGB has a
/// notch, red dipping to about -0.007 a little before the corner and coming back.
/// Colors in the notch count as inside (they are clamped when shown), so pure blue
/// itself stays in the gamut.
///
/// The article's fitted polynomial with a Halley step finds the edge almost
/// everywhere; its answer is kept when the channel that goes negative just past it
/// stays negative, and otherwise the edge is found by scanning.
fn max_saturation(a: f32, b: f32) -> f32 {
    let s = fitted_saturation(a, b);
    if s.is_finite() && s > 0.0 && s < TOP {
        let past = channels(a, b, s * 1.002);
        let k = (0..3)
            .min_by(|&i, &j| past[i].total_cmp(&past[j]))
            .unwrap_or(0);
        let stays = [1.05, 1.25, 1.6, TOP / s]
            .iter()
            .all(|m| channels(a, b, s * m)[k] < 0.0);
        if past[k] < 0.0 && channels(a, b, s * 0.998)[k] >= 0.0 && stays {
            return s;
        }
    }
    scanned_saturation(a, b)
}

/// The edge by scanning: for each channel negative at [`TOP`], its last crossing from
/// positive to negative, refined by bisection; the edge is the nearest of those.
fn scanned_saturation(a: f32, b: f32) -> f32 {
    const STEPS: u16 = 256;
    let step = TOP / f32::from(STEPS);
    let top = channels(a, b, TOP);
    let mut edge = TOP;
    for k in (0..3).filter(|&k| top[k] < 0.0) {
        let at = |s: f32| channels(a, b, s)[k];
        let last = (0..STEPS)
            .rev()
            .find(|&i| at(f32::from(i) * step) >= 0.0)
            .unwrap_or(0);
        let (mut lo, mut hi) = (f32::from(last) * step, f32::from(last + 1) * step);
        for _ in 0..24 {
            let mid = 0.5 * (lo + hi);
            if at(mid) >= 0.0 {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        edge = edge.min(lo);
    }
    edge
}

/// The article's fit: which channel reaches zero first picks a polynomial, then one
/// Halley step on that channel.
fn fitted_saturation(a: f32, b: f32) -> f32 {
    // Which channel hits zero first decides the fit.
    let (k, w) = if -1.881_703_3 * a - 0.809_364_9 * b > 1.0 {
        (
            [
                1.190_862_8,
                1.765_767_3,
                0.596_626_4,
                0.755_152,
                0.567_712_4,
            ],
            [4.076_741_7, -3.307_711_6, 0.230_969_94],
        )
    } else if 1.814_441_1 * a - 1.194_452_8 * b > 1.0 {
        (
            [
                0.739_565_15,
                -0.459_544_04,
                0.082_854_27,
                0.125_410_7,
                0.145_032_04,
            ],
            [-1.268_438, 2.609_757_4, -0.341_319_38],
        )
    } else {
        (
            [
                1.357_336_5,
                -0.009_157_99,
                -1.151_302_1,
                -0.505_596_06,
                0.006_921_67,
            ],
            [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
        )
    };
    let mut s = k[0] + k[1] * a + k[2] * b + k[3] * a * a + k[4] * a * b;
    let kl = 0.396_337_78 * a + 0.215_803_76 * b;
    let km = -0.105_561_346 * a - 0.063_854_17 * b;
    let ks = -0.089_484_18 * a - 1.291_485_5 * b;
    // The article takes one step; a second one brings the purples, where the fit is
    // weakest, from about one 8-bit step off to well under one.
    for _ in 0..2 {
        let (l_, m_, s_) = (1.0 + s * kl, 1.0 + s * km, 1.0 + s * ks);
        let (l, m, ss) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        let (l1, m1, s1) = (3.0 * kl * l_ * l_, 3.0 * km * m_ * m_, 3.0 * ks * s_ * s_);
        let (l2, m2, s2) = (6.0 * kl * kl * l_, 6.0 * km * km * m_, 6.0 * ks * ks * s_);
        let f = w[0] * l + w[1] * m + w[2] * ss;
        let f1 = w[0] * l1 + w[1] * m1 + w[2] * s1;
        let f2 = w[0] * l2 + w[1] * m2 + w[2] * s2;
        s -= f * f1 / (f1 * f1 - 0.5 * f * f2);
    }
    s
}

/// The cusp of hue `(a, b)`: the lightness and chroma of its most saturated sRGB
/// color, the corner of the gamut's triangle at that hue.
#[must_use]
pub fn cusp(a: f32, b: f32) -> (f32, f32) {
    let s = max_saturation(a, b);
    let [r, g, bl] = to_linear_srgb(Lab {
        l: 1.0,
        a: s * a,
        b: s * b,
    });
    let l = (1.0 / r.max(g).max(bl)).cbrt();
    (l, l * s)
}

/// How far along the line from `(l0, 0)` to `(l1, c1)` the edge of sRGB is, for hue
/// `(a, b)`: 1 means the end point is right on the edge.
fn gamut_intersection(a: f32, b: f32, l1: f32, c1: f32, l0: f32, (cl, cc): (f32, f32)) -> f32 {
    if (l1 - l0) * cc - (cl - l0) * c1 <= 0.0 {
        // Below the cusp: the lower edge is a straight line to black.
        return cc * l0 / (c1 * cl + cc * (l0 - l1));
    }
    // Above it the upper edge is curved: a first guess on the triangle, then one
    // Halley step on each channel.
    let mut t = cc * (l0 - 1.0) / (c1 * (cl - 1.0) + cc * (l0 - l1));
    let (dl, dc) = (l1 - l0, c1);
    let kl = 0.396_337_78 * a + 0.215_803_76 * b;
    let km = -0.105_561_346 * a - 0.063_854_17 * b;
    let ks = -0.089_484_18 * a - 1.291_485_5 * b;
    let (ldt, mdt, sdt) = (dl + dc * kl, dl + dc * km, dl + dc * ks);
    let l = l0 * (1.0 - t) + t * l1;
    let c = t * c1;
    let (l_, m_, s_) = (l + c * kl, l + c * km, l + c * ks);
    let cube = [l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_];
    let d1 = [
        3.0 * ldt * l_ * l_,
        3.0 * mdt * m_ * m_,
        3.0 * sdt * s_ * s_,
    ];
    let d2 = [
        6.0 * ldt * ldt * l_,
        6.0 * mdt * mdt * m_,
        6.0 * sdt * sdt * s_,
    ];
    let rows = [
        [4.076_741_7, -3.307_711_6, 0.230_969_94],
        [-1.268_438, 2.609_757_4, -0.341_319_38],
        [-0.004_196_086_3, -0.703_418_6, 1.707_614_7],
    ];
    let mut step = f32::MAX;
    for w in rows {
        let dot = |v: [f32; 3]| w[0] * v[0] + w[1] * v[1] + w[2] * v[2];
        let (f, f1, f2) = (dot(cube) - 1.0, dot(d1), dot(d2));
        let u = f1 / (f1 * f1 - 0.5 * f * f2);
        if u >= 0.0 {
            step = step.min(-f * u);
        }
    }
    t += step;
    t
}

/// Where Okhsl's saturation scale bends: below it saturation follows the gentle start
/// of the chroma range, above it the stretch up to the edge of sRGB.
const MID: f32 = 0.8;
const MID_INV: f32 = 1.25;

/// Okhsv's saturation at which the cusp's triangle is cut.
const S0: f32 = 0.5;

fn toe(x: f32) -> f32 {
    const K1: f32 = 0.206;
    const K2: f32 = 0.03;
    const K3: f32 = (1.0 + K1) / (1.0 + K2);
    0.5 * (K3 * x - K1 + ((K3 * x - K1) * (K3 * x - K1) + 4.0 * K2 * K3 * x).sqrt())
}

fn toe_inv(x: f32) -> f32 {
    const K1: f32 = 0.206;
    const K2: f32 = 0.03;
    const K3: f32 = (1.0 + K1) / (1.0 + K2);
    (x * x + K1 * x) / (K3 * (x + K2))
}

/// Saturation and its counterpart toward white at the cusp.
fn st_max((l, c): (f32, f32)) -> (f32, f32) {
    (c / l, c / (1.0 - l))
}

/// A smooth fit of the same two numbers, used to place Okhsl's middle saturation.
fn st_mid(a: f32, b: f32) -> (f32, f32) {
    let s = 0.115_169_93
        + 1.0
            / (7.447_789_7
                + 4.159_012_4 * b
                + a * (-2.195_573_5
                    + 1.751_984 * b
                    + a * (-2.137_049_5 - 10.023_01 * b
                        + a * (-4.248_945_6 + 5.387_708 * b + 4.698_91 * a))));
    let t = 0.112_396_42
        + 1.0
            / (1.613_203_2 - 0.681_243_8 * b
                + a * (0.403_706_12
                    + 0.901_481_2 * b
                    + a * (-0.270_879_43
                        + 0.612_239_9 * b
                        + a * (0.002_992_15 - 0.453_995_68 * b - 0.146_618_72 * a))));
    (s, t)
}

/// The three chromas Okhsl's saturation is laid over at lightness `l`: where it
/// starts, its middle, and the edge of sRGB.
fn chromas(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let cusp = cusp(a, b);
    let c_max = gamut_intersection(a, b, l, 1.0, l, cusp);
    let (smax, tmax) = st_max(cusp);
    let (smid, tmid) = st_mid(a, b);
    let k = c_max / (l * smax).min((1.0 - l) * tmax);
    let c_mid = {
        let (ca, cb) = (l * smid, (1.0 - l) * tmid);
        0.9 * k
            * (1.0 / (1.0 / (ca * ca * ca * ca) + 1.0 / (cb * cb * cb * cb)))
                .sqrt()
                .sqrt()
    };
    let c_0 = {
        let (ca, cb) = (l * 0.4, (1.0 - l) * 0.8);
        (1.0 / (1.0 / (ca * ca) + 1.0 / (cb * cb))).sqrt()
    };
    (c_0, c_mid, c_max)
}

/// The unit hue vector and the hue as a turn for `(a, b)`; gray gives hue 0.
fn hue_of(a: f32, b: f32) -> (f32, f32, f32) {
    let c = (a * a + b * b).sqrt();
    if c < GRAY {
        return (1.0, 0.0, 0.0);
    }
    (a / c, b / c, 0.5 + 0.5 * (-b).atan2(-a) / PI)
}

/// Okhsl to gamma encoded sRGB.
#[must_use]
pub fn okhsl_to_srgb(c: Hsl) -> [f32; 3] {
    let Hsl { h, s, l } = c;
    if l >= 1.0 {
        return [1.0; 3];
    }
    if l <= 0.0 {
        return [0.0; 3];
    }
    let (a_, b_) = ((2.0 * PI * h).cos(), (2.0 * PI * h).sin());
    let big_l = toe_inv(l);
    let (c0, cmid, cmax) = chromas(big_l, a_, b_);
    let chroma = if s < MID {
        let t = MID_INV * s;
        let k1 = MID * c0;
        let k2 = 1.0 - k1 / cmid;
        t * k1 / (1.0 - k2 * t)
    } else {
        let t = (s - MID) / (1.0 - MID);
        let k1 = (1.0 - MID) * cmid * cmid * MID_INV * MID_INV / c0;
        let k2 = 1.0 - k1 / (cmax - cmid);
        cmid + t * k1 / (1.0 - k2 * t)
    };
    to_linear_srgb(Lab {
        l: big_l,
        a: chroma * a_,
        b: chroma * b_,
    })
    .map(|v| from_linear(v.clamp(0.0, 1.0)))
}

/// Gamma encoded sRGB to Okhsl.
#[must_use]
pub fn okhsl_from_srgb(rgb: [f32; 3]) -> Hsl {
    let lab = from_srgb(rgb);
    let c = (lab.a * lab.a + lab.b * lab.b).sqrt();
    let l = toe(lab.l);
    if c < GRAY || lab.l <= 0.0 || lab.l >= 1.0 {
        return Hsl {
            h: 0.0,
            s: 0.0,
            l: l.clamp(0.0, 1.0),
        };
    }
    let (a_, b_, h) = hue_of(lab.a, lab.b);
    let (c0, cmid, cmax) = chromas(lab.l, a_, b_);
    let s = if c < cmid {
        let k1 = MID * c0;
        let k2 = 1.0 - k1 / cmid;
        let t = c / (k1 + k2 * c);
        t * MID
    } else {
        let k1 = (1.0 - MID) * cmid * cmid * MID_INV * MID_INV / c0;
        let k2 = 1.0 - k1 / (cmax - cmid);
        let t = (c - cmid) / (k1 + k2 * (c - cmid));
        MID + (1.0 - MID) * t
    };
    Hsl {
        h,
        s: s.clamp(0.0, 1.0),
        l,
    }
}

/// Okhsv to gamma encoded sRGB; `l` is the value.
#[must_use]
pub fn okhsv_to_srgb(c: Hsl) -> [f32; 3] {
    let Hsl { h, s, l: v } = c;
    if v <= 0.0 {
        return [0.0; 3];
    }
    let (a_, b_) = ((2.0 * PI * h).cos(), (2.0 * PI * h).sin());
    let (smax, tmax) = st_max(cusp(a_, b_));
    let k = 1.0 - S0 / smax;
    let lv = 1.0 - s * S0 / (S0 + tmax - tmax * k * s);
    let cv = s * tmax * S0 / (S0 + tmax - tmax * k * s);
    let (mut big_l, mut chroma) = (v * lv, v * cv);
    let lvt = toe_inv(lv);
    let cvt = cv * lvt / lv;
    let l_new = toe_inv(big_l);
    chroma *= l_new / big_l;
    big_l = l_new;
    let [r, g, b] = to_linear_srgb(Lab {
        l: lvt,
        a: a_ * cvt,
        b: b_ * cvt,
    });
    let scale = (1.0 / r.max(g).max(b).max(0.0)).cbrt();
    big_l *= scale;
    chroma *= scale;
    to_linear_srgb(Lab {
        l: big_l,
        a: chroma * a_,
        b: chroma * b_,
    })
    .map(|x| from_linear(x.clamp(0.0, 1.0)))
}

/// Gamma encoded sRGB to Okhsv; `l` is the value.
#[must_use]
pub fn okhsv_from_srgb(rgb: [f32; 3]) -> Hsl {
    let lab = from_srgb(rgb);
    let c = (lab.a * lab.a + lab.b * lab.b).sqrt();
    if lab.l <= 0.0 {
        return Hsl::default();
    }
    if c < GRAY {
        return Hsl {
            h: 0.0,
            s: 0.0,
            l: toe(lab.l).clamp(0.0, 1.0),
        };
    }
    let (a_, b_, h) = hue_of(lab.a, lab.b);
    let (smax, tmax) = st_max(cusp(a_, b_));
    let k = 1.0 - S0 / smax;
    let t = tmax / (c + lab.l * tmax);
    let (lv, cv) = (t * lab.l, t * c);
    let lvt = toe_inv(lv);
    let cvt = cv * lvt / lv;
    let [r, g, b] = to_linear_srgb(Lab {
        l: lvt,
        a: a_ * cvt,
        b: b_ * cvt,
    });
    let scale = (1.0 / r.max(g).max(b).max(0.0)).cbrt();
    let v = toe(lab.l / scale) / lv;
    let s = (S0 + tmax) * cv / (tmax * S0 + tmax * k * cv);
    Hsl {
        h,
        s: s.clamp(0.0, 1.0),
        l: v.clamp(0.0, 1.0),
    }
}

/// Oklab to gamma encoded sRGB, inside the gamut. A color outside sRGB keeps its
/// lightness (clamped to `0..=1`) and hue, and its chroma is cut to the edge; the flag
/// says whether that happened.
#[must_use]
pub fn to_srgb(c: Lab) -> ([f32; 3], bool) {
    // Rounding in the matrices puts in-gamut colors a hair outside.
    const EPS: f32 = 1e-5;
    let lin = to_linear_srgb(c);
    if lin.iter().all(|v| (-EPS..=1.0 + EPS).contains(v)) {
        return (lin.map(|v| from_linear(v.clamp(0.0, 1.0))), false);
    }
    let l0 = c.l.clamp(0.0, 1.0);
    let chroma = (c.a * c.a + c.b * c.b).sqrt();
    if chroma < GRAY {
        return ([from_linear(l0); 3], true);
    }
    let (a_, b_) = (c.a / chroma, c.b / chroma);
    let t = gamut_intersection(a_, b_, c.l, chroma, l0, cusp(a_, b_)).clamp(0.0, 1.0);
    let clipped = Lab {
        l: l0 * (1.0 - t) + t * c.l,
        a: t * chroma * a_,
        b: t * chroma * b_,
    };
    (
        to_linear_srgb(clipped).map(|v| from_linear(v.clamp(0.0, 1.0))),
        true,
    )
}

/// The cusp of hue `h` (a turn), for colors given by hue rather than by `(a, b)`.
#[must_use]
pub fn cusp_of_hue(h: f32) -> (f32, f32) {
    let a = 2.0 * PI * h;
    cusp(a.cos(), a.sin())
}

/// Cusps for `n` evenly spaced hues, looked up by hue with linear blending between
/// neighbors. Working the cusp out takes a few hundred operations; a picker drawing
/// the gamut edge for every pixel of a wheel uses this instead.
#[derive(Clone, Debug, PartialEq)]
pub struct Cusps {
    points: Vec<(f32, f32)>,
}

impl Cusps {
    /// A table of `n` hues (at least 2).
    #[must_use]
    pub fn new(n: usize) -> Self {
        let n = n.max(2);
        Self {
            points: (0..n).map(|i| cusp_of_hue(i as f32 / n as f32)).collect(),
        }
    }

    /// The cusp of hue `h`, blended from the two nearest entries.
    #[must_use]
    pub fn at(&self, h: f32) -> (f32, f32) {
        let n = self.points.len();
        let x = h.rem_euclid(1.0) * n as f32;
        let i = (x as usize).min(n - 1);
        let f = x - i as f32;
        let (a, b) = (self.points[i], self.points[(i + 1) % n]);
        (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
    }
}

/// 8-bit sRGB as `0..=1` floats.
#[must_use]
pub fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

/// `0..=1` floats as 8-bit sRGB, rounded.
#[must_use]
pub fn bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// Okhsl for many 8-bit colors at once, split across threads with the `parallel`
/// feature when there are enough of them.
pub fn okhsl_many(colors: &[[u8; 3]], out: &mut [Hsl]) {
    let n = colors.len().min(out.len());
    let (colors, out) = (&colors[..n], &mut out[..n]);
    #[cfg(feature = "parallel")]
    if n >= 16 * 1024 {
        use rayon::prelude::*;
        out.par_iter_mut()
            .zip(colors.par_iter())
            .for_each(|(o, &c)| *o = okhsl_from_srgb(unit(c)));
        return;
    }
    for (o, &c) in out.iter_mut().zip(colors) {
        *o = okhsl_from_srgb(unit(c));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_and_black_are_the_ends_of_lightness() {
        let w = from_srgb([1.0; 3]);
        assert!(
            (w.l - 1.0).abs() < 1e-4 && w.a.abs() < 1e-4 && w.b.abs() < 1e-4,
            "{w:?}"
        );
        assert_eq!(from_srgb([0.0; 3]).l, 0.0);
        assert_eq!(
            okhsl_to_srgb(Hsl {
                h: 0.7,
                s: 1.0,
                l: 0.0
            }),
            [0.0; 3]
        );
        assert_eq!(okhsl_from_srgb([0.5; 3]).s, 0.0, "gray has no saturation");
    }

    #[test]
    fn out_of_gamut_colors_are_clipped_and_say_so() {
        let (inside, clipped) = to_srgb(from_srgb([0.2, 0.6, 0.4]));
        assert!(!clipped);
        assert!((inside[1] - 0.6).abs() < 1e-3);
        let too_much = Lab {
            l: 0.6,
            a: 0.5,
            b: 0.0,
        };
        let ([r, g, b], clipped) = to_srgb(too_much);
        assert!(clipped);
        for v in [r, g, b] {
            assert!((0.0..=1.0).contains(&v));
        }
        let back = from_srgb([r, g, b]);
        assert!((back.l - 0.6).abs() < 0.01, "lightness kept: {back:?}");
        assert!(back.b.abs() < 0.02 && back.a > 0.0, "hue kept: {back:?}");
        let (white, c) = to_srgb(Lab {
            l: 1.5,
            a: 0.0,
            b: 0.0,
        });
        assert!(c && white.iter().all(|&v| (v - 1.0).abs() < 1e-4));
    }

    #[test]
    fn the_cusp_table_matches_the_exact_cusps() {
        let t = Cusps::new(360);
        for i in 0..50 {
            let h = i as f32 / 50.0 + 0.003;
            let (l, c) = t.at(h);
            let (el, ec) = cusp_of_hue(h);
            assert!((l - el).abs() < 0.01 && (c - ec).abs() < 0.01, "{h}");
        }
        assert_eq!(t.at(1.0), t.at(0.0));
    }

    #[test]
    fn the_cusp_of_red_is_pure_red() {
        let lab = from_srgb([1.0, 0.0, 0.0]);
        let c = (lab.a * lab.a + lab.b * lab.b).sqrt();
        let (l, chroma) = cusp(lab.a / c, lab.b / c);
        assert!(
            (l - lab.l).abs() < 1e-3 && (chroma - c).abs() < 1e-3,
            "{l} {chroma}"
        );
    }

    /// Every 16th value of each channel, 4913 colors.
    fn grid() -> impl Iterator<Item = [f32; 3]> {
        let steps: Vec<f32> = (0..=16)
            .map(|i| (i as f32 * 16.0).min(255.0) / 255.0)
            .collect();
        let s2 = steps.clone();
        steps.into_iter().flat_map(move |r| {
            let s3 = s2.clone();
            s2.clone()
                .into_iter()
                .flat_map(move |g| s3.clone().into_iter().map(move |b| [r, g, b]))
        })
    }

    fn worst(f: impl Fn([f32; 3]) -> [f32; 3]) -> f32 {
        grid()
            .map(|c| {
                let back = f(c);
                (0..3).map(|i| (back[i] - c[i]).abs()).fold(0.0, f32::max)
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn colors_come_back_from_every_space() {
        // Measured: Oklab about 3e-5, Okhsl and Okhsv about 1.2e-4 at worst, both
        // far under one 8-bit step (0.0039).
        assert!(worst(|c| to_srgb(from_srgb(c)).0) < 5e-4);
        assert!(worst(|c| okhsl_to_srgb(okhsl_from_srgb(c))) < 5e-4);
        assert!(worst(|c| okhsv_to_srgb(okhsv_from_srgb(c))) < 5e-4);
    }

    #[test]
    fn oklab_matches_values_worked_out_by_hand() {
        // From the article's matrices in double precision, outside this code.
        let cases = [
            ([1.0, 1.0, 1.0], [1.0, 0.0, 0.0]),
            ([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
            ([0.5, 0.5, 0.5], [0.598_18, 0.0, 0.0]),
            ([1.0, 0.0, 0.0], [0.627_96, 0.224_86, 0.125_85]),
            ([0.0, 1.0, 0.0], [0.866_44, -0.233_89, 0.179_50]),
            ([0.0, 0.0, 1.0], [0.452_01, -0.032_46, -0.311_53]),
        ];
        for (rgb, [l, a, b]) in cases {
            let c = from_srgb(rgb);
            for (got, want) in [(c.l, l), (c.a, a), (c.b, b)] {
                assert!((got - want).abs() < 2e-4, "{rgb:?}: {c:?}");
            }
        }
    }

    #[test]
    fn primaries_sit_on_the_edge_of_okhsl() {
        for rgb in [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
        ] {
            let c = okhsl_from_srgb(rgb);
            assert!(c.s > 0.999, "{rgb:?}: {c:?}");
            let v = okhsv_from_srgb(rgb);
            assert!(v.s > 0.999 && v.l > 0.999, "{rgb:?}: {v:?}");
        }
    }

    proptest::proptest! {
        #[test]
        fn lightness_ends_are_black_and_white(h in 0.0f32..1.0, s in 0.0f32..=1.0) {
            proptest::prop_assert_eq!(okhsl_to_srgb(Hsl { h, s, l: 0.0 }), [0.0; 3]);
            proptest::prop_assert_eq!(okhsl_to_srgb(Hsl { h, s, l: 1.0 }), [1.0; 3]);
            proptest::prop_assert_eq!(okhsv_to_srgb(Hsl { h, s, l: 0.0 }), [0.0; 3]);
        }

        #[test]
        fn okhsl_always_gives_an_srgb_color(h in 0.0f32..1.0, s in 0.0f32..=1.0, l in 0.0f32..=1.0) {
            for v in okhsl_to_srgb(Hsl { h, s, l }).into_iter().chain(okhsv_to_srgb(Hsl { h, s, l })) {
                proptest::prop_assert!((0.0..=1.0).contains(&v));
            }
        }
    }
}
