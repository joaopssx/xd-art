//! Shifting hue, saturation and lightness in HSL or HSV, with a choice for the grays.
//!
//! The hue turns by a number of degrees; saturation and lightness (or value) move by
//! a number of percentage points, so +10 takes a 40% saturation to 50%. Alpha stays.
//!
//! A gray has no hue to turn, so what happens to it is chosen: it can be cooled
//! (tinted toward blue), warmed (toward orange), left alone, or have any saturation it
//! had taken away. Cooling and warming give it a saturation of `strength` times a
//! quarter, enough to read as tinted without turning into a color. Pixels below 4%
//! saturation count as gray. Lightness still moves for grays unless they are left
//! alone.
//!
//! What changes is a [`Scope`]: the image, which in an indexed sprite means its
//! palette (every pixel using a color follows it) and in the other modes its pixels;
//! or the palette alone, in any mode.

use xd_art_core::hsl::{from_hsl, from_hsv, to_hsl, to_hsv};
use xd_art_doc::color::{ColorMode, Rgba, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::{Target, apply, recolor_palette};
use crate::Result;

/// The cylinder the shift works in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Space {
    /// Hue, saturation, lightness.
    #[default]
    Hsl,
    /// Hue, saturation, value.
    Hsv,
}

/// What happens to pixels with no saturation to speak of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Grays {
    /// Tinted toward blue.
    Cool,
    /// Tinted toward orange.
    Warm,
    /// Left exactly as they are.
    #[default]
    Ignore,
    /// Any saturation they had taken away.
    Desaturate,
}

/// What a shift changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Scope {
    /// The image: the palette of an indexed sprite, the pixels of the others.
    #[default]
    Image,
    /// The palette alone, in any color mode.
    Palette,
}

/// Saturation under this counts as gray.
pub const GRAY: f32 = 0.04;

/// Where cooled and warmed grays are tinted: a blue and an orange, as HSL/HSV hue.
const COOL: f32 = 220.0 / 360.0;
const WARM: f32 = 30.0 / 360.0;

/// A shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift {
    /// HSL or HSV.
    pub space: Space,
    /// Degrees of hue to turn, -180 to 180.
    pub hue: f32,
    /// Points of saturation to add, -100 to 100.
    pub saturation: f32,
    /// Points of lightness (or value) to add, -100 to 100.
    pub lightness: f32,
    /// What grays do.
    pub grays: Grays,
    /// How strongly grays are tinted when cooled or warmed, 0 to 1.
    pub strength: f32,
}

impl Default for Shift {
    fn default() -> Self {
        Self {
            space: Space::Hsl,
            hue: 0.0,
            saturation: 0.0,
            lightness: 0.0,
            grays: Grays::Ignore,
            strength: 0.5,
        }
    }
}

impl Shift {
    /// Whether it changes nothing at all.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.hue == 0.0
            && self.saturation == 0.0
            && self.lightness == 0.0
            && self.grays == Grays::Ignore
    }
}

/// `c` shifted, alpha kept.
///
/// ```
/// use xd_art_paint::filter::hue::{Shift, shift_color};
///
/// let s = Shift { hue: 120.0, ..Shift::default() };
/// assert_eq!(shift_color(&s, [255, 0, 0, 200]), [0, 255, 0, 200]);
/// ```
#[must_use]
pub fn shift_color(s: &Shift, c: Rgba) -> Rgba {
    let rgb = [c[0], c[1], c[2]];
    let [mut h, mut sat, mut l] = match s.space {
        Space::Hsl => to_hsl(rgb),
        Space::Hsv => to_hsv(rgb),
    };
    let gray = sat < GRAY;
    if gray {
        let tint = (s.strength.clamp(0.0, 1.0) * 0.25).max(sat);
        match s.grays {
            Grays::Ignore => return c,
            Grays::Desaturate => sat = 0.0,
            Grays::Cool => (h, sat) = (COOL, tint),
            Grays::Warm => (h, sat) = (WARM, tint),
        }
    } else {
        h = (h + s.hue / 360.0).rem_euclid(1.0);
        sat = (sat + s.saturation / 100.0).clamp(0.0, 1.0);
    }
    l = (l + s.lightness / 100.0).clamp(0.0, 1.0);
    let [r, g, b] = match s.space {
        Space::Hsl => from_hsl([h, sat, l]),
        Space::Hsv => from_hsv([h, sat, l]),
    };
    [r, g, b, c[3]]
}

/// `img` (RGBA) with every pixel shifted.
#[must_use]
pub fn shift(img: &Image, s: &Shift) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let v = img.at(x, y);
            let c = unpack(v);
            if c[3] > 0 {
                out.set(x as i32, y as i32, pack(shift_color(s, c)));
            }
        }
    }
    out
}

/// Shifts what `scope` names as one undo step: the cels of `target`, or the palette.
/// Returns how many pixels or palette colors changed.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on, or a frame is past the end.
pub fn shift_in(s: &mut Sprite, target: &Target, sh: &Shift, scope: Scope) -> Result<usize> {
    if s.mode() == ColorMode::Indexed || scope == Scope::Palette {
        return shift_palette(s, target, sh);
    }
    apply(s, "hue and saturation", target, |img| shift(img, sh))
}

/// Shifts the palette's colors only, in any color mode, as one undo step; the pixels
/// of an RGBA sprite stay. Returns how many colors changed.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on.
pub fn shift_palette(s: &mut Sprite, target: &Target, sh: &Shift) -> Result<usize> {
    recolor_palette(s, "hue and saturation", target, |c| shift_color(sh, c))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(hue: f32) -> Shift {
        Shift {
            hue,
            ..Shift::default()
        }
    }

    #[test]
    fn the_hue_turns_and_goes_round() {
        assert_eq!(shift_color(&turn(120.0), [255, 0, 0, 9]), [0, 255, 0, 9]);
        assert_eq!(
            shift_color(&turn(-120.0), [255, 0, 0, 255]),
            [0, 0, 255, 255]
        );
        assert_eq!(
            shift_color(&turn(360.0), [10, 200, 90, 255]),
            [10, 200, 90, 255]
        );
        let hsv = Shift {
            space: Space::Hsv,
            ..turn(180.0)
        };
        assert_eq!(shift_color(&hsv, [255, 0, 0, 255]), [0, 255, 255, 255]);
    }

    #[test]
    fn saturation_and_lightness_move_by_points_and_stop_at_the_ends() {
        let s = Shift {
            saturation: -100.0,
            ..Shift::default()
        };
        let c = shift_color(&s, [200, 40, 40, 255]);
        assert!(c[0] == c[1] && c[1] == c[2], "no saturation left: {c:?}");
        let up = Shift {
            lightness: 100.0,
            ..Shift::default()
        };
        assert_eq!(shift_color(&up, [200, 40, 40, 255]), [255, 255, 255, 255]);
    }

    #[test]
    fn grays_do_what_they_are_told() {
        let gray = [128, 128, 128, 255];
        let with = |grays| Shift {
            hue: 90.0,
            grays,
            strength: 1.0,
            ..Shift::default()
        };
        assert_eq!(shift_color(&with(Grays::Ignore), gray), gray);
        assert_eq!(shift_color(&with(Grays::Desaturate), gray), gray);
        let cool = shift_color(&with(Grays::Cool), gray);
        assert!(cool[2] > cool[0], "bluer: {cool:?}");
        let warm = shift_color(&with(Grays::Warm), gray);
        assert!(warm[0] > warm[2], "warmer: {warm:?}");
        let faint = shift_color(&with(Grays::Desaturate), [130, 128, 126, 255]);
        assert!(faint[0] == faint[2], "the faint tint is gone: {faint:?}");
    }

    #[test]
    fn the_palette_changes_and_the_pixels_follow_in_an_indexed_sprite() {
        use xd_art_doc::palette::Palette;
        let mut s = Sprite::new(2, 1, ColorMode::Indexed).unwrap();
        s.set_palette(Palette::new([[0, 0, 0, 0], [255, 0, 0, 255]]))
            .unwrap();
        let l = s.image_layers()[0];
        let t = Target::cel(l, 0);
        let n = shift_in(&mut s, &t, &turn(120.0), Scope::Image).unwrap();
        assert_eq!(n, 1);
        assert_eq!(s.palette().get(1), [0, 255, 0, 255]);
        assert_eq!(
            s.undo().as_deref(),
            Some("hue and saturation"),
            "one undo step"
        );
        assert_eq!(s.palette().get(1), [255, 0, 0, 255]);
    }
}
