//! Recoloring by whole ramps: every color of a source ramp becomes the color at the
//! same place along a target ramp, so a character's palette changes while what was
//! darker stays darker. Ramps of different lengths meet by relative place: the ends
//! meet the ends and the rest the nearest place between.

use std::collections::HashMap;

use xd_art_doc::color::{pack, unpack};
use xd_art_doc::image::Image;

/// The color map from `from` to `to` (both darkest first): entry `i` of `from` goes to
/// the entry of `to` at the same relative place. Empty when either is empty.
#[must_use]
pub fn mapping(from: &[[u8; 4]], to: &[[u8; 4]]) -> HashMap<[u8; 4], [u8; 4]> {
    let mut m = HashMap::new();
    if from.is_empty() || to.is_empty() {
        return m;
    }
    let (a, b) = (from.len() - 1, to.len() - 1);
    for (i, &c) in from.iter().enumerate() {
        let j = (i * b + a / 2).checked_div(a).unwrap_or(0);
        m.entry(c).or_insert(to[j]);
    }
    m
}

/// `img` (RGBA) with every color of the map's keys replaced, alpha kept from the pixel.
#[must_use]
pub fn swap<S: std::hash::BuildHasher>(img: &Image, map: &HashMap<[u8; 4], [u8; 4], S>) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            let key = [c[0], c[1], c[2], 255];
            if c[3] > 0
                && let Some(t) = map.get(&key).or_else(|| map.get(&c))
            {
                out.set(x as i32, y as i32, pack([t[0], t[1], t[2], c[3]]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    const A: [[u8; 4]; 3] = [[40, 0, 0, 255], [120, 0, 0, 255], [220, 0, 0, 255]];
    const B: [[u8; 4]; 3] = [[0, 0, 40, 255], [0, 0, 120, 255], [0, 0, 220, 255]];

    fn sprite() -> Image {
        let mut img = Image::new(4, 2, ColorMode::Rgba).unwrap();
        for (i, c) in A.iter().enumerate() {
            img.set(i as i32, 0, pack(*c));
        }
        img.set(3, 1, pack([9, 9, 9, 255]));
        img
    }

    #[test]
    fn swapping_there_and_back_gives_the_picture_back() {
        let img = sprite();
        let there = swap(&img, &mapping(&A, &B));
        assert_eq!(unpack(there.at(0, 0)), B[0], "dark stays dark");
        assert_eq!(unpack(there.at(2, 0)), B[2]);
        assert_eq!(there.at(3, 1), img.at(3, 1), "other colors stay");
        assert_eq!(swap(&there, &mapping(&B, &A)), img);
    }

    #[test]
    fn ramps_of_other_lengths_meet_by_place() {
        let long = [
            [1, 1, 1, 255],
            [2, 2, 2, 255],
            [3, 3, 3, 255],
            [4, 4, 4, 255],
            [5, 5, 5, 255],
        ];
        let m = mapping(&A, &long);
        assert_eq!((m[&A[0]], m[&A[1]], m[&A[2]]), (long[0], long[2], long[4]));
        let short = mapping(&long, &A[..2]);
        assert_eq!((short[&long[0]], short[&long[4]]), (A[0], A[1]));
        assert!(mapping(&A, &[]).is_empty());
        let mut half = sprite();
        half.set(0, 1, pack([40, 0, 0, 100]));
        assert_eq!(
            unpack(swap(&half, &mapping(&A, &B)).at(0, 1)),
            [0, 0, 40, 100],
            "alpha kept"
        );
    }
}
