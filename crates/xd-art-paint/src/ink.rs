//! Inks: how a drawn pixel combines with the pixel already there.
//!
//! A tool decides which pixels to touch; the ink decides what each one becomes. Every
//! ink works in the three color modes. Where an ink needs to mix colors, it mixes them
//! in RGBA and brings the result back to the sprite's mode (closest palette color when
//! indexed), the same way the compositor does.

use xd_art_core::dither::threshold_map;
use xd_art_core::settings::DitherMode;
use xd_art_doc::color::ColorMode;
use xd_art_doc::layer::Blend;
use xd_art_doc::sprite::Sprite;

use crate::blend::blend;

/// An ink.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Ink {
    /// The pixel becomes the color, alpha included.
    #[default]
    Simple,
    /// The color is laid over the pixel by its alpha, like a layer in normal mode.
    Alpha,
    /// Only pixels that are already drawn change; each keeps its alpha. This is also
    /// "copy color": the color comes from the drawing color, the alpha stays.
    LockAlpha,
    /// The other way round: each pixel keeps its color and takes the drawing color's
    /// alpha, to fade or restore parts of a drawing without touching its colors. In an
    /// indexed sprite a clear drawing color makes pixels transparent and an opaque one
    /// leaves them.
    CopyAlpha,
    /// The pixel becomes transparent, or the background color in an indexed sprite
    /// without a transparent index.
    Erase,
    /// Erases only pixels of exactly the drawing color, leaving every other one.
    EraseOnly,
    /// Moves the pixel along a ramp of palette colors: one step lighter or darker each
    /// stroke. Pixels whose color is not in the ramp stay as they are, except in RGBA and
    /// gray sprites, where the closest ramp color is the starting point.
    Shade {
        /// First and last palette index of the ramp, in either order.
        ramp: (u8, u8),
        /// Steps to move toward the second end of the ramp (negative: toward the first).
        step: i8,
    },
    /// Like [`Ink::Shade`], along a locked ramp: any palette indices in their order
    /// (see `xd_art_core::ramps`), held at its ends.
    ShadeAlong {
        /// The ramp's palette indices, darkest first.
        ramp: Vec<u8>,
        /// Steps to move toward the ramp's end (negative: toward its start).
        step: i8,
    },
    /// Only pixels of exactly one value change, to the drawing color.
    Replace {
        /// The value to replace.
        from: u32,
    },
    /// An ordered dither pattern: where the matrix value at the pixel is under
    /// `density`, the drawing color; elsewhere `other`, or the pixel as it was. The
    /// matrices are the ones the conversion engine dithers with.
    Pattern {
        /// One of the ordered modes (Bayer or clustered dot). Other modes draw solid.
        matrix: DitherMode,
        /// How much of the pattern is the drawing color, 0 (none) to 255 (all).
        density: u8,
        /// The value for the other pixels, or `None` to leave them.
        other: Option<u32>,
    },
}

/// Whether the ordered `matrix` puts the first color at sprite pixel `(x, y)` for
/// `density` (0 to 255). Modes without a matrix always do.
#[must_use]
pub fn pattern_on(matrix: DitherMode, density: u8, x: i32, y: i32) -> bool {
    let Some((n, values)) = threshold_map(matrix) else {
        return true;
    };
    let n = n as i32;
    let t = values[(y.rem_euclid(n) * n + x.rem_euclid(n)) as usize];
    t * 256.0 < f32::from(density)
}

impl Ink {
    /// Whether the ink can only take things away, so drawing with it never needs to
    /// grow a cel.
    #[must_use]
    pub fn erases(&self) -> bool {
        matches!(self, Self::Erase | Self::EraseOnly)
    }

    /// What pixel `old` at `at` becomes when drawn on with `color` (`bg` is the
    /// background color, for erasing).
    #[must_use]
    pub fn apply(&self, s: &Sprite, at: (i32, i32), old: u32, color: u32, bg: u32) -> u32 {
        match self {
            Self::Simple => color,
            Self::Alpha => {
                let c = s.rgba(color);
                if c[3] == 255 {
                    color
                } else {
                    s.value(blend(Blend::Normal, s.rgba(old), c, 255))
                }
            }
            Self::LockAlpha => {
                let was = s.rgba(old);
                if was[3] == 0 {
                    return old;
                }
                let c = s.rgba(color);
                match s.mode() {
                    ColorMode::Indexed => color,
                    _ => s.value([c[0], c[1], c[2], was[3]]),
                }
            }
            Self::CopyAlpha => {
                let (was, c) = (s.rgba(old), s.rgba(color));
                match s.mode() {
                    // Already clear stays as it is.
                    ColorMode::Indexed if c[3] == 0 && was[3] != 0 => eraser(s, bg),
                    ColorMode::Indexed => old,
                    _ => s.value([was[0], was[1], was[2], c[3]]),
                }
            }
            Self::Erase => eraser(s, bg),
            Self::EraseOnly => {
                if old == color {
                    eraser(s, bg)
                } else {
                    old
                }
            }
            Self::Shade { ramp, step } => {
                let ids: Vec<u8> = if ramp.0 <= ramp.1 {
                    (ramp.0..=ramp.1).collect()
                } else {
                    (ramp.1..=ramp.0).rev().collect()
                };
                shade(s, old, &ids, *step)
            }
            Self::ShadeAlong { ramp, step } => shade(s, old, ramp, *step),
            Self::Replace { from } => {
                if old == *from {
                    color
                } else {
                    old
                }
            }
            Self::Pattern {
                matrix,
                density,
                other,
            } => {
                if pattern_on(*matrix, *density, at.0, at.1) {
                    color
                } else {
                    other.unwrap_or(old)
                }
            }
        }
    }
}

/// `old` moved `step` places along the palette ramp `ramp`.
fn shade(s: &Sprite, old: u32, ramp: &[u8], step: i8) -> u32 {
    let was = s.rgba(old);
    if was[3] == 0 {
        return old;
    }
    let p = s.palette();
    let ids: Vec<u8> = ramp
        .iter()
        .copied()
        .filter(|&i| usize::from(i) < p.len())
        .collect();
    if ids.is_empty() {
        return old;
    }
    let at = if s.mode() == ColorMode::Indexed {
        ids.iter().position(|&i| u32::from(i) == old)
    } else {
        ids.iter()
            .position(|&i| p.get(usize::from(i)) == was)
            .or_else(|| {
                ids.iter()
                    .enumerate()
                    .min_by_key(|(_, i)| {
                        let c = p.get(usize::from(**i));
                        (0..3)
                            .map(|k| u32::from(c[k].abs_diff(was[k])).pow(2))
                            .sum::<u32>()
                    })
                    .map(|(n, _)| n)
            })
    };
    let Some(at) = at else { return old };
    let to = (at as i64 + i64::from(step)).clamp(0, ids.len() as i64 - 1) as usize;
    let target = ids[to];
    if s.mode() == ColorMode::Indexed {
        u32::from(target)
    } else {
        let c = p.get(usize::from(target));
        s.value([c[0], c[1], c[2], was[3]])
    }
}

/// What the eraser leaves: the sprite's "nothing" value, or `bg` in an indexed sprite
/// that has no transparent index.
#[must_use]
pub fn eraser(s: &Sprite, bg: u32) -> u32 {
    if s.mode() == ColorMode::Indexed && s.palette().transparent().is_none() {
        bg
    } else {
        s.clear()
    }
}

#[cfg(test)]
mod tests {

    /// Every ink in every color mode, on many pairs of pixel and drawing color: the
    /// result is a value the sprite can hold (an index inside the palette, a gray
    /// value with its alpha), drawing a pixel's own color over it with the plain inks
    /// leaves it, and the erasers only ever leave the eraser's value or the pixel.
    #[test]
    fn every_ink_gives_valid_values_in_every_mode() {
        let inks = [
            Ink::Simple,
            Ink::Alpha,
            Ink::LockAlpha,
            Ink::CopyAlpha,
            Ink::Erase,
            Ink::EraseOnly,
            Ink::Shade {
                ramp: (1, 5),
                step: 1,
            },
            Ink::Shade {
                ramp: (5, 1),
                step: -2,
            },
            Ink::ShadeAlong {
                ramp: vec![6, 2, 4, 200],
                step: 1,
            },
            Ink::Replace { from: 2 },
            Ink::Pattern {
                matrix: DitherMode::Bayer4,
                density: 100,
                other: Some(3),
            },
            Ink::Pattern {
                matrix: DitherMode::Bayer4,
                density: 100,
                other: None,
            },
        ];
        for mode in [ColorMode::Rgba, ColorMode::Indexed, ColorMode::Gray] {
            let mut s = Sprite::new(4, 4, mode).unwrap();
            let pal: Vec<[u8; 4]> = (0..8u8)
                .map(|i| [i * 30, 255 - i * 30, i * 10, if i == 0 { 0 } else { 255 }])
                .collect();
            s.set_palette(xd_art_doc::palette::Palette::new(pal.iter().copied()))
                .unwrap();
            let n = s.palette().len() as u32;
            let values: Vec<u32> = match mode {
                ColorMode::Indexed => (0..n).collect(),
                ColorMode::Gray => [0u32, 0x80ff, 0xff40, 0x00ff, 0x2a7f].to_vec(),
                ColorMode::Rgba => pal
                    .iter()
                    .map(|c| xd_art_doc::color::pack(*c))
                    .chain([0])
                    .collect(),
            };
            let valid = |v: u32| match mode {
                ColorMode::Indexed => v < n,
                ColorMode::Gray => v <= 0xffff,
                ColorMode::Rgba => true,
            };
            for ink in &inks {
                for &old in &values {
                    for &color in &values {
                        for at in [(0, 0), (1, 2), (3, 3)] {
                            let v = ink.apply(&s, at, old, color, values[1]);
                            assert!(valid(v), "{mode:?} {ink:?}: {v:#x}");
                            if ink.erases() {
                                assert!(v == old || v == eraser(&s, values[1]), "{mode:?} {ink:?}");
                            }
                        }
                    }
                    if matches!(ink, Ink::Simple | Ink::LockAlpha | Ink::CopyAlpha)
                        || (*ink == Ink::Alpha && s.rgba(old)[3] == 255)
                    {
                        assert_eq!(
                            ink.apply(&s, (0, 0), old, old, values[1]),
                            old,
                            "{mode:?} {ink:?} {old:#x}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn copy_alpha_keeps_the_color() {
        let s = Sprite::new(1, 1, ColorMode::Rgba).unwrap();
        let red = xd_art_doc::color::pack([200, 10, 10, 255]);
        let faint = xd_art_doc::color::pack([0, 0, 255, 64]);
        let v = Ink::CopyAlpha.apply(&s, (0, 0), red, faint, 0);
        assert_eq!(xd_art_doc::color::unpack(v), [200, 10, 10, 64]);
    }
    use super::*;
    use xd_art_doc::color::{gray, pack};
    use xd_art_doc::palette::Palette;

    #[test]
    fn rgba_inks() {
        let s = Sprite::new(1, 1, ColorMode::Rgba).unwrap();
        let red = pack([255, 0, 0, 255]);
        let half_blue = pack([0, 0, 255, 128]);
        assert_eq!(Ink::Simple.apply(&s, (0, 0), red, half_blue, 0), half_blue);
        assert_eq!(
            Ink::Alpha.apply(&s, (0, 0), red, half_blue, 0),
            pack([127, 0, 128, 255])
        );
        assert_eq!(
            Ink::LockAlpha.apply(&s, (0, 0), pack([9, 9, 9, 40]), red, 0),
            pack([255, 0, 0, 40])
        );
        assert_eq!(Ink::LockAlpha.apply(&s, (0, 0), 0, red, 0), 0);
        assert_eq!(Ink::Erase.apply(&s, (0, 0), red, red, 0), 0);
    }

    #[test]
    fn gray_inks_keep_alpha_apart() {
        let s = Sprite::new(1, 1, ColorMode::Gray).unwrap();
        assert_eq!(
            Ink::LockAlpha.apply(&s, (0, 0), gray(10, 99), gray(200, 255), 0),
            gray(200, 99)
        );
        assert_eq!(
            Ink::Alpha.apply(&s, (0, 0), gray(0, 255), gray(255, 128), 0),
            gray(128, 255)
        );
    }

    fn ramp_sprite(mode: ColorMode) -> Sprite {
        let mut s = Sprite::new(1, 1, mode).unwrap();
        let p = Palette::new([
            [0, 0, 0, 255],
            [40, 40, 40, 255],
            [90, 90, 90, 255],
            [160, 160, 160, 255],
            [255, 0, 0, 255],
        ]);
        s.set_palette(p).unwrap();
        s
    }

    #[test]
    fn shading_walks_the_ramp() {
        let s = ramp_sprite(ColorMode::Indexed);
        let light = Ink::Shade {
            ramp: (0, 3),
            step: 1,
        };
        let dark = Ink::Shade {
            ramp: (0, 3),
            step: -1,
        };
        assert_eq!(light.apply(&s, (0, 0), 1, 0, 0), 2);
        assert_eq!(light.apply(&s, (0, 0), 3, 0, 0), 3, "stops at the end");
        assert_eq!(dark.apply(&s, (0, 0), 1, 0, 0), 0);
        assert_eq!(light.apply(&s, (0, 0), 4, 0, 0), 4, "not in the ramp");
        let reversed = Ink::Shade {
            ramp: (3, 0),
            step: 1,
        };
        assert_eq!(reversed.apply(&s, (0, 0), 2, 0, 0), 1);
        let rgba = ramp_sprite(ColorMode::Rgba);
        // An RGBA pixel close to the second gray moves to the third, keeping its alpha.
        let v = light.apply(&rgba, (0, 0), pack([42, 38, 41, 200]), 0, 0);
        assert_eq!(v, pack([90, 90, 90, 200]));
    }

    #[test]
    fn patterns_follow_the_engine_matrices() {
        let s = ramp_sprite(ColorMode::Indexed);
        let ink = Ink::Pattern {
            matrix: DitherMode::Bayer2,
            density: 128,
            other: Some(1),
        };
        let row = |y| {
            (0..4)
                .map(|x| ink.apply(&s, (x, y), 9, 4, 0))
                .collect::<Vec<_>>()
        };
        assert_eq!(row(0), [4, 1, 4, 1]);
        assert_eq!(row(1), [1, 4, 1, 4]);
        let keep = Ink::Pattern {
            matrix: DitherMode::Bayer4,
            density: 0,
            other: None,
        };
        assert_eq!(keep.apply(&s, (3, 3), 2, 4, 0), 2);
        for m in [DitherMode::Bayer8, DitherMode::Cluster4] {
            let on = (0..64).filter(|i| pattern_on(m, 64, i % 8, i / 8)).count();
            assert_eq!(on, 16, "{m:?}: a quarter of the cells");
        }
        assert!(pattern_on(DitherMode::Floyd, 0, 0, 0));
        assert!(pattern_on(DitherMode::Bayer2, 255, -1, -7));
    }

    #[test]
    fn replace_only_touches_one_value() {
        let s = ramp_sprite(ColorMode::Indexed);
        let ink = Ink::Replace { from: 2 };
        assert_eq!(ink.apply(&s, (0, 0), 2, 4, 0), 4);
        assert_eq!(ink.apply(&s, (0, 0), 1, 4, 0), 1);
    }

    #[test]
    fn indexed_eraser_needs_a_transparent_index_or_uses_the_background() {
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        s.set_palette(Palette::new([[0, 0, 0, 255], [255, 255, 255, 255]]))
            .unwrap();
        assert_eq!(Ink::Erase.apply(&s, (0, 0), 0, 0, 1), 1);
        s.set_transparent(Some(0));
        assert_eq!(Ink::Erase.apply(&s, (0, 0), 1, 1, 1), 0);
        assert_eq!(
            Ink::LockAlpha.apply(&s, (0, 0), 0, 1, 0),
            0,
            "transparent stays"
        );
        assert_eq!(Ink::LockAlpha.apply(&s, (0, 0), 1, 1, 0), 1);
    }

    #[test]
    fn shading_along_a_locked_ramp_steps_and_holds() {
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        let pal: Vec<[u8; 4]> = (0..8u8).map(|i| [i * 30, i * 30, i * 30, 255]).collect();
        s.set_palette(xd_art_doc::palette::Palette::new(pal.iter().copied()))
            .unwrap();
        let lighter = Ink::ShadeAlong {
            ramp: vec![6, 2, 4],
            step: 1,
        };
        let darker = Ink::ShadeAlong {
            ramp: vec![6, 2, 4],
            step: -1,
        };
        assert_eq!(
            lighter.apply(&s, (0, 0), 2, 0, 0),
            4,
            "the middle goes to the next"
        );
        assert_eq!(lighter.apply(&s, (0, 0), 4, 0, 0), 4, "the end stays");
        assert_eq!(darker.apply(&s, (0, 0), 2, 0, 0), 6);
        assert_eq!(
            lighter.apply(&s, (0, 0), 5, 0, 0),
            5,
            "not in the ramp: unchanged"
        );
        let empty = Ink::ShadeAlong {
            ramp: vec![],
            step: 1,
        };
        assert_eq!(empty.apply(&s, (0, 0), 3, 0, 0), 3);
    }
}
