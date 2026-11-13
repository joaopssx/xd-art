//! Color modes and pixel values.
//!
//! A pixel is stored as one `u32` whatever the mode, so tools and undo can move pixels
//! around without caring which mode the sprite is in:
//!
//! - RGBA: the four bytes `r, g, b, a` in little endian order ([`pack`], [`unpack`]);
//! - indexed: the palette index;
//! - grayscale: the value in the low byte and the alpha in the next one ([`gray`]).

/// An RGBA color, 8 bits per channel, not premultiplied.
pub type Rgba = [u8; 4];

/// How a sprite stores its pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorMode {
    /// Red, green, blue and alpha, one byte each.
    #[default]
    Rgba,
    /// One byte per pixel, an index into the palette.
    Indexed,
    /// A gray value and an alpha, one byte each.
    Gray,
}

impl ColorMode {
    /// Every mode.
    pub const ALL: [Self; 3] = [Self::Rgba, Self::Indexed, Self::Gray];

    /// Bytes per pixel.
    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::Rgba => 4,
            Self::Indexed => 1,
            Self::Gray => 2,
        }
    }

    /// Short name, as used in files and on the command line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rgba => "rgba",
            Self::Indexed => "indexed",
            Self::Gray => "gray",
        }
    }

    /// The mode called `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// An RGBA color as a pixel value.
#[must_use]
pub const fn pack(c: Rgba) -> u32 {
    u32::from_le_bytes(c)
}

/// The RGBA color of a pixel value.
#[must_use]
pub const fn unpack(v: u32) -> Rgba {
    v.to_le_bytes()
}

/// A gray value and an alpha as a pixel value.
#[must_use]
pub const fn gray(value: u8, alpha: u8) -> u32 {
    value as u32 | (alpha as u32) << 8
}

/// The gray value and alpha of a pixel value.
#[must_use]
pub const fn ungray(v: u32) -> (u8, u8) {
    (v as u8, (v >> 8) as u8)
}

/// Perceived lightness of a color, with the BT.601 weights, rounded.
///
/// ```
/// use xd_art_doc::color::luma;
/// assert_eq!(luma([255, 255, 255]), 255);
/// assert_eq!(luma([255, 0, 0]), 76);
/// ```
#[must_use]
pub fn luma(c: [u8; 3]) -> u8 {
    let sum = 299 * u32::from(c[0]) + 587 * u32::from(c[1]) + 114 * u32::from(c[2]);
    ((sum + 500) / 1000) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_round_trips() {
        let c = [1, 2, 3, 250];
        assert_eq!(unpack(pack(c)), c);
        assert_eq!(ungray(gray(90, 200)), (90, 200));
    }

    #[test]
    fn names_round_trip() {
        for m in ColorMode::ALL {
            assert_eq!(ColorMode::from_name(m.name()), Some(m));
        }
        assert_eq!(ColorMode::from_name("cmyk"), None);
    }

    #[test]
    fn luma_of_grays_is_the_gray() {
        for v in [0, 1, 77, 128, 254, 255] {
            assert_eq!(luma([v, v, v]), v);
        }
    }
}
