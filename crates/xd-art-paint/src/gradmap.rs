//! Gradient maps: every pixel takes the gradient's color at the position given by one
//! of its channels.
//!
//! The channel read is the perceptual lightness (Oklab L), the average of red, green
//! and blue, one of them alone, or alpha, each from 0 to 1, optionally inverted. The
//! original alpha can be kept, and the result can keep each pixel's lightness (so only
//! the hue and chroma change, a recolor) and be brought to the nearest color of a
//! palette. Clear pixels stay clear unless alpha is the channel read.

use xd_art_core::gradient::Gradient;
use xd_art_core::ok;
use xd_art_doc::color::{pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::filter::{Target, apply};

/// The channel a gradient map reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Channel {
    /// Perceptual lightness.
    #[default]
    Lightness,
    /// The average of red, green and blue.
    Average,
    /// Red.
    Red,
    /// Green.
    Green,
    /// Blue.
    Blue,
    /// Alpha.
    Alpha,
}

impl Channel {
    /// Every channel, in menu order.
    pub const ALL: [Self; 6] = [
        Self::Lightness,
        Self::Average,
        Self::Red,
        Self::Green,
        Self::Blue,
        Self::Alpha,
    ];

    /// The value of `c` for this channel, 0 to 1.
    #[must_use]
    pub fn read(self, c: [u8; 4]) -> f32 {
        let u = |v: u8| f32::from(v) / 255.0;
        match self {
            Self::Lightness => ok::from_srgb(ok::unit([c[0], c[1], c[2]]))
                .l
                .clamp(0.0, 1.0),
            Self::Average => (u(c[0]) + u(c[1]) + u(c[2])) / 3.0,
            Self::Red => u(c[0]),
            Self::Green => u(c[1]),
            Self::Blue => u(c[2]),
            Self::Alpha => u(c[3]),
        }
    }
}

/// How a gradient map runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// The channel read.
    pub channel: Channel,
    /// 1 minus the channel instead.
    pub invert: bool,
    /// Keep each pixel's own alpha (times the gradient's).
    pub keep_alpha: bool,
    /// Keep each pixel's lightness: only hue and chroma come from the gradient.
    pub keep_lightness: bool,
    /// Bring every result to the nearest of these colors.
    pub snap: Option<Vec<[u8; 3]>>,
}

impl Map {
    /// The mapped color of `c`.
    #[must_use]
    pub fn color(&self, g: &Gradient, c: [u8; 4]) -> [u8; 4] {
        if c[3] == 0 && self.channel != Channel::Alpha {
            return c;
        }
        let v = self.channel.read(c);
        let mut out = g.at(if self.invert { 1.0 - v } else { v });
        if self.keep_lightness {
            let mut lab = ok::from_srgb(ok::unit([out[0], out[1], out[2]]));
            lab.l = ok::from_srgb(ok::unit([c[0], c[1], c[2]])).l;
            let rgb = ok::bytes(ok::to_srgb(lab).0);
            out = [rgb[0], rgb[1], rgb[2], out[3]];
        }
        if let Some(p) = self.snap.as_deref().filter(|p| !p.is_empty()) {
            let i =
                crate::reduce::nearest(p, ok::unit([out[0], out[1], out[2]]).map(|x| x * 255.0));
            out = [p[i][0], p[i][1], p[i][2], out[3]];
        }
        if self.keep_alpha {
            out[3] = ((u16::from(out[3]) * u16::from(c[3]) + 127) / 255) as u8;
        }
        out
    }

    /// `img` (RGBA) mapped.
    #[must_use]
    pub fn image(&self, g: &Gradient, img: &Image) -> Image {
        let mut out = img.clone();
        for y in 0..img.height() {
            for x in 0..img.width() {
                out.set(
                    x as i32,
                    y as i32,
                    pack(self.color(g, unpack(img.at(x, y)))),
                );
            }
        }
        out
    }
}

/// Maps `target` through `g` as one undo step called "gradient map"; in an indexed
/// sprite each result is the nearest palette color. Returns how many pixels changed.
///
/// # Errors
///
/// A layer cannot be drawn on or a frame is past the end.
pub fn map_in(s: &mut Sprite, target: &Target, g: &Gradient, m: &Map) -> Result<usize> {
    apply(s, "gradient map", target, |img| m.image(g, img))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::gradient::Key;

    fn red_to_blue() -> Gradient {
        Gradient::new(vec![
            Key::new(0.0, [255, 0, 0, 255]),
            Key::new(1.0, [0, 0, 255, 255]),
        ])
    }

    #[test]
    fn black_and_white_land_on_the_ends() {
        let (g, m) = (red_to_blue(), Map::default());
        assert_eq!(m.color(&g, [0, 0, 0, 255]), [255, 0, 0, 255]);
        assert_eq!(m.color(&g, [255, 255, 255, 255]), [0, 0, 255, 255]);
        let inv = Map {
            invert: true,
            ..Map::default()
        };
        assert_eq!(inv.color(&g, [0, 0, 0, 255]), [0, 0, 255, 255]);
        assert_eq!(m.color(&g, [10, 20, 30, 0]), [10, 20, 30, 0], "clear stays");
    }

    #[test]
    fn channels_alpha_lightness_and_snap() {
        let g = red_to_blue();
        let green = Map {
            channel: Channel::Green,
            ..Map::default()
        };
        assert_eq!(green.color(&g, [0, 255, 0, 255]), [0, 0, 255, 255]);
        let alpha = Map {
            keep_alpha: true,
            ..Map::default()
        };
        assert_eq!(alpha.color(&g, [0, 0, 0, 128])[3], 128);
        let keep = Map {
            keep_lightness: true,
            ..Map::default()
        };
        let gray = [128, 128, 128, 255];
        let out = keep.color(&g, gray);
        let l = |c: [u8; 4]| ok::from_srgb(ok::unit([c[0], c[1], c[2]])).l;
        assert!((l(out) - l(gray)).abs() < 0.02, "lightness kept");
        let snap = Map {
            snap: Some(vec![[1, 2, 3], [250, 5, 5]]),
            ..Map::default()
        };
        assert_eq!(snap.color(&g, [0, 0, 0, 255]), [250, 5, 5, 255]);
    }
}
