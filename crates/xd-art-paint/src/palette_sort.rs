//! Orders for the palette: by hue, saturation, lightness, RGB value, use or whiteness,
//! up or down, over the whole palette or one range of it.
//!
//! The result is a permutation for `Sprite::palette_reorder`, which applies it as one
//! undo step, remapping indexed pixels or not.
//!
//! ```
//! use xd_art_paint::palette_sort::{SortKey, order};
//!
//! let colors = [[255, 255, 255, 255], [0, 0, 0, 255], [128, 128, 128, 255]];
//! assert_eq!(order(&colors, &[], SortKey::Lightness, false, None), [1, 2, 0]);
//! assert_eq!(order(&colors, &[], SortKey::Lightness, true, Some((1, 2))), [0, 2, 1]);
//! ```

use std::cmp::Ordering;

use xd_art_doc::color::{Rgba, luma};

/// What a palette is sorted by. Each one's ascending order is described below; the
/// descending order reverses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortKey {
    /// Around the color wheel from red; grays first, dark to light, so they do not
    /// scatter through the colors.
    Hue,
    /// Grayest to most saturated (HSV saturation).
    Saturation,
    /// Dark to light (Rec. 601 luma).
    Lightness,
    /// The color as one number, red first, then green, then blue.
    Rgb,
    /// Most used first: `usage[i]` pixels use color `i`.
    Use,
    /// Least white to most white: the smallest of the three channels, the white
    /// mixed into the color.
    Whiteness,
}

impl SortKey {
    /// Every key, in the order a menu lists them.
    pub const ALL: [Self; 6] = [
        Self::Hue,
        Self::Saturation,
        Self::Lightness,
        Self::Rgb,
        Self::Use,
        Self::Whiteness,
    ];
}

/// Hue in `0..360` (0 for grays), saturation and value in `0..=1`.
fn hsv(c: Rgba) -> (f32, f32, f32) {
    let [r, g, b] = [c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0);
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    let s = if max > 0.0 { d / max } else { 0.0 };
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, s, max)
}

/// Compares two colors by `key`, ascending.
fn compare(key: SortKey, a: (Rgba, u64), b: (Rgba, u64)) -> Ordering {
    let rgb = |c: Rgba| [c[0], c[1], c[2]];
    match key {
        SortKey::Hue => {
            let k = |c: Rgba| {
                let (h, s, v) = hsv(c);
                (s > 0.0, h, v)
            };
            k(a.0).partial_cmp(&k(b.0)).unwrap_or(Ordering::Equal)
        }
        SortKey::Saturation => hsv(a.0).1.total_cmp(&hsv(b.0).1),
        SortKey::Lightness => luma(rgb(a.0)).cmp(&luma(rgb(b.0))),
        SortKey::Rgb => rgb(a.0).cmp(&rgb(b.0)),
        SortKey::Use => b.1.cmp(&a.1),
        SortKey::Whiteness => {
            let w = |c: Rgba| c[0].min(c[1]).min(c[2]);
            w(a.0).cmp(&w(b.0))
        }
    }
}

/// The palette's indexes in sorted order: position `k` of the result is the index of
/// the color that goes there. Only the indexes inside `range` (inclusive, clamped to
/// the palette) move; the rest keep their places. Colors that compare equal keep
/// their order, both up and down. With [`SortKey::Hue`] grays stay first either way.
#[must_use]
pub fn order(
    colors: &[Rgba],
    usage: &[u64],
    key: SortKey,
    descending: bool,
    range: Option<(usize, usize)>,
) -> Vec<usize> {
    let n = colors.len();
    let mut idx: Vec<usize> = (0..n).collect();
    if n == 0 {
        return idx;
    }
    let (lo, hi) = range.map_or((0, n - 1), |(a, b)| (a.min(b), a.max(b).min(n - 1)));
    if lo >= hi {
        return idx;
    }
    let item = |i: usize| (colors[i], usage.get(i).copied().unwrap_or(0));
    idx[lo..=hi].sort_by(|&a, &b| {
        let (a, b) = (item(a), item(b));
        let o = compare(key, a, b);
        if !descending {
            return o;
        }
        if key == SortKey::Hue {
            // Grays first, then each group reversed.
            let gray = |c: Rgba| hsv(c).1 > 0.0;
            return gray(a.0).cmp(&gray(b.0)).then(o.reverse());
        }
        o.reverse()
    });
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = [255, 0, 0, 255];
    const PINK: Rgba = [255, 160, 160, 255];
    const BLUE: Rgba = [0, 0, 255, 255];
    const GRAY: Rgba = [128, 128, 128, 255];
    const WHITE: Rgba = [255, 255, 255, 255];

    fn sorted(colors: &[Rgba], key: SortKey, down: bool) -> Vec<Rgba> {
        order(colors, &[], key, down, None)
            .into_iter()
            .map(|i| colors[i])
            .collect()
    }

    #[test]
    fn hue_keeps_grays_first_both_ways() {
        let c = [BLUE, WHITE, RED, GRAY];
        assert_eq!(sorted(&c, SortKey::Hue, false), [GRAY, WHITE, RED, BLUE]);
        assert_eq!(sorted(&c, SortKey::Hue, true), [WHITE, GRAY, BLUE, RED]);
    }

    #[test]
    fn each_key_orders_as_described() {
        let c = [PINK, GRAY, RED, WHITE];
        assert_eq!(
            sorted(&c, SortKey::Saturation, false),
            [GRAY, WHITE, PINK, RED]
        );
        assert_eq!(
            sorted(&c, SortKey::Whiteness, false),
            [RED, GRAY, PINK, WHITE]
        );
        assert_eq!(
            sorted(&c, SortKey::Whiteness, true),
            [WHITE, PINK, GRAY, RED]
        );
        assert_eq!(sorted(&c, SortKey::Rgb, false), [GRAY, RED, PINK, WHITE]);
        assert_eq!(
            sorted(&c, SortKey::Lightness, false),
            [RED, GRAY, PINK, WHITE]
        );
        let o = order(&c, &[3, 9, 0, 9], SortKey::Use, false, None);
        assert_eq!(o, [1, 3, 0, 2], "most used first, ties in place");
        let o = order(&c, &[3, 9, 0, 9], SortKey::Use, true, None);
        assert_eq!(o, [2, 0, 1, 3], "least used first, ties still in place");
    }

    #[test]
    fn equal_colors_keep_their_order() {
        let c = [RED, BLUE, RED, BLUE];
        assert_eq!(order(&c, &[], SortKey::Rgb, false, None), [1, 3, 0, 2]);
        assert_eq!(order(&c, &[], SortKey::Rgb, true, None), [0, 2, 1, 3]);
    }

    /// An indexed sprite with a transparent index, two layers (the top one half
    /// see-through) and two frames, using every palette color.
    fn layered() -> xd_art_doc::sprite::Sprite {
        use xd_art_doc::color::ColorMode;
        use xd_art_doc::image::Rect;
        use xd_art_doc::palette::Palette;
        use xd_art_doc::sprite::Sprite;

        let mut s = Sprite::new(8, 8, ColorMode::Indexed).unwrap();
        let mut p = Palette::new([[0; 4], WHITE, RED, GRAY, BLUE, PINK, [0, 0, 0, 255]]);
        p.set_transparent(Some(0));
        s.set_palette(p).unwrap();
        s.add_frame(1);
        let top = s.add_layer("top", None, 1).unwrap();
        let layers = [s.image_layers()[0], top];
        s.begin("paint");
        for f in 0..2 {
            for (n, &l) in layers.iter().enumerate() {
                let id = s.ensure_cel(l, f, Rect::new(0, 0, 8, 8)).unwrap();
                let img = s.edit(id, Rect::new(0, 0, 8, 8)).unwrap();
                for y in 0..8 {
                    for x in 0..8 {
                        img.set(x, y, ((x + 2 * y + 3 * n as i32 + f as i32) % 7) as u32);
                    }
                }
            }
        }
        s.commit();
        s.set_layer(top, None, None, Some(110), None).unwrap();
        s
    }

    #[test]
    fn sorting_with_remap_keeps_the_composited_image() {
        let mut s = layered();
        let frames = |s: &xd_art_doc::sprite::Sprite| {
            (0..2)
                .map(|f| crate::compose::frame_image(s, f))
                .collect::<Vec<_>>()
        };
        let before = frames(&s);
        let palette = s.palette().clone();
        let colors: Vec<Rgba> = palette.colors().collect();
        let usage = [9, 3, 3, 7, 0, 1, 5];
        for key in SortKey::ALL {
            for down in [false, true] {
                for range in [None, Some((1, 5)), Some((6, 2))] {
                    let o = order(&colors, &usage, key, down, range);
                    s.palette_reorder(&o, true).unwrap();
                    assert_eq!(frames(&s), before, "{key:?} down {down} {range:?}");
                    s.undo();
                    assert_eq!(s.palette(), &palette, "{key:?} undoes exactly");
                }
            }
        }
        let o = order(&colors, &usage, SortKey::Whiteness, false, None);
        s.palette_reorder(&o, false).unwrap();
        assert_ne!(frames(&s), before, "without remap the picture changes");
    }

    #[test]
    fn only_the_range_moves() {
        let c = [WHITE, RED, GRAY, BLUE, WHITE];
        assert_eq!(
            order(&c, &[], SortKey::Lightness, false, Some((3, 1))),
            [0, 3, 1, 2, 4]
        );
        assert_eq!(
            order(&c, &[], SortKey::Lightness, false, Some((3, 99))),
            [0, 1, 2, 3, 4],
            "blue then white is already in order"
        );
        let id: Vec<usize> = (0..5).collect();
        assert_eq!(order(&c, &[], SortKey::Rgb, false, Some((2, 2))), id);
        assert!(order(&[], &[], SortKey::Hue, false, None).is_empty());
    }
}
