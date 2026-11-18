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
    // No more colors than asked for: exactly those, the most used first. Clustering
    // would pad the list with colors the pictures do not have.
    let mut seen: std::collections::HashMap<[u8; 3], usize> = std::collections::HashMap::new();
    for &c in &px {
        *seen.entry(c).or_default() += 1;
        if seen.len() > count {
            break;
        }
    }
    if seen.len() <= count {
        let mut exact: Vec<([u8; 3], usize)> = seen.into_iter().collect();
        exact.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        return Ok(exact.into_iter().map(|(c, _)| c).collect());
    }
    let mut out = xd_art_core::quant::kmeans_palette(&px, count, 0, true);
    let mut kept = std::collections::HashSet::new();
    out.retain(|c| kept.insert(*c));
    Ok(out)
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

/// Which color wheel hues turn on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Wheel {
    /// The light wheel: red, green and blue are the primaries, red's complement is cyan.
    #[default]
    Rgb,
    /// The painter's wheel: red, yellow and blue are the primaries, red's complement is
    /// green and yellow's is purple.
    Ryb,
}

fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

fn byte(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}

/// `c` as red, yellow and blue amounts, 0 to 255. The method of the computational RYB
/// literature: take out the whiteness and the blackness, move the yellow shared by red
/// and green into its own amount, split green into yellow and blue, keep the strongest
/// amount as it was, and put the blackness back. [`from_ryb`] undoes it exactly.
#[must_use]
pub fn to_ryb(c: [u8; 3]) -> [u8; 3] {
    let [r0, g0, b0] = unit(c);
    let w = r0.min(g0).min(b0);
    let bk = (1.0 - r0).min(1.0 - g0).min(1.0 - b0);
    let (mut r, mut g, mut b) = (r0 - w, g0 - w, b0 - w);
    let mg = r.max(g).max(b);
    let mut y = r.min(g);
    r -= y;
    g -= y;
    if b > 0.0 && g > 0.0 {
        b /= 2.0;
        g /= 2.0;
    }
    y += g;
    b += g;
    let my = r.max(y).max(b);
    if my > 0.0 {
        let n = mg / my;
        r *= n;
        y *= n;
        b *= n;
    }
    byte([r + bk, y + bk, b + bk])
}

/// Red, yellow and blue amounts back to RGB: the reverse of [`to_ryb`].
#[must_use]
pub fn from_ryb(c: [u8; 3]) -> [u8; 3] {
    let [r0, y0, b0] = unit(c);
    let w = r0.min(y0).min(b0);
    let bk = (1.0 - r0).min(1.0 - y0).min(1.0 - b0);
    let (mut r, mut y, mut b) = (r0 - w, y0 - w, b0 - w);
    let my = r.max(y).max(b);
    let mut g = y.min(b);
    y -= g;
    b -= g;
    if b > 0.0 && g > 0.0 {
        b *= 2.0;
        g *= 2.0;
    }
    r += y;
    g += y;
    let mg = r.max(g).max(b);
    if mg > 0.0 {
        let n = my / mg;
        r *= n;
        g *= n;
        b *= n;
    }
    byte([r + bk, g + bk, b + bk])
}

/// Like [`harmony`], with the hue turned on `wheel`.
#[must_use]
pub fn harmony_on(base: [u8; 3], kind: Harmony, wheel: Wheel) -> Vec<[u8; 3]> {
    match wheel {
        Wheel::Rgb => harmony(base, kind),
        Wheel::Ryb => {
            // Turn the hue of the red, yellow and blue amounts, read as if they were a
            // light color, and bring the result back.
            let mut out = harmony(to_ryb(base), kind);
            for c in &mut out[1..] {
                *c = from_ryb(*c);
            }
            out[0] = base;
            out
        }
    }
}

/// What [`mixes`] mixes toward.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Toward {
    /// White: tints.
    White,
    /// Black: shades.
    Black,
    /// Middle gray: tones.
    Gray,
}

/// `count` steps from `base` toward white, black or gray, `base` first and the last
/// step most of the way (never all the way, which would only repeat the end color).
#[must_use]
pub fn mixes(base: [u8; 3], toward: Toward, count: usize) -> Vec<[u8; 3]> {
    let end = match toward {
        Toward::White => [255.0; 3],
        Toward::Black => [0.0; 3],
        Toward::Gray => [128.0; 3],
    };
    (0..count)
        .map(|i| {
            let t = i as f32 / count as f32;
            [0, 1, 2].map(|k| (f32::from(base[k]) * (1.0 - t) + end[k] * t).round() as u8)
        })
        .collect()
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

    /// A picture with no more colors than asked for gives back exactly its colors,
    /// however unevenly they are used, not averages of them.
    #[test]
    fn few_colors_come_back_exactly() {
        let colors = [
            [200, 30, 30],
            [30, 200, 30],
            [30, 30, 200],
            [250, 250, 250],
            [12, 12, 12],
        ];
        let mut img = Image::new(10, 10, ColorMode::Rgba).unwrap();
        for i in 0..100i32 {
            // Very uneven: most pixels the first color.
            let c = colors[match i {
                0..=79 => 0,
                80..=89 => 1,
                90..=95 => 2,
                96..=98 => 3,
                _ => 4,
            }];
            img.set(
                i % 10,
                i / 10,
                xd_art_doc::color::pack([c[0], c[1], c[2], 255]),
            );
        }
        for count in [5, 8, 16] {
            let mut got = extract(&[&img], count).unwrap();
            got.sort_unstable();
            let mut want = colors.to_vec();
            want.sort_unstable();
            assert_eq!(got, want, "asking for {count}");
        }
    }

    #[test]
    fn ryb_is_the_painters_wheel_and_comes_back() {
        assert_eq!(to_ryb([255, 0, 0]), [255, 0, 0], "red is a primary");
        assert_eq!(to_ryb([255, 255, 0]), [0, 255, 0], "so is yellow");
        assert_eq!(to_ryb([0, 0, 255]), [0, 0, 255], "and blue");
        let g = to_ryb([0, 255, 0]);
        assert!(
            g[1] > 200 && g[2] > 200 && g[0] < 10,
            "green is yellow and blue: {g:?}"
        );
        assert_eq!(to_ryb([255, 255, 255]), [0, 0, 0], "white is no paint");
        assert_eq!(to_ryb([0, 0, 0]), [255, 255, 255], "black is all of it");
        // Every color comes back, within rounding.
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let c = [r as u8, g as u8, b as u8];
                    let back = from_ryb(to_ryb(c));
                    assert!(
                        (0..3).all(|k| back[k].abs_diff(c[k]) <= 2),
                        "{c:?} -> {back:?}"
                    );
                }
            }
        }
        // Red's complement is green on the painter's wheel, cyan on the light one.
        let ryb = harmony_on([255, 0, 0], Harmony::Complementary, Wheel::Ryb)[1];
        assert!(ryb[1] > ryb[0] && ryb[1] > ryb[2], "green: {ryb:?}");
        assert_eq!(
            harmony_on([255, 0, 0], Harmony::Complementary, Wheel::Rgb)[1],
            [0, 255, 255]
        );
    }

    #[test]
    fn tints_shades_and_tones() {
        let t = mixes([200, 40, 40], Toward::White, 4);
        assert_eq!(t[0], [200, 40, 40]);
        assert!(t.windows(2).all(|w| w[1][1] > w[0][1]), "lighter each step");
        let s = mixes([200, 40, 40], Toward::Black, 4);
        assert!(s.windows(2).all(|w| w[1][0] < w[0][0]), "darker each step");
        let g = mixes([200, 40, 40], Toward::Gray, 5);
        assert_eq!(g[4], [142, 110, 110], "four fifths of the way to gray");
        assert!(mixes([1, 2, 3], Toward::Gray, 0).is_empty());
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
