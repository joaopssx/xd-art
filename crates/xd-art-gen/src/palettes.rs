//! Palette generators: colors taken from images, colors that go with a color, and ramps
//! from dark to light whose hue shifts along the way, as pixel artists often paint
//! shadows cooler and lights warmer.

// Color math: h, s, v, r, g, b are the names every formula uses, and the casts between
// f32 and u8 are on values already clamped to a channel's range.
#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use xd_art_doc::color::unpack;
use xd_art_doc::image::Image;

use crate::{Error, Result};

/// Hue in degrees (0 to 360), saturation and value (0 to 1).
pub type Hsv = (f32, f32, f32);

/// The HSV form of an RGB color. Grays get hue 0.
#[must_use]
pub fn to_hsv(c: [u8; 3]) -> Hsv {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if (max - r).abs() < f32::EPSILON {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() < f32::EPSILON {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max <= 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

/// The RGB form of an HSV color, rounded.
#[must_use]
pub fn to_rgb((h, s, v): Hsv) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h.floor() as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r, g, b].map(|u| ((u + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// Up to `count` colors that represent the opaque pixels of `images` together.
/// The same images give the same colors.
///
/// # Errors
///
/// `count` is 0 or above 256, or there is no opaque pixel.
pub fn extract(images: &[&Image], count: usize) -> Result<Vec<[u8; 3]>> {
    if count == 0 || count > 256 {
        return Err(Error::Invalid("color count"));
    }
    let px: Vec<[u8; 3]> = images
        .iter()
        .flat_map(|img| {
            (0..img.height()).flat_map(move |y| (0..img.width()).map(move |x| unpack(img.at(x, y))))
        })
        .filter(|c| c[3] > 0)
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    if px.is_empty() {
        return Err(Error::Invalid("image without opaque pixels"));
    }
    Ok(xd_art_core::quant::kmeans_palette(&px, count, 0, true))
}

/// Ways colors can go together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Harmony {
    /// The opposite hue.
    Complementary,
    /// The hues 30 degrees on each side.
    Analogous,
    /// Thirds of the circle.
    Triad,
    /// The two hues next to the opposite one.
    SplitComplementary,
    /// Quarters of the circle.
    Tetrad,
}

impl Harmony {
    /// Every kind.
    pub const ALL: [Self; 5] = [
        Self::Complementary,
        Self::Analogous,
        Self::Triad,
        Self::SplitComplementary,
        Self::Tetrad,
    ];

    /// Short name, as on the command line.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Complementary => "complementary",
            Self::Analogous => "analogous",
            Self::Triad => "triad",
            Self::SplitComplementary => "split-complementary",
            Self::Tetrad => "tetrad",
        }
    }

    fn turns(self) -> &'static [f32] {
        match self {
            Self::Complementary => &[180.0],
            Self::Analogous => &[-30.0, 30.0],
            Self::Triad => &[120.0, 240.0],
            Self::SplitComplementary => &[150.0, 210.0],
            Self::Tetrad => &[90.0, 180.0, 270.0],
        }
    }
}

/// `base` and the colors that go with it as `kind` says, keeping its saturation and
/// value. A gray has no hue to turn, so it comes back alone.
#[must_use]
pub fn harmony(base: [u8; 3], kind: Harmony) -> Vec<[u8; 3]> {
    let (h, s, v) = to_hsv(base);
    let mut out = vec![base];
    if s > 0.0 {
        out.extend(
            kind.turns()
                .iter()
                .map(|d| to_rgb(((h + d).rem_euclid(360.0), s, v))),
        );
    }
    out
}

/// `count` colors from dark to light around `base`'s hue. Toward the dark end the hue
/// turns by up to `shift` degrees toward blue and saturation rises; toward the light
/// end it turns toward yellow and saturation falls. A `shift` of 0 keeps the hue.
///
/// # Errors
///
/// `count` is below 2 or above 64.
pub fn ramp(base: [u8; 3], count: usize, shift: f32) -> Result<Vec<[u8; 3]>> {
    if !(2..=64).contains(&count) {
        return Err(Error::Invalid("ramp length"));
    }
    let (h, s, _) = to_hsv(base);
    // Toward 240 (blue) in the shadows, toward 60 (yellow) in the lights, by the short
    // way around the circle.
    let toward = |target: f32, amount: f32| {
        let d = (target - h + 540.0).rem_euclid(360.0) - 180.0;
        (h + d.signum() * amount.min(d.abs())).rem_euclid(360.0)
    };
    let n = (count - 1) as f32;
    Ok((0..count)
        .map(|i| {
            let t = i as f32 / n;
            let v = 0.15 + 0.85 * t;
            let (hue, sat) = if t < 0.5 {
                let k = 1.0 - t * 2.0;
                (toward(240.0, shift * k), (s + 0.15 * k).min(1.0))
            } else {
                let k = t * 2.0 - 1.0;
                (toward(60.0, shift * k), (s * (1.0 - 0.5 * k)).max(0.0))
            };
            to_rgb((hue, sat, v))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    #[test]
    fn hsv_round_trips() {
        for c in [
            [255, 0, 0],
            [0, 255, 0],
            [12, 200, 99],
            [128, 128, 128],
            [0, 0, 0],
        ] {
            assert_eq!(to_rgb(to_hsv(c)), c, "{c:?}");
        }
    }

    #[test]
    fn extraction_finds_the_colors_used() {
        let mut a = Image::new(4, 4, ColorMode::Rgba).unwrap();
        a.fill(pack([200, 0, 0, 255]));
        let mut b = Image::new(2, 2, ColorMode::Rgba).unwrap();
        b.fill(pack([0, 0, 200, 255]));
        b.put(0, 0, pack([0, 255, 0, 0]));
        let p = extract(&[&a, &b], 2).unwrap();
        assert_eq!(p.len(), 2);
        assert!(p.contains(&[200, 0, 0]) && p.contains(&[0, 0, 200]));
        assert_eq!(extract(&[&a, &b], 2).unwrap(), p, "the same every time");
        assert!(extract(&[&a], 0).is_err());
        let clear = Image::new(2, 2, ColorMode::Rgba).unwrap();
        assert!(extract(&[&clear], 4).is_err());
    }

    #[test]
    fn harmonies_turn_the_hue() {
        assert_eq!(
            harmony([255, 0, 0], Harmony::Complementary),
            [[255, 0, 0], [0, 255, 255]]
        );
        assert_eq!(harmony([255, 0, 0], Harmony::Tetrad).len(), 4);
        assert_eq!(harmony([90, 90, 90], Harmony::Triad), [[90, 90, 90]]);
    }

    #[test]
    fn ramps_go_dark_to_light_and_shift_hue() {
        let r = ramp([200, 60, 60], 6, 30.0).unwrap();
        assert_eq!(r.len(), 6);
        let v: Vec<f32> = r.iter().map(|&c| to_hsv(c).2).collect();
        assert!(v.windows(2).all(|w| w[0] < w[1]), "{v:?}");
        // Red's dark end turns toward blue (hue wraps above 300), its light end toward
        // yellow (above 0).
        let dark = to_hsv(r[0]).0;
        let light = to_hsv(r[5]).0;
        assert!(dark > 300.0, "{dark}");
        assert!(light > 5.0 && light < 60.0, "{light}");
        let flat = ramp([200, 60, 60], 4, 0.0).unwrap();
        assert!(flat.iter().all(|&c| !(1.0..=359.0).contains(&to_hsv(c).0)));
        assert!(ramp([0, 0, 0], 1, 0.0).is_err());
    }
}
