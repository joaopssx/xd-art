//! Palettes put together and taken apart: several joined into one, a part of one kept,
//! the colors a picture uses, and a palette written as text to share.
//!
//! Colors are RGBA, so a clear entry is a color like any other: it is kept by every
//! operation and only equals another clear entry with the same numbers.

use std::collections::HashSet;
use std::fmt::Write as _;

/// A palette color and its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Swatch {
    /// The color.
    pub rgba: [u8; 4],
    /// Its name.
    pub name: Option<String>,
}

impl Swatch {
    /// `rgba` without a name.
    #[must_use]
    pub fn new(rgba: [u8; 4]) -> Self {
        Self { rgba, name: None }
    }
}

/// The palettes of `lists` one after the other, dropping colors already in when `dedupe`
/// is on (the first keeps its place and name), and stopping at `limit` colors.
/// Returns the palette and how many colors did not fit.
#[must_use]
pub fn concat(lists: &[&[Swatch]], dedupe: bool, limit: usize) -> (Vec<Swatch>, usize) {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut over = 0;
    for s in lists.iter().flat_map(|l| l.iter()) {
        if dedupe && !seen.insert(s.rgba) {
            continue;
        }
        if out.len() < limit {
            out.push(s.clone());
        } else {
            over += 1;
        }
    }
    (out, over)
}

/// The colors of `list` at `indices`, in the order given, skipping indices past the end
/// and repeats.
#[must_use]
pub fn pick(list: &[Swatch], indices: &[usize]) -> Vec<Swatch> {
    let mut seen = HashSet::new();
    indices
        .iter()
        .filter(|&&i| i < list.len() && seen.insert(i))
        .map(|&i| list[i].clone())
        .collect()
}

/// The colors of `list` from index `from` to `to`, both included, in either order.
#[must_use]
pub fn range(list: &[Swatch], from: usize, to: usize) -> Vec<Swatch> {
    let (a, b) = (from.min(to), from.max(to));
    list.iter()
        .skip(a)
        .take(b.saturating_sub(a) + 1)
        .cloned()
        .collect()
}

/// The colors of `list` that appear among `pixels`, in palette order. Pixels are
/// matched exactly; a clear pixel matches only a clear entry with the same numbers.
#[must_use]
pub fn used(list: &[Swatch], pixels: impl Iterator<Item = [u8; 4]>) -> Vec<Swatch> {
    let present: HashSet<[u8; 4]> = pixels.collect();
    let mut seen = HashSet::new();
    list.iter()
        .filter(|s| present.contains(&s.rgba) && seen.insert(s.rgba))
        .cloned()
        .collect()
}

/// The distinct colors of `pixels` in the order first met, at most `limit`; returns
/// them and whether there were more.
#[must_use]
pub fn distinct(pixels: impl Iterator<Item = [u8; 4]>, limit: usize) -> (Vec<[u8; 4]>, bool) {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in pixels {
        if seen.insert(p) {
            if out.len() == limit {
                return (out, true);
            }
            out.push(p);
        }
    }
    (out, false)
}

/// The order of extracted colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    /// As first met, reading row by row.
    #[default]
    Seen,
    /// Darkest first, by perceptual lightness (Oklab L).
    Lightness,
    /// Grays first (darkest first), then by hue angle from red through yellow, green
    /// and blue.
    Hue,
    /// The most used first.
    Frequency,
}

/// The distinct visible colors of `pixels` (clear ones skipped), sorted as `sort` says,
/// at most `limit`, with whether some were left out. The order is stable: the same
/// pixels always give the same list, ties keeping the order first met, and colors left
/// out by the limit are the last ones in that order.
#[must_use]
pub fn extract(
    pixels: impl Iterator<Item = [u8; 4]>,
    limit: usize,
    sort: Sort,
) -> (Vec<[u8; 4]>, bool) {
    let mut order: Vec<[u8; 4]> = Vec::new();
    let mut count: std::collections::HashMap<[u8; 4], u64> = std::collections::HashMap::new();
    for p in pixels.filter(|p| p[3] > 0) {
        let n = count.entry(p).or_insert(0);
        if *n == 0 {
            order.push(p);
        }
        *n += 1;
    }
    let lab = |c: [u8; 4]| crate::ok::from_srgb(crate::ok::unit([c[0], c[1], c[2]]));
    match sort {
        Sort::Seen => {}
        Sort::Lightness => order.sort_by(|a, b| lab(*a).l.total_cmp(&lab(*b).l)),
        Sort::Hue => order.sort_by(|a, b| {
            let key = |c: [u8; 4]| {
                let l = lab(c);
                let chroma = l.a.hypot(l.b);
                if chroma < 0.02 {
                    (0, 0.0, l.l)
                } else {
                    (1, l.b.atan2(l.a).to_degrees().rem_euclid(360.0), l.l)
                }
            };
            let (ka, kb) = (key(*a), key(*b));
            ka.0.cmp(&kb.0)
                .then(ka.1.total_cmp(&kb.1))
                .then(ka.2.total_cmp(&kb.2))
        }),
        Sort::Frequency => order.sort_by(|a, b| count[b].cmp(&count[a])),
    }
    let more = order.len() > limit;
    order.truncate(limit);
    (order, more)
}

/// A text form of a palette to share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Share {
    /// `rrggbb` per line (`rrggbbaa` when not opaque).
    Lines,
    /// `rrggbb-rrggbb-...`, the form palette sites put in their links.
    Slug,
}

fn hex(c: [u8; 4]) -> String {
    let [r, g, b, a] = c;
    if a == 255 {
        format!("{r:02x}{g:02x}{b:02x}")
    } else {
        format!("{r:02x}{g:02x}{b:02x}{a:02x}")
    }
}

/// `list` as text in `form`.
#[must_use]
pub fn share(list: &[Swatch], form: Share) -> String {
    match form {
        Share::Lines => list.iter().fold(String::new(), |mut s, c| {
            let _ = writeln!(s, "{}", hex(c.rgba));
            s
        }),
        Share::Slug => list
            .iter()
            .map(|c| hex(c.rgba))
            .collect::<Vec<_>>()
            .join("-"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sw(v: &[[u8; 4]]) -> Vec<Swatch> {
        v.iter().map(|&c| Swatch::new(c)).collect()
    }

    const CLEAR: [u8; 4] = [0, 0, 0, 0];
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];

    #[test]
    fn concat_dedupes_keeps_clear_and_counts_what_did_not_fit() {
        let (a, b) = (sw(&[CLEAR, RED]), sw(&[RED, BLUE, BLACK]));
        let (all, over) = concat(&[&a, &b], false, 256);
        assert_eq!((all.len(), over), (5, 0));
        let (once, _) = concat(&[&a, &b], true, 256);
        assert_eq!(
            once,
            sw(&[CLEAR, RED, BLUE, BLACK]),
            "clear differs from black"
        );
        let (cut, over) = concat(&[&a, &b], true, 3);
        assert_eq!((cut.len(), over), (3, 1));
    }

    #[test]
    fn subsets_by_index_range_and_use() {
        let p = sw(&[CLEAR, RED, BLUE, BLACK]);
        assert_eq!(pick(&p, &[3, 1, 3, 9]), sw(&[BLACK, RED]));
        assert_eq!(range(&p, 2, 1), sw(&[RED, BLUE]));
        assert_eq!(range(&p, 3, 9), sw(&[BLACK]));
        assert_eq!(
            used(&p, [BLUE, CLEAR, BLUE, [1, 1, 1, 255]].into_iter()),
            sw(&[CLEAR, BLUE])
        );
        assert_eq!(
            distinct([RED, RED, BLUE, BLACK].into_iter(), 2),
            (vec![RED, BLUE], true)
        );
        assert_eq!(distinct([RED, RED].into_iter(), 2), (vec![RED], false));
    }

    #[test]
    fn share_forms() {
        let p = sw(&[RED, [0, 0, 255, 128]]);
        assert_eq!(share(&p, Share::Lines), "ff0000\n0000ff80\n");
        assert_eq!(share(&p, Share::Slug), "ff0000-0000ff80");
    }

    #[test]
    fn extraction_sorts_and_is_stable() {
        const WHITE: [u8; 4] = [255, 255, 255, 255];
        const GREEN: [u8; 4] = [0, 200, 0, 255];
        let px = [WHITE, RED, CLEAR, GREEN, RED, BLACK, RED, GREEN];
        assert_eq!(
            extract(px.into_iter(), 9, Sort::Seen),
            (vec![WHITE, RED, GREEN, BLACK], false)
        );
        assert_eq!(
            extract(px.into_iter(), 9, Sort::Lightness).0,
            vec![BLACK, RED, GREEN, WHITE]
        );
        assert_eq!(
            extract(px.into_iter(), 9, Sort::Hue).0,
            vec![BLACK, WHITE, RED, GREEN]
        );
        assert_eq!(
            extract(px.into_iter(), 9, Sort::Frequency).0,
            vec![RED, GREEN, WHITE, BLACK]
        );
        assert_eq!(
            extract(px.into_iter(), 2, Sort::Frequency),
            (vec![RED, GREEN], true)
        );
        for sort in [Sort::Seen, Sort::Lightness, Sort::Hue, Sort::Frequency] {
            assert_eq!(
                extract(px.into_iter(), 9, sort),
                extract(px.into_iter(), 9, sort),
                "the same every time"
            );
        }
    }
}
