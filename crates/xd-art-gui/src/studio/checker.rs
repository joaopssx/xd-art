//! The checkerboard behind transparent pixels: the size of its squares, whether they
//! stay the same on screen or grow with the zoom, and its two colors.

use xd_art_text::mark;

/// Square sides to choose from.
pub const SIZES: [u8; 4] = [4, 8, 16, 32];

/// Dark color pairs to choose from, after the theme's own (index 0).
pub const PRESETS: [(&str, [[u8; 3]; 2]); 4] = [
    (mark("deep"), [[22, 22, 26], [32, 32, 38]]),
    (mark("slate"), [[36, 40, 48], [48, 53, 62]]),
    (mark("warm"), [[38, 33, 30], [50, 44, 40]]),
    (mark("strong"), [[18, 18, 18], [58, 58, 58]]),
];

/// How the checkerboard looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Checker {
    /// The side of a square: screen pixels, or sprite pixels when `follow`.
    pub size: u8,
    /// Squares are sized in sprite pixels and grow with the zoom.
    pub follow: bool,
    /// The two colors, or the theme's when `None`.
    pub colors: Option<[[u8; 3]; 2]>,
}

impl Default for Checker {
    fn default() -> Self {
        Self {
            size: 8,
            follow: false,
            colors: None,
        }
    }
}

impl Checker {
    /// The next square size.
    #[must_use]
    pub fn next_size(self) -> Self {
        let i = SIZES.iter().position(|&s| s == self.size).unwrap_or(0);
        Self {
            size: SIZES[(i + 1) % SIZES.len()],
            ..self
        }
    }

    /// The next color pair: the theme's, then each preset in turn.
    #[must_use]
    pub fn next_colors(self) -> Self {
        let at = self
            .colors
            .and_then(|c| PRESETS.iter().position(|(_, p)| *p == c));
        let colors = match (self.colors, at) {
            (None, _) => Some(PRESETS[0].1),
            (Some(_), Some(i)) if i + 1 < PRESETS.len() => Some(PRESETS[i + 1].1),
            _ => None,
        };
        Self { colors, ..self }
    }

    /// Eight bytes for the preferences.
    #[must_use]
    pub fn encode(&self) -> [u8; 8] {
        let c = self.colors.unwrap_or_default();
        [
            self.size,
            u8::from(self.follow) | u8::from(self.colors.is_some()) << 1,
            c[0][0],
            c[0][1],
            c[0][2],
            c[1][0],
            c[1][1],
            c[1][2],
        ]
    }

    /// A checker from [`Checker::encode`]'s bytes; a size not offered is the default.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b: [u8; 8] = b.get(..8)?.try_into().ok()?;
        Some(Self {
            size: if SIZES.contains(&b[0]) { b[0] } else { 8 },
            follow: b[1] & 1 != 0,
            colors: (b[1] & 2 != 0).then_some([[b[2], b[3], b[4]], [b[5], b[6], b[7]]]),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_colors_cycle_and_presets_are_dark() {
        let c = Checker::default();
        assert_eq!(c.next_size().size, 16);
        assert_eq!(c.next_size().next_size().next_size().size, 4);
        let mut k = c;
        let mut seen = Vec::new();
        for _ in 0..=PRESETS.len() {
            k = k.next_colors();
            seen.push(k.colors);
        }
        assert_eq!(seen.last(), Some(&None), "back to the theme's");
        assert_eq!(seen.len(), PRESETS.len() + 1);
        for (_, pair) in PRESETS {
            for rgb in pair {
                let luma = xd_art_doc::color::luma(rgb);
                assert!(luma < 70, "{rgb:?} is not dark");
            }
        }
    }

    #[test]
    fn checker_settings_round_trip() {
        let c = Checker {
            size: 32,
            follow: true,
            colors: Some([[1, 2, 3], [4, 5, 6]]),
        };
        assert_eq!(Checker::decode(&c.encode()), Some(c));
        assert_eq!(
            Checker::decode(&Checker::default().encode()),
            Some(Checker::default())
        );
        assert_eq!(
            Checker::decode(&[5, 0, 0, 0, 0, 0, 0, 0]).map(|c| c.size),
            Some(8)
        );
        assert_eq!(Checker::decode(&[1, 2]), None);
    }
}
