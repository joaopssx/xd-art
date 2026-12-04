//! Filters that work in CIELAB: inverting there, and grain in LCH.
//!
//! Inverting in RGB turns orange into a dull blue and changes how light colors look;
//! in LAB the lightness can be flipped alone (dark becomes light, the hue stays), the
//! two color axes alone (each hue becomes its opposite at the same lightness), or all
//! three. Colors sRGB cannot show after the flip are brought back by cutting chroma.

use xd_art_core::cielab::{self, Lab};
use xd_art_doc::color::{ColorMode, Rgba, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::{Target, apply, recolor_palette};
use crate::Result;

/// What a LAB inversion flips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Flip {
    /// Lightness only: `L` becomes `100 - L`.
    #[default]
    Lightness,
    /// The color axes: `a` and `b` change sign.
    Color,
    /// All three.
    All,
}

/// `c` inverted in LAB as `flip` says, alpha kept.
#[must_use]
pub fn invert_color(c: Rgba, flip: Flip) -> Rgba {
    flipped(c, flip).0
}

/// [`invert_color`], and whether the result had to be cut to fit sRGB.
fn flipped(c: Rgba, flip: Flip) -> (Rgba, bool) {
    let lab = cielab::from_srgb(cielab::unit([c[0], c[1], c[2]]));
    let l = if flip == Flip::Color {
        lab.l
    } else {
        100.0 - lab.l
    };
    let (a, b) = if flip == Flip::Lightness {
        (lab.a, lab.b)
    } else {
        (-lab.a, -lab.b)
    };
    let (rgb, cut) = cielab::to_srgb(Lab { l, a, b });
    let [r, g, bl] = cielab::bytes(rgb);
    ([r, g, bl, c[3]], cut)
}

fn map(img: &Image, f: impl Fn(Rgba) -> Rgba) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            out.set(x as i32, y as i32, pack(f(unpack(img.at(x, y)))));
        }
    }
    out
}

/// Inverts the target in LAB as one undo step; in an indexed sprite its palette.
/// Returns how many pixels or palette colors changed.
///
/// # Errors
///
/// A layer cannot be drawn on, or a frame is past the end.
pub fn invert_in(s: &mut Sprite, target: &Target, flip: Flip) -> Result<usize> {
    if s.mode() == ColorMode::Indexed {
        return recolor_palette(s, "lab invert", target, |c| invert_color(c, flip));
    }
    apply(s, "lab invert", target, |img| {
        map(img, |c| invert_color(c, flip))
    })
}

/// Grain in LCH: every pixel, or every block of pixels, moves by a seeded random
/// amount within these limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grain {
    /// Most lightness added or taken, 0 to 50 (of 100).
    pub lightness: f32,
    /// Most chroma added or taken, 0 to 50.
    pub chroma: f32,
    /// Most degrees the hue turns either way, 0 to 180.
    pub hue: f32,
    /// The seed.
    pub seed: u64,
    /// Pixels share their grain in squares this wide: 1, 2 or 4.
    pub block: u8,
}

impl Default for Grain {
    fn default() -> Self {
        Self {
            lightness: 6.0,
            chroma: 4.0,
            hue: 4.0,
            seed: 1,
            block: 1,
        }
    }
}

/// A number from -1 to 1 for `(seed, x, y, k)`, the same every time.
fn noise(seed: u64, x: u32, y: u32, k: u64) -> f64 {
    let mut h =
        seed ^ (u64::from(x) << 40) ^ (u64::from(y) << 16) ^ (k << 60) ^ 0x9e37_79b9_7f4a_7c15;
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 12) as f64 / (1u64 << 52) as f64 * 2.0 - 1.0
}

/// `img` (RGBA) with grain; clear pixels stay.
#[must_use]
pub fn grain(img: &Image, g: &Grain) -> Image {
    let block = u32::from(g.block.clamp(1, 4));
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            if c[3] == 0 {
                continue;
            }
            let (bx, by) = (x / block, y / block);
            let mut l = cielab::lch(cielab::from_srgb(cielab::unit([c[0], c[1], c[2]])));
            l.l += noise(g.seed, bx, by, 0) * f64::from(g.lightness.clamp(0.0, 50.0));
            l.c = (l.c + noise(g.seed, bx, by, 1) * f64::from(g.chroma.clamp(0.0, 50.0))).max(0.0);
            l.h += noise(g.seed, bx, by, 2) * f64::from(g.hue.clamp(0.0, 180.0));
            let [r, gr, b] = cielab::bytes(cielab::to_srgb(cielab::lab(l)).0);
            out.set(x as i32, y as i32, pack([r, gr, b, c[3]]));
        }
    }
    out
}

/// Adds grain to the target's cels as one undo step. Returns how many pixels changed.
///
/// # Errors
///
/// A layer cannot be drawn on, or a frame is past the end.
pub fn grain_in(s: &mut Sprite, target: &Target, g: &Grain) -> Result<usize> {
    apply(s, "lch noise", target, |img| grain(img, g))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverting_twice_comes_back_close() {
        let (mut worst, mut cut) = ([0u8; 3], [0usize; 3]);
        for r in (0..=255u8).step_by(51) {
            for g in (0..=255u8).step_by(51) {
                for b in (0..=255u8).step_by(51) {
                    let c = [r, g, b, 90];
                    for (i, f) in [Flip::Lightness, Flip::Color, Flip::All]
                        .into_iter()
                        .enumerate()
                    {
                        let (once, was_cut) = flipped(c, f);
                        if was_cut {
                            cut[i] += 1;
                            continue;
                        }
                        let back = invert_color(once, f);
                        assert_eq!(back[3], 90);
                        let d = (0..3).map(|k| back[k].abs_diff(c[k])).max().unwrap_or(0);
                        worst[i] = worst[i].max(d);
                    }
                }
            }
        }
        // Measured on this grid of 216 colors: about 140 of each have to lose chroma on
        // the first flip (the opposite of a strong sRGB color often lies outside sRGB)
        // and cannot come back exactly; the rest come back within 2, 6 and 4 steps, the
        // 8-bit rounding of the color in between.
        assert!(worst[0] <= 2 && worst[1] <= 6 && worst[2] <= 4, "{worst:?}");
        assert!(cut.iter().all(|&n| n < 216), "some colors fit: {cut:?}");
    }

    #[test]
    fn lightness_flips_and_hue_stays() {
        assert_eq!(
            invert_color([0, 0, 0, 255], Flip::Lightness),
            [255, 255, 255, 255]
        );
        let red = [200, 30, 30, 255];
        let dark = invert_color(red, Flip::Lightness);
        let (h0, h1) = (
            cielab::lch(cielab::from_srgb(cielab::unit([200, 30, 30]))).h,
            cielab::lch(cielab::from_srgb(cielab::unit([dark[0], dark[1], dark[2]]))).h,
        );
        assert!((h0 - h1).abs() < 3.0, "{h0} {h1}");
        let opposite = invert_color(red, Flip::Color);
        assert!(
            opposite[2] > opposite[0],
            "red's opposite leans blue green: {opposite:?}"
        );
        let gray = invert_color([120, 120, 120, 255], Flip::Color);
        assert!(
            (0..3).all(|k| gray[k].abs_diff(120) <= 1),
            "grays have no color to flip"
        );
    }

    #[test]
    fn grain_follows_its_seed_blocks_and_limits() {
        let mut img = Image::new(8, 8, ColorMode::Rgba).unwrap();
        img.fill(pack([120, 90, 60, 255]));
        let none = Grain {
            lightness: 0.0,
            chroma: 0.0,
            hue: 0.0,
            ..Grain::default()
        };
        assert_eq!(grain(&img, &none), img, "no amplitude changes nothing");
        let g = Grain {
            block: 2,
            ..Grain::default()
        };
        let a = grain(&img, &g);
        assert_eq!(a, grain(&img, &g));
        assert_ne!(a, grain(&img, &Grain { seed: 2, ..g }));
        assert_eq!(a.at(0, 0), a.at(1, 1), "a block shares its grain");
        let base = cielab::from_srgb(cielab::unit([120, 90, 60])).l;
        for v in a.pixels() {
            let c = unpack(v);
            let l = cielab::from_srgb(cielab::unit([c[0], c[1], c[2]])).l;
            assert!((l - base).abs() <= 6.0 + 0.5, "{l} {base}");
        }
    }
}
