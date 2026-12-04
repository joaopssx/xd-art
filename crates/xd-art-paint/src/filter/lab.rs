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
}
