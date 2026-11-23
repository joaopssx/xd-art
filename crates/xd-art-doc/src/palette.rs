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

    /// Changes the color at `i`; nothing past the end.
    pub fn set(&mut self, i: usize, rgba: Rgba) {
        if let Some(e) = self.entries.get_mut(i) {
            e.rgba = rgba;
        }
    }

    /// Names the color at `i`; an empty name removes it.
    pub fn rename(&mut self, i: usize, name: &str) {
        if let Some(e) = self.entries.get_mut(i) {
            e.name = (!name.is_empty()).then(|| name.to_owned());
        }
    }

    /// Inserts `entry` before index `at` (at the end when past it). Returns the new
    /// index of every old one, or `None` when the palette is full.
    pub fn insert(&mut self, at: usize, entry: Entry) -> Option<Vec<u8>> {
        if self.entries.len() >= MAX_COLORS {
            return None;
        }
        let at = at.min(self.entries.len());
        let map = (0..self.entries.len())
            .map(|o| if o < at { o as u8 } else { (o + 1) as u8 })
            .collect();
        self.entries.insert(at, entry);
        Some(self.follow(map))
    }

    /// Removes the color at `i`. Returns the new index of every old one; pixels of the
    /// removed color go to the closest remaining one. `None` when `i` is past the end,
    /// is the transparent index (unset that first) or is the only color.
    pub fn remove(&mut self, i: usize) -> Option<Vec<u8>> {
        if i >= self.entries.len() || self.entries.len() == 1 || self.transparent == Some(i as u8) {
            return None;
        }
        let gone = self.entries.remove(i);
        let mut map: Vec<u8> = (0..=self.entries.len())
            .map(|o| if o > i { (o - 1) as u8 } else { o as u8 })
            .collect();
        let t = self.transparent;
        self.transparent = t.map(|t| map[usize::from(t)]);
        map[i] = self
            .nearest([gone.rgba[0], gone.rgba[1], gone.rgba[2]])
            .unwrap_or(0);
        Some(map)
    }

    /// Moves the color at `from` so it ends up at `to`. Returns the new index of every
    /// old one.
    pub fn move_to(&mut self, from: usize, to: usize) -> Vec<u8> {
        let n = self.entries.len();
        let mut order: Vec<usize> = (0..n).collect();
        if from < n && to < n {
            let e = self.entries.remove(from);
            self.entries.insert(to, e);
            let o = order.remove(from);
            order.insert(to, o);
        }
        let mut map = vec![0; n];
        for (new, old) in order.into_iter().enumerate() {
            map[old] = new as u8;
        }
        self.follow(map)
    }

    /// Puts the entries in a new order: position `k` takes what was at `order[k]`.
    /// Returns the new index of every old one, or `None` when `order` is not a
    /// permutation of the indexes.
    pub fn reorder(&mut self, order: &[usize]) -> Option<Vec<u8>> {
        let n = self.entries.len();
        let mut map = vec![u8::MAX; n];
        if order.len() != n {
            return None;
        }
        for (new, &old) in order.iter().enumerate() {
            if old >= n || map[old] != u8::MAX {
                return None;
            }
            map[old] = new as u8;
        }
        self.entries = order.iter().map(|&o| self.entries[o].clone()).collect();
        Some(self.follow(map))
    }

    /// Exchanges two colors. Returns the new index of every old one.
    pub fn swap(&mut self, a: usize, b: usize) -> Vec<u8> {
        let n = self.entries.len();
        let mut map: Vec<u8> = (0..n).map(|i| i as u8).collect();
        if a < n && b < n {
            self.entries.swap(a, b);
            map.swap(a, b);
        }
        self.follow(map)
    }

    /// Moves the transparent index the way `map` moves every index.
    fn follow(&mut self, map: Vec<u8>) -> Vec<u8> {
        self.transparent = self.transparent.map(|t| map[usize::from(t)]);
        map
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

    fn colors(p: &Palette) -> Vec<u8> {
        p.colors().map(|c| c[0]).collect()
    }

    #[test]
    fn edits_report_where_indices_went() {
        let mut p = Palette::new([[10, 0, 0, 255], [20, 0, 0, 255], [30, 0, 0, 255]]);
        p.set_transparent(Some(2));
        assert_eq!(
            p.insert(
                1,
                Entry {
                    rgba: [16, 0, 0, 255],
                    name: None
                }
            )
            .unwrap(),
            [0, 2, 3]
        );
        assert_eq!(colors(&p), [10, 16, 20, 30]);
        assert_eq!(p.transparent(), Some(3));
        assert_eq!(p.move_to(3, 0), [1, 2, 3, 0]);
        assert_eq!(colors(&p), [30, 10, 16, 20]);
        assert_eq!(p.transparent(), Some(0));
        assert_eq!(p.swap(1, 3), [0, 3, 2, 1]);
        assert_eq!(colors(&p), [30, 20, 16, 10]);
        // The removed 16 goes to the closest remaining color, 20, now at 1.
        assert_eq!(p.remove(2).unwrap(), [0, 1, 1, 2]);
        assert_eq!(colors(&p), [30, 20, 10]);
        assert!(p.remove(0).is_none(), "transparent index");
        p.rename(1, "skin");
        assert_eq!(p.entries()[1].name.as_deref(), Some("skin"));
    }

    #[test]
    fn push_stops_at_256() {
        let mut p = Palette::new(std::iter::repeat_n([1, 2, 3, 255], 300));
        assert_eq!(p.len(), MAX_COLORS);
        assert_eq!(p.push([0; 4]), None);
    }
}
