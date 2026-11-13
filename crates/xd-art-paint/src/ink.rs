//! Inks: how a drawn pixel combines with the pixel already there.
//!
//! A tool decides which pixels to touch; the ink decides what each one becomes. Every
//! ink works in the three color modes. Where an ink needs to mix colors, it mixes them
//! in RGBA and brings the result back to the sprite's mode (closest palette color when
//! indexed), the same way the compositor does.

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
}

impl Ink {
    /// Whether the ink can only take things away, so drawing with it never needs to
    /// grow a cel.
    #[must_use]
    pub fn erases(&self) -> bool {
        matches!(self, Self::Erase)
    }

    /// What pixel `old` becomes when drawn on with `color` (`bg` is the background
    /// color, for erasing).
    #[must_use]
    pub fn apply(&self, s: &Sprite, old: u32, color: u32, bg: u32) -> u32 {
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
        }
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
        assert_eq!(Ink::Simple.apply(&s, red, half_blue, 0), half_blue);
        assert_eq!(
            Ink::Alpha.apply(&s, red, half_blue, 0),
            pack([127, 0, 128, 255])
        );
        assert_eq!(
            Ink::LockAlpha.apply(&s, pack([9, 9, 9, 40]), red, 0),
            pack([255, 0, 0, 40])
        );
        assert_eq!(Ink::LockAlpha.apply(&s, 0, red, 0), 0);
        assert_eq!(Ink::Erase.apply(&s, red, red, 0), 0);
    }

    #[test]
    fn gray_inks_keep_alpha_apart() {
        let s = Sprite::new(1, 1, ColorMode::Gray).unwrap();
        assert_eq!(
            Ink::LockAlpha.apply(&s, gray(10, 99), gray(200, 255), 0),
            gray(200, 99)
        );
        assert_eq!(
            Ink::Alpha.apply(&s, gray(0, 255), gray(255, 128), 0),
            gray(128, 255)
        );
    }

    #[test]
    fn indexed_eraser_needs_a_transparent_index_or_uses_the_background() {
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        s.set_palette(Palette::new([[0, 0, 0, 255], [255, 255, 255, 255]]))
            .unwrap();
        assert_eq!(Ink::Erase.apply(&s, 0, 0, 1), 1);
        s.set_transparent(Some(0));
        assert_eq!(Ink::Erase.apply(&s, 1, 1, 1), 0);
        assert_eq!(Ink::LockAlpha.apply(&s, 0, 1, 0), 0, "transparent stays");
        assert_eq!(Ink::LockAlpha.apply(&s, 1, 1, 0), 1);
    }
}
