//! Invert colors: dark becomes light, alpha stays.
//!
//! - [`Invert::Channels`] turns each of red, green and blue into 255 minus itself.
//! - [`Invert::Lightness`] keeps the hue and the saturation and flips only the
//!   lightness, the way HSL measures it: the same amount, 255 minus the largest and the
//!   smallest channel, is added to all three. The differences between channels (hue and
//!   chroma) stay, and the largest and smallest channels trade places around the middle.
//!   It works in whole numbers, so it never rounds.
//!
//! Both are their own inverse: inverting twice gives back exactly the picture there was.
//!
//! ```
//! use xd_art_paint::filter::invert::{Invert, invert_color};
//!
//! assert_eq!(invert_color(Invert::Channels, [10, 200, 0, 99]), [245, 55, 255, 99]);
//! // A dark red becomes a light red; the hue does not turn to cyan.
//! assert_eq!(invert_color(Invert::Lightness, [100, 0, 0, 255]), [255, 155, 155, 255]);
//! ```

use xd_art_doc::color::{ColorMode, Rgba, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::{Target, apply};
use crate::Result;

/// What inverting flips.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Invert {
    /// Every color channel.
    #[default]
    Channels,
    /// Only the lightness, keeping hue and saturation.
    Lightness,
}

/// How an indexed sprite is inverted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Indexed {
    /// The palette colors are inverted: exact, and every pixel of the sprite that uses
    /// them changes, inside the target or not.
    #[default]
    Palette,
    /// Only the targeted pixels change, each to the palette color closest to its
    /// inverted color.
    Pixels,
}

/// `c` inverted, alpha kept.
#[must_use]
pub fn invert_color(how: Invert, c: Rgba) -> Rgba {
    match how {
        Invert::Channels => [255 - c[0], 255 - c[1], 255 - c[2], c[3]],
        Invert::Lightness => {
            let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let k = 255 - i32::from(hi) - i32::from(lo);
            let add = |v: u8| (i32::from(v) + k) as u8;
            [add(c[0]), add(c[1]), add(c[2]), c[3]]
        }
    }
}

/// `img` with every pixel inverted.
#[must_use]
pub fn invert(img: &Image, how: Invert) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            if c[3] > 0 {
                out.put(x, y, pack(invert_color(how, c)));
            }
        }
    }
    out
}

/// Inverts the cels of `target` as one undo step. In an indexed sprite `indexed` says
/// whether the palette or the pixels change. Returns how many palette colors or pixels
/// changed.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on, or a frame is past the end.
pub fn invert_in(s: &mut Sprite, target: &Target, how: Invert, indexed: Indexed) -> Result<usize> {
    if s.mode() == ColorMode::Indexed && indexed == Indexed::Palette {
        for &l in &target.layers {
            crate::stroke::drawable(s, l)?;
        }
        let clear = s.palette().transparent().map(usize::from);
        let colors: Vec<(usize, Rgba)> = s
            .palette()
            .colors()
            .enumerate()
            .filter(|&(i, _)| Some(i) != clear)
            .collect();
        s.begin("invert");
        for &(i, c) in &colors {
            s.set_palette_color(i, invert_color(how, c));
        }
        s.commit();
        return Ok(colors.len());
    }
    apply(s, "invert", target, |img| invert(img, how))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverting_twice_gives_back_every_color() {
        for how in [Invert::Channels, Invert::Lightness] {
            for r in (0..=255u8).step_by(15) {
                for g in (0..=255u8).step_by(17) {
                    for b in (0..=255u8).step_by(5) {
                        let c = [r, g, b, 77];
                        let once = invert_color(how, c);
                        assert_eq!(invert_color(how, once), c, "{how:?} {c:?}");
                        assert_eq!(once[3], 77);
                    }
                }
            }
        }
    }

    #[test]
    fn lightness_keeps_hue_and_flips_grays() {
        assert_eq!(invert_color(Invert::Lightness, [0, 0, 0, 255]), [255; 4]);
        assert_eq!(
            invert_color(Invert::Lightness, [100, 100, 100, 255]),
            [155, 155, 155, 255]
        );
        // Pure colors sit at the middle lightness and stay as they are.
        assert_eq!(
            invert_color(Invert::Lightness, [255, 0, 0, 255]),
            [255, 0, 0, 255]
        );
        let c = [30, 90, 60, 255];
        let n = invert_color(Invert::Lightness, c);
        assert_eq!(
            (n[1] - n[0], n[1] - n[2]),
            (c[1] - c[0], c[1] - c[2]),
            "channel differences stay"
        );
    }

    #[test]
    fn transparent_pixels_stay_clear() {
        let mut img = Image::new(2, 1, ColorMode::Rgba).unwrap();
        img.set(0, 0, pack([1, 2, 3, 255]));
        let out = invert(&img, Invert::Channels);
        assert_eq!(unpack(out.at(0, 0)), [254, 253, 252, 255]);
        assert_eq!(out.at(1, 0), 0);
        let back = invert(&out, Invert::Channels);
        assert_eq!(back.bytes(), img.bytes());
    }

    #[test]
    fn a_sprite_inverted_twice_is_unchanged_in_both_indexed_ways() {
        use xd_art_doc::image::Rect;
        use xd_art_doc::palette::Palette;
        for way in [Indexed::Palette, Indexed::Pixels] {
            let mut s = Sprite::new(2, 1, ColorMode::Indexed).unwrap();
            let mut p = Palette::new([[0; 4], [10, 10, 10, 255], [245, 245, 245, 255]]);
            p.set_transparent(Some(0));
            s.set_palette(p).unwrap();
            let l = s.image_layers()[0];
            s.begin("paint");
            let id = s.ensure_cel(l, 0, Rect::new(0, 0, 2, 1)).unwrap();
            let img = s.edit(id, Rect::new(0, 0, 2, 1)).unwrap();
            img.set(0, 0, 1);
            img.set(1, 0, 0);
            s.commit();
            let before = super::super::cel_canvas(&s, l, 0);
            let t = Target::cel(l, 0);
            invert_in(&mut s, &t, Invert::Channels, way).unwrap();
            let once = super::super::cel_canvas(&s, l, 0);
            assert_eq!(unpack(once.at(0, 0)), [245, 245, 245, 255], "{way:?}");
            assert_eq!(once.at(1, 0), 0, "{way:?}: the transparent index stays");
            let numbers = s.cel_image(l, 0).unwrap().at(0, 0);
            assert_eq!(
                numbers,
                if way == Indexed::Palette { 1 } else { 2 },
                "{way:?}"
            );
            invert_in(&mut s, &t, Invert::Channels, way).unwrap();
            assert_eq!(super::super::cel_canvas(&s, l, 0).bytes(), before.bytes());
        }
    }
}
