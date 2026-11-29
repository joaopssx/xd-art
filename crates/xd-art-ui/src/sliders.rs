//! The slider color picker's model: one bar per channel of RGB, HSL, HSV and Oklab,
//! plus alpha, each showing what dragging it would do.
//!
//! A bar's place is a fraction `0..=1` of its range. Setting one bar changes the color
//! through that bar's space and keeps the other channels of the same space, so the
//! saturation bar of HSL moves only HSL's saturation. [`Axis::stops`] gives the colors
//! along a bar with everything else held, which the picker draws as its gradient.

use xd_art_core::ok::{self, Lab};

/// One bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Red, 0 to 255.
    Red,
    /// Green, 0 to 255.
    Green,
    /// Blue, 0 to 255.
    Blue,
    /// Alpha, 0 to 255.
    Alpha,
    /// HSL hue, 0 to 360 degrees.
    HslHue,
    /// HSL saturation, percent.
    HslSaturation,
    /// HSL lightness, percent.
    HslLightness,
    /// HSV hue, 0 to 360 degrees.
    HsvHue,
    /// HSV saturation, percent.
    HsvSaturation,
    /// HSV value, percent.
    HsvValue,
    /// Oklab lightness, percent.
    LabL,
    /// Oklab a, green to red, -0.4 to 0.4.
    LabA,
    /// Oklab b, blue to yellow, -0.4 to 0.4.
    LabB,
}

/// The bars of each group, in the order the picker shows them.
pub const GROUPS: [(&str, &[Axis]); 4] = [
    ("RGB", &[Axis::Red, Axis::Green, Axis::Blue, Axis::Alpha]),
    (
        "HSL",
        &[Axis::HslHue, Axis::HslSaturation, Axis::HslLightness],
    ),
    ("HSV", &[Axis::HsvHue, Axis::HsvSaturation, Axis::HsvValue]),
    ("Oklab", &[Axis::LabL, Axis::LabA, Axis::LabB]),
];

/// How far Oklab's a and b go on their bars; sRGB stays within about 0.32.
const LAB_REACH: f32 = 0.4;

/// HSL from 8-bit RGB: hue a turn, saturation and lightness `0..=1`.
#[must_use]
pub fn to_hsl(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = ok::unit(c);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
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

impl Axis {
    /// Its short name.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Red => "R",
            Self::Green => "G",
            Self::Blue | Self::LabB => "B",
            Self::Alpha => "A",
            Self::HslHue | Self::HsvHue => "H",
            Self::HslSaturation | Self::HsvSaturation => "S",
            Self::HslLightness | Self::LabL => "L",
            Self::HsvValue => "V",
            Self::LabA => "a",
        }
    }

    /// The bar's place for `c`, `0..=1`.
    #[must_use]
    pub fn get(self, c: [u8; 4]) -> f32 {
        let rgb = [c[0], c[1], c[2]];
        let lab = || ok::from_srgb(ok::unit(rgb));
        let reach = |v: f32| ((v / LAB_REACH + 1.0) / 2.0).clamp(0.0, 1.0);
        match self {
            Self::Red => f32::from(c[0]) / 255.0,
            Self::Green => f32::from(c[1]) / 255.0,
            Self::Blue => f32::from(c[2]) / 255.0,
            Self::Alpha => f32::from(c[3]) / 255.0,
            Self::HslHue => to_hsl(rgb)[0],
            Self::HslSaturation => to_hsl(rgb)[1],
            Self::HslLightness => to_hsl(rgb)[2],
            Self::HsvHue => to_hsv(rgb)[0],
            Self::HsvSaturation => to_hsv(rgb)[1],
            Self::HsvValue => to_hsv(rgb)[2],
            Self::LabL => lab().l.clamp(0.0, 1.0),
            Self::LabA => reach(lab().a),
            Self::LabB => reach(lab().b),
        }
    }

    /// `c` with this bar at `f` (`0..=1`). Hues of grays are taken from `hue` (a turn)
    /// so a gray's saturation bar can bring back the hue it had; Oklab colors outside
    /// sRGB are clipped by keeping lightness and hue.
    #[must_use]
    pub fn set(self, c: [u8; 4], f: f32, hue: f32) -> [u8; 4] {
        let f = f.clamp(0.0, 1.0);
        let rgb = [c[0], c[1], c[2]];
        let byte = (f * 255.0).round() as u8;
        let with = |n: [u8; 3]| [n[0], n[1], n[2], c[3]];
        let keep_hue = |mut v: [f32; 3]| {
            if v[1] <= 0.0 {
                v[0] = hue;
            }
            v
        };
        let lab = |l: Option<f32>, a: Option<f32>, b: Option<f32>| {
            let now = ok::from_srgb(ok::unit(rgb));
            let at = |v: f32| (v * 2.0 - 1.0) * LAB_REACH;
            let next = Lab {
                l: l.unwrap_or(now.l),
                a: a.map_or(now.a, at),
                b: b.map_or(now.b, at),
            };
            with(ok::bytes(ok::to_srgb(next).0))
        };
        match self {
            Self::Red => [byte, c[1], c[2], c[3]],
            Self::Green => [c[0], byte, c[2], c[3]],
            Self::Blue => [c[0], c[1], byte, c[3]],
            Self::Alpha => [c[0], c[1], c[2], byte],
            Self::HslHue | Self::HslSaturation | Self::HslLightness => {
                let mut v = keep_hue(to_hsl(rgb));
                let i = self as usize - Self::HslHue as usize;
                v[i] = f;
                with(from_hsl(v))
            }
            Self::HsvHue | Self::HsvSaturation | Self::HsvValue => {
                let mut v = keep_hue(to_hsv(rgb));
                let i = self as usize - Self::HsvHue as usize;
                v[i] = f;
                with(from_hsv(v))
            }
            Self::LabL => lab(Some(f), None, None),
            Self::LabA => lab(None, Some(f), None),
            Self::LabB => lab(None, None, Some(f)),
        }
    }

    /// `n` colors along the bar for `c`, from its start to its end, everything else
    /// held: the gradient the bar draws.
    #[must_use]
    pub fn stops(self, c: [u8; 4], n: usize, hue: f32) -> Vec<[u8; 4]> {
        let n = n.max(2);
        (0..n)
            .map(|i| self.set(c, i as f32 / (n - 1) as f32, hue))
            .collect()
    }

    /// The bar's value as shown: degrees for hues, percent for saturations and
    /// lightnesses, 0 to 255 for RGB and alpha, and Oklab's a and b as they are.
    #[must_use]
    pub fn shown(self, f: f32) -> String {
        match self {
            Self::Red | Self::Green | Self::Blue | Self::Alpha => {
                format!("{}", (f * 255.0).round() as u32)
            }
            Self::HslHue | Self::HsvHue => format!("{}", (f * 360.0).round() as u32 % 360),
            Self::LabA | Self::LabB => format!("{:.3}", (f * 2.0 - 1.0) * LAB_REACH),
            _ => format!("{}", (f * 100.0).round() as u32),
        }
    }

    /// The fraction for a value typed in the units of [`Axis::shown`].
    #[must_use]
    pub fn from_shown(self, v: f32) -> f32 {
        match self {
            Self::Red | Self::Green | Self::Blue | Self::Alpha => v / 255.0,
            Self::HslHue | Self::HsvHue => (v / 360.0).rem_euclid(1.0),
            Self::LabA | Self::LabB => (v / LAB_REACH + 1.0) / 2.0,
            _ => v / 100.0,
        }
        .clamp(0.0, 1.0)
    }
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
        let [h, s, l] = to_hsl([0, 0, 255]);
        assert!((h - 2.0 / 3.0).abs() < 1e-6 && s == 1.0 && l == 0.5);
    }

    #[test]
    fn a_bar_changes_only_its_own_channel() {
        let c = [200, 60, 30, 128];
        assert_eq!(Axis::Green.set(c, 1.0, 0.0), [200, 255, 30, 128]);
        assert_eq!(Axis::Alpha.set(c, 0.0, 0.0), [200, 60, 30, 0]);
        let lighter = Axis::HslLightness.set(c, 0.8, 0.0);
        let [h0, s0, _] = to_hsl([c[0], c[1], c[2]]);
        let [h1, s1, l1] = to_hsl([lighter[0], lighter[1], lighter[2]]);
        assert!((h0 - h1).abs() < 0.01 && (s0 - s1).abs() < 0.02 && (l1 - 0.8).abs() < 0.01);
        assert_eq!(lighter[3], 128);
    }

    #[test]
    fn a_gray_takes_back_the_hue_it_had() {
        let gray = [128, 128, 128, 255];
        let red_again = Axis::HsvSaturation.set(gray, 1.0, 0.0);
        assert_eq!([red_again[0], red_again[1], red_again[2]], [128, 0, 0]);
        let blue = Axis::HslSaturation.set(gray, 1.0, 2.0 / 3.0);
        assert!(blue[2] > 200 && blue[0] < 10);
    }

    #[test]
    fn stops_end_at_the_ends_of_the_bar() {
        let s = Axis::Red.stops([10, 20, 30, 255], 5, 0.0);
        assert_eq!(s.len(), 5);
        assert_eq!(s[0], [0, 20, 30, 255]);
        assert_eq!(s[4], [255, 20, 30, 255]);
        let l = Axis::LabL.stops([200, 50, 50, 255], 3, 0.0);
        assert_eq!(l[0], [0, 0, 0, 255]);
        assert_eq!(l[2], [255, 255, 255, 255]);
    }

    #[test]
    fn values_are_typed_in_their_units() {
        assert_eq!(Axis::Red.shown(1.0), "255");
        assert_eq!(Axis::HsvHue.shown(0.5), "180");
        assert!((Axis::HslHue.from_shown(450.0) - 0.25).abs() < 1e-6);
        assert!((Axis::LabA.from_shown(0.0) - 0.5).abs() < 1e-6);
        assert_eq!(Axis::LabA.shown(0.5), "0.000");
        assert_eq!(Axis::HslSaturation.from_shown(150.0), 1.0);
    }
}
