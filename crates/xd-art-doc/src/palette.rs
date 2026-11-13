//! The sprite's palette and its transparent index.

use crate::color::Rgba;

/// One palette color.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Entry {
    /// The color.
    pub rgba: Rgba,
    /// An optional name, shown in the palette panel and kept in files.
    pub name: Option<String>,
}

/// An ordered list of up to 256 colors. In an indexed sprite, pixels are indices into
/// it, and `transparent` (when set) is the index drawn as nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Palette {
    entries: Vec<Entry>,
    transparent: Option<u8>,
}

/// Most colors a palette can hold, so that every index fits in a byte.
pub const MAX_COLORS: usize = 256;

impl Palette {
    /// A palette of unnamed colors, cut at [`MAX_COLORS`].
    #[must_use]
    pub fn new(colors: impl IntoIterator<Item = Rgba>) -> Self {
        Self {
            entries: colors
                .into_iter()
                .take(MAX_COLORS)
                .map(|rgba| Entry { rgba, name: None })
                .collect(),
            transparent: None,
        }
    }

    /// Number of colors.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no colors.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The color at `i`, transparent black past the end.
    #[must_use]
    pub fn get(&self, i: usize) -> Rgba {
        self.entries.get(i).map_or([0; 4], |e| e.rgba)
    }

    /// The entries.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The colors, in order.
    pub fn colors(&self) -> impl Iterator<Item = Rgba> + '_ {
        self.entries.iter().map(|e| e.rgba)
    }

    /// The index drawn as transparent in indexed sprites.
    #[must_use]
    pub fn transparent(&self) -> Option<u8> {
        self.transparent
    }

    /// Sets the transparent index; one past the end is refused and leaves it unset.
    pub fn set_transparent(&mut self, index: Option<u8>) {
        self.transparent = index.filter(|&i| usize::from(i) < self.entries.len());
    }

    /// The color an index stands for: the palette color, or nothing for the transparent
    /// index.
    #[must_use]
    pub fn rgba(&self, index: u32) -> Rgba {
        if self.transparent == Some(index as u8) {
            return [0; 4];
        }
        self.get(index as usize)
    }

    /// Adds a color at the end and returns its index, or `None` when the palette is
    /// full.
    pub fn push(&mut self, rgba: Rgba) -> Option<u8> {
        if self.entries.len() >= MAX_COLORS {
            return None;
        }
        self.entries.push(Entry { rgba, name: None });
        Some((self.entries.len() - 1) as u8)
    }

    /// The index of the color closest to `c` by the redmean distance, never the
    /// transparent index. `None` for a palette with no opaque entry.
    #[must_use]
    pub fn nearest(&self, c: [u8; 3]) -> Option<u8> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(i, _)| self.transparent != Some(*i as u8))
            .min_by_key(|(_, e)| redmean(c, [e.rgba[0], e.rgba[1], e.rgba[2]]))
            .map(|(i, _)| i as u8)
    }
}

/// The squared redmean distance: a cheap RGB distance weighted the way the eye is,
/// scaled to integers.
fn redmean(a: [u8; 3], b: [u8; 3]) -> u32 {
    let rm = u32::midpoint(u32::from(a[0]), u32::from(b[0]));
    let d = |i: usize| u32::from(a[i].abs_diff(b[i]));
    (((512 + rm) * d(0) * d(0)) >> 8) + 4 * d(1) * d(1) + (((767 - rm) * d(2) * d(2)) >> 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_skips_the_transparent_index() {
        let mut p = Palette::new([[0, 0, 0, 0], [10, 10, 10, 255], [250, 0, 0, 255]]);
        p.transparent = Some(0);
        assert_eq!(p.nearest([0, 0, 0]), Some(1));
        assert_eq!(p.nearest([200, 30, 30]), Some(2));
        assert_eq!(p.rgba(0), [0; 4]);
        assert_eq!(Palette::default().nearest([1, 2, 3]), None);
    }

    #[test]
    fn push_stops_at_256() {
        let mut p = Palette::new(std::iter::repeat_n([1, 2, 3, 255], 300));
        assert_eq!(p.len(), MAX_COLORS);
        assert_eq!(p.push([0; 4]), None);
    }
}
