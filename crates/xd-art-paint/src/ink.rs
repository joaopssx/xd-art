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
    /// Only pixels that are already drawn change; each keeps its alpha.
    LockAlpha,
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
            Self::Erase => eraser(s, bg),
            Self::EraseOnly => {
                if old == color {
                    eraser(s, bg)
                } else {
                    old
                }
            }
            Self::Shade { ramp, step } => shade(s, old, *ramp, *step),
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
fn shade(s: &Sprite, old: u32, ramp: (u8, u8), step: i8) -> u32 {
    let was = s.rgba(old);
    if was[3] == 0 {
        return old;
    }
    let ids: Vec<u8> = if ramp.0 <= ramp.1 {
        (ramp.0..=ramp.1).collect()
    } else {
        (ramp.1..=ramp.0).rev().collect()
    };
    let p = s.palette();
    let ids: Vec<u8> = ids
        .into_iter()
        .filter(|&i| usize::from(i) < p.len())
        .collect();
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
}
