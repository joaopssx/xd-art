//! Replace color: pixels close to one color become another.
//!
//! A pixel matches when its color is within the tolerance of the "from" color and its
//! alpha is too. Tolerance runs from 0 (only the exact color) to 255 (everything), on
//! one of two scales:
//!
//! - **RGB**: the straight line distance between the two colors in RGB, scaled so that
//!   black to white is 255;
//! - **perceptual**: the CIELAB distance (CIE76), scaled so that black to white (100
//!   apart in lightness) is 255. Two colors the same RGB distance apart can be far
//!   apart here or close, the way the eye sees them.
//!
//! A matching pixel takes the "to" color, or only its red, green and blue when the
//! pixel's own alpha is kept. With the lightness kept it takes only the "to" color's
//! hue and chroma (in CIELAB) and keeps its own lightness, so a shaded area changes
//! color and stays shaded.
//!
//! Several replacements can run at once ([`replace_all`]), for color variants of a
//! character: each pixel takes the first one that matches its original color, so
//! swapping red and blue in one go works and nothing is replaced twice.
//!
//! In an indexed sprite [`replace_in`] picks the gentler way. When the target is the
//! whole sprite (every image layer, every frame, no selection) it changes the matching
//! palette colors themselves: every pixel keeps its number and the new colors are exact.
//! Otherwise only the targeted pixels change, each to the palette color closest to its
//! new one, and the palette stays as it is for the rest of the sprite.
//!
//! ```
//! use xd_art_paint::filter::replace::{Distance, Replace, replace};
//! use xd_art_doc::color::{ColorMode, pack};
//! use xd_art_doc::image::Image;
//!
//! let mut img = Image::new(2, 1, ColorMode::Rgba).unwrap();
//! img.set(0, 0, pack([255, 0, 0, 255]));
//! img.set(1, 0, pack([0, 0, 255, 255]));
//! let r = Replace::new([255, 0, 0, 255], [0, 255, 0, 255]);
//! let out = replace(&img, &r);
//! assert_eq!(out.at(0, 0), pack([0, 255, 0, 255]));
//! assert_eq!(out.at(1, 0), pack([0, 0, 255, 255]));
//! ```

use xd_art_core::color::to_lab;
use xd_art_doc::color::{ColorMode, Rgba, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::{Target, apply, recolor_palette};
use crate::Result;

/// How far apart two colors are taken to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Distance {
    /// Straight line distance in RGB.
    #[default]
    Rgb,
    /// CIELAB distance, closer to what the eye sees.
    Perceptual,
}

/// The settings of a color replacement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replace {
    /// The color to look for.
    pub from: Rgba,
    /// The color it becomes.
    pub to: Rgba,
    /// How far from `from` a color may be and still match, 0 to 255.
    pub tolerance: u8,
    /// How the distance is measured.
    pub distance: Distance,
    /// Matching pixels keep their own alpha.
    pub keep_alpha: bool,
    /// Matching pixels keep their own lightness and take only the hue and chroma.
    pub keep_lightness: bool,
}

impl Replace {
    /// Exactly `from` becomes `to`.
    #[must_use]
    pub fn new(from: Rgba, to: Rgba) -> Self {
        Self {
            from,
            to,
            tolerance: 0,
            distance: Distance::Rgb,
            keep_alpha: false,
            keep_lightness: false,
        }
    }
}

/// The distance from `a` to `b` on `scale`, 0 to 255.
#[must_use]
pub fn distance(scale: Distance, a: Rgba, b: Rgba) -> f32 {
    let (a3, b3) = ([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
    let d = match scale {
        Distance::Rgb => {
            let sq: f32 = a3
                .iter()
                .zip(b3)
                .map(|(&x, y)| (f32::from(x) - f32::from(y)).powi(2))
                .sum();
            sq.sqrt() / 3f32.sqrt()
        }
        Distance::Perceptual => {
            let (la, lb) = (to_lab(a3), to_lab(b3));
            let sq: f32 = la.iter().zip(lb).map(|(x, y)| (x - y).powi(2)).sum();
            sq.sqrt() * 2.55
        }
    };
    d.min(255.0)
}

/// Whether `c` matches `r.from` within the tolerance.
#[must_use]
pub fn matches(r: &Replace, c: Rgba) -> bool {
    if c == r.from {
        return true;
    }
    if r.tolerance == 0 {
        return false;
    }
    let tol = f32::from(r.tolerance);
    // A small margin so that rounding in the color spaces never drops the exact edge.
    c[3].abs_diff(r.from[3]) <= r.tolerance && distance(r.distance, c, r.from) <= tol + 1e-3
}

/// What `c` becomes.
fn swap(r: &Replace, c: Rgba) -> Rgba {
    use xd_art_core::cielab;
    let [mut red, mut green, mut blue, _] = r.to;
    if r.keep_lightness {
        let own = cielab::from_srgb(cielab::unit([c[0], c[1], c[2]]));
        let to = cielab::lch(cielab::from_srgb(cielab::unit([red, green, blue])));
        let lab = cielab::lab(cielab::Lch { l: own.l, ..to });
        [red, green, blue] = cielab::bytes(cielab::to_srgb(lab).0);
    }
    let alpha = if r.keep_alpha { c[3] } else { r.to[3] };
    [red, green, blue, alpha]
}

/// `img` with every matching pixel replaced.
#[must_use]
pub fn replace(img: &Image, r: &Replace) -> Image {
    replace_all(img, std::slice::from_ref(r))
}

/// What `c` becomes under `rules`: the first one that matches it, or `c` itself.
#[must_use]
pub fn swapped(rules: &[Replace], c: Rgba) -> Rgba {
    rules
        .iter()
        .find(|r| matches(r, c))
        .map_or(c, |r| swap(r, c))
}

/// `img` with every pixel replaced by the first of `rules` that matches its color.
#[must_use]
pub fn replace_all(img: &Image, rules: &[Replace]) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            let n = swapped(rules, c);
            if n != c {
                out.put(x, y, pack(n));
            }
        }
    }
    out
}

/// Which pixels of `img` any of `rules` matches, row by row, for showing them before
/// applying.
#[must_use]
pub fn affected(img: &Image, rules: &[Replace]) -> Vec<bool> {
    img.pixels()
        .map(|v| rules.iter().any(|r| matches(r, unpack(v))))
        .collect()
}

/// How [`replace_in`] changed the sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// This many palette colors changed; every pixel kept its number.
    Palette(usize),
    /// This many pixels changed.
    Pixels(usize),
}

/// Whether `target` is every image layer of `s` in every frame, with nothing selected.
fn whole(s: &Sprite, target: &Target) -> bool {
    s.selection().is_none()
        && s.image_layers().iter().all(|l| target.layers.contains(l))
        && (0..s.frame_count()).all(|f| target.frames.contains(&f))
}

/// Replaces colors on the cels of `target` by `rules`, as one undo step. In an indexed
/// sprite with the whole sprite as the target, it changes the palette instead (see the
/// module notes).
///
/// # Errors
///
/// A layer of `target` cannot be drawn on, or a frame is past the end.
pub fn replace_in(s: &mut Sprite, target: &Target, rules: &[Replace]) -> Result<Done> {
    if s.mode() == ColorMode::Indexed && whole(s, target) {
        let n = recolor_palette(s, "replace color", target, |c| swapped(rules, c))?;
        return Ok(Done::Palette(n));
    }
    apply(s, "replace color", target, |img| replace_all(img, rules)).map(Done::Pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    const RED: Rgba = [200, 30, 30, 255];
    const NEAR_RED: Rgba = [205, 30, 30, 255];
    const BLUE: Rgba = [20, 40, 220, 255];

    fn three() -> Image {
        let mut img = Image::new(3, 2, ColorMode::Rgba).unwrap();
        for (i, c) in [RED, NEAR_RED, BLUE, BLUE, RED, [0; 4]]
            .into_iter()
            .enumerate()
        {
            img.set(i as i32 % 3, i as i32 / 3, pack(c));
        }
        img
    }

    fn colors(img: &Image) -> Vec<Rgba> {
        img.pixels().map(unpack).collect()
    }

    #[test]
    fn kept_lightness_takes_only_hue_and_chroma() {
        use xd_art_core::cielab;
        let r = Replace {
            keep_lightness: true,
            tolerance: 255,
            ..Replace::new([200, 40, 40, 255], [40, 40, 220, 255])
        };
        for shade in [[90u8, 20, 20, 255], [230, 120, 120, 200]] {
            let out = swapped(std::slice::from_ref(&r), shade);
            let l = |c: Rgba| cielab::from_srgb(cielab::unit([c[0], c[1], c[2]])).l;
            assert!((l(out) - l(shade)).abs() < 1.0, "{shade:?} -> {out:?}");
            assert!(out[2] > out[0], "now blue: {out:?}");
            assert_eq!(out[3], 255, "alpha from the new color");
        }
    }

    #[test]
    fn zero_tolerance_takes_only_the_exact_color() {
        let r = Replace::new(RED, [0, 255, 0, 255]);
        let g = [0, 255, 0, 255];
        assert_eq!(
            colors(&replace(&three(), &r)),
            [g, NEAR_RED, BLUE, BLUE, g, [0; 4]]
        );
        assert_eq!(
            affected(&three(), std::slice::from_ref(&r)),
            [true, false, false, false, true, false]
        );
    }

    #[test]
    fn tolerance_takes_close_colors_on_either_scale() {
        let g = [0, 255, 0, 255];
        for distance in [Distance::Rgb, Distance::Perceptual] {
            let r = Replace {
                tolerance: 10,
                distance,
                ..Replace::new(RED, g)
            };
            assert_eq!(
                colors(&replace(&three(), &r)),
                [g, g, BLUE, BLUE, g, [0; 4]],
                "{distance:?}"
            );
        }
        // 5 apart in red is 2.9 on the RGB scale.
        assert!((distance(Distance::Rgb, RED, NEAR_RED) - 5.0 / 3f32.sqrt()).abs() < 1e-4);
        assert!(distance(Distance::Rgb, [0, 0, 0, 255], [255; 4]) > 254.9);
        assert!(distance(Distance::Perceptual, [0, 0, 0, 255], [255; 4]) > 254.0);
    }

    #[test]
    fn pairs_apply_at_once_without_chaining() {
        let g = [0, 255, 0, 255];
        // Red becomes blue and blue becomes red; then a third rule never sees the result.
        let rules = [
            Replace::new(RED, BLUE),
            Replace::new(BLUE, RED),
            Replace::new(BLUE, g),
        ];
        assert_eq!(
            colors(&replace_all(&three(), &rules)),
            [BLUE, NEAR_RED, RED, RED, BLUE, [0; 4]]
        );
        assert_eq!(swapped(&rules, NEAR_RED), NEAR_RED);
        assert_eq!(
            affected(&three(), &rules),
            [true, false, true, true, true, false]
        );
        assert_eq!(colors(&replace_all(&three(), &[])), colors(&three()));
    }

    /// A 3 by 1 sprite in `mode` showing red, blue, red, with a second frame showing
    /// blue, blue, blue.
    fn sprite(mode: ColorMode) -> (Sprite, xd_art_doc::layer::LayerId) {
        use xd_art_doc::image::Rect;
        use xd_art_doc::palette::Palette;
        let mut s = Sprite::new(3, 1, mode).unwrap();
        if mode == ColorMode::Indexed {
            let mut p = Palette::new([[0; 4], RED, BLUE, [0, 255, 0, 255]]);
            p.set_transparent(Some(0));
            s.set_palette(p).unwrap();
        }
        s.add_frame(1);
        let l = s.image_layers()[0];
        for (f, row) in [[RED, BLUE, RED], [BLUE, BLUE, BLUE]].iter().enumerate() {
            s.begin("paint");
            let id = s.ensure_cel(l, f, Rect::new(0, 0, 3, 1)).unwrap();
            let values: Vec<u32> = row.iter().map(|&c| s.value(c)).collect();
            let img = s.edit(id, Rect::new(0, 0, 3, 1)).unwrap();
            for (x, v) in values.into_iter().enumerate() {
                img.set(x as i32, 0, v);
            }
            s.commit();
        }
        (s, l)
    }

    fn row(s: &Sprite, l: xd_art_doc::layer::LayerId, f: usize) -> Vec<Rgba> {
        super::super::cel_canvas(s, l, f)
            .pixels()
            .map(unpack)
            .collect()
    }

    #[test]
    fn replace_on_rgb_and_indexed_sprites() {
        let g = [0, 255, 0, 255];
        for mode in [ColorMode::Rgba, ColorMode::Indexed] {
            let (mut s, l) = sprite(mode);
            let done = replace_in(&mut s, &Target::cel(l, 0), &[Replace::new(RED, g)]).unwrap();
            assert_eq!(done, Done::Pixels(2), "{mode:?}");
            assert_eq!(row(&s, l, 0), [g, BLUE, g], "{mode:?}");
            assert_eq!(row(&s, l, 1), [BLUE; 3], "{mode:?}: other frame untouched");
            s.undo();
            assert_eq!(row(&s, l, 0), [RED, BLUE, RED], "{mode:?}");
        }
        // Not in the palette: the pixels take the closest entry, the palette stays.
        let (mut s, l) = sprite(ColorMode::Indexed);
        let lime = [40, 250, 40, 255];
        replace_in(&mut s, &Target::cel(l, 0), &[Replace::new(BLUE, lime)]).unwrap();
        assert_eq!(row(&s, l, 0), [RED, g, RED]);
        assert_eq!(s.palette().len(), 4);
        assert_eq!(row(&s, l, 1), [BLUE; 3]);
    }

    #[test]
    fn the_whole_indexed_sprite_changes_its_palette() {
        let (mut s, l) = sprite(ColorMode::Indexed);
        let before: Vec<u32> = (0..3)
            .map(|x| s.cel_image(l, 0).unwrap().at(x, 0))
            .collect();
        let lime = [40, 250, 40, 255];
        let all = Target {
            layers: vec![l],
            frames: vec![0, 1],
            channels: super::super::Channels::default(),
        };
        let done = replace_in(&mut s, &all, &[Replace::new(BLUE, lime)]).unwrap();
        assert_eq!(done, Done::Palette(1));
        assert_eq!(row(&s, l, 0), [RED, lime, RED], "the exact new color");
        assert_eq!(row(&s, l, 1), [lime; 3]);
        let after: Vec<u32> = (0..3)
            .map(|x| s.cel_image(l, 0).unwrap().at(x, 0))
            .collect();
        assert_eq!(after, before, "pixels keep their numbers");
        s.undo();
        assert_eq!(s.palette().get(2), BLUE, "one undo step");
        // A selection makes the target partial again.
        s.select(
            &xd_art_doc::selection::Mask::rect(3, 1, xd_art_doc::image::Rect::new(0, 0, 2, 1)),
            xd_art_doc::selection::Op::Replace,
        )
        .unwrap();
        let done = replace_in(&mut s, &all, &[Replace::new(BLUE, lime)]).unwrap();
        assert_eq!(done, Done::Pixels(3));
        assert_eq!(s.palette().get(2), BLUE);
    }

    #[test]
    fn alpha_is_kept_or_replaced() {
        let half = [200, 30, 30, 128];
        let mut img = Image::new(1, 1, ColorMode::Rgba).unwrap();
        img.set(0, 0, pack(half));
        let r = Replace {
            tolerance: 200,
            keep_alpha: true,
            ..Replace::new(RED, [1, 2, 3, 255])
        };
        assert_eq!(unpack(replace(&img, &r).at(0, 0)), [1, 2, 3, 128]);
        let r = Replace {
            keep_alpha: false,
            ..r
        };
        assert_eq!(unpack(replace(&img, &r).at(0, 0)), [1, 2, 3, 255]);
        // Alpha counts toward the match too.
        let strict = Replace {
            tolerance: 100,
            ..r
        };
        assert!(!matches(&strict, half));
    }
}
