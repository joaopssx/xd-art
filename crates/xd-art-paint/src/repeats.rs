//! Repeated regions: the places in a picture that hold the same pixels as a chosen
//! rectangle (optionally mirrored), so that one copy can be edited and the edit carried
//! to all of them.
//!
//! Places are tried at every position, reading order, and taken when at most
//! `tolerance` pixels differ; a place that overlaps the rectangle or a place already
//! taken is skipped. A rectangle that is entirely clear matches nothing.

use xd_art_doc::image::{Image, Rect};

/// How a found copy is turned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turn {
    /// As it is.
    Same,
    /// Mirrored left to right.
    MirrorX,
    /// Mirrored top to bottom.
    MirrorY,
}

/// A copy of the rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Found {
    /// Its top left corner.
    pub at: (i32, i32),
    /// How it is turned.
    pub turn: Turn,
}

/// The pixel of a `w` by `h` block at `(x, y)` read through `turn`.
fn through(turn: Turn, (x, y): (u32, u32), (w, h): (u32, u32)) -> (u32, u32) {
    match turn {
        Turn::Same => (x, y),
        Turn::MirrorX => (w - 1 - x, y),
        Turn::MirrorY => (x, h - 1 - y),
    }
}

/// The copies of `area` in `img`, the mirrored ones too when `mirror` is on.
#[must_use]
pub fn find(img: &Image, area: Rect, mirror: bool, tolerance: u32) -> Vec<Found> {
    let area = area.intersect(img.rect());
    if area.is_empty() {
        return Vec::new();
    }
    let (w, h) = (area.w, area.h);
    let block: Vec<u32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| img.at(area.x as u32 + x, area.y as u32 + y))
        .collect();
    if block.iter().all(|&v| xd_art_doc::color::unpack(v)[3] == 0) {
        return Vec::new();
    }
    let turns: &[Turn] = if mirror {
        &[Turn::Same, Turn::MirrorX, Turn::MirrorY]
    } else {
        &[Turn::Same]
    };
    let mut taken: Vec<Rect> = vec![area];
    let mut out = Vec::new();
    for y in 0..=(img.height() - h) as i32 {
        for x in 0..=(img.width() - w) as i32 {
            let here = Rect::new(x, y, w, h);
            if taken.iter().any(|t| !t.intersect(here).is_empty()) {
                continue;
            }
            let found = turns.iter().copied().find(|&turn| {
                let mut off = 0;
                for by in 0..h {
                    for bx in 0..w {
                        let (sx, sy) = through(turn, (bx, by), (w, h));
                        if img.at(x as u32 + bx, y as u32 + by) != block[(sy * w + sx) as usize] {
                            off += 1;
                            if off > tolerance {
                                return false;
                            }
                        }
                    }
                }
                true
            });
            if let Some(turn) = found {
                taken.push(here);
                out.push(Found { at: (x, y), turn });
            }
        }
    }
    out
}

/// `img` with the pixels of `area` copied onto every one of `copies`, each turned as
/// found, so an edit of the rectangle reaches them all.
#[must_use]
pub fn propagate(img: &Image, area: Rect, copies: &[Found]) -> Image {
    let mut out = img.clone();
    let (w, h) = (area.w, area.h);
    for c in copies {
        for by in 0..h {
            for bx in 0..w {
                let (sx, sy) = through(c.turn, (bx, by), (w, h));
                if let Some(v) = img.get(area.x + sx as i32, area.y + sy as i32) {
                    out.set(c.at.0 + bx as i32, c.at.1 + by as i32, v);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    /// A 3 by 2 motif: an L of two colors.
    fn stamp(img: &mut Image, at: (i32, i32), mirrored: bool) {
        let px = [((0, 0), 1u8), ((0, 1), 1), ((1, 1), 2), ((2, 1), 2)];
        for ((x, y), c) in px {
            let x = if mirrored { 2 - x } else { x };
            img.set(at.0 + x, at.1 + y, pack([c * 100, 0, 0, 255]));
        }
    }

    #[test]
    fn copies_are_found_mirrored_too_and_edits_reach_them() {
        let mut img = Image::new(20, 10, ColorMode::Rgba).unwrap();
        stamp(&mut img, (1, 1), false);
        stamp(&mut img, (10, 1), false);
        stamp(&mut img, (5, 6), true);
        let area = Rect::new(1, 1, 3, 2);
        let plain = find(&img, area, false, 0);
        assert_eq!(
            plain,
            [Found {
                at: (10, 1),
                turn: Turn::Same
            }]
        );
        let all = find(&img, area, true, 0);
        assert_eq!(all.len(), 2);
        assert!(all.contains(&Found {
            at: (5, 6),
            turn: Turn::MirrorX
        }));
        // Edit the first copy and carry it over.
        img.set(2, 1, pack([0, 0, 255, 255]));
        let out = propagate(&img, area, &all);
        assert_eq!(out.at(11, 1), pack([0, 0, 255, 255]));
        assert_eq!(
            out.at(6, 6),
            pack([0, 0, 255, 255]),
            "mirrored, the middle stays the middle"
        );
        assert_eq!(out.at(0, 0), img.at(0, 0), "nothing else moves");
    }

    #[test]
    fn tolerance_and_empty_regions() {
        let mut img = Image::new(12, 4, ColorMode::Rgba).unwrap();
        stamp(&mut img, (0, 0), false);
        stamp(&mut img, (6, 0), false);
        img.set(8, 1, pack([7, 7, 7, 255]));
        let area = Rect::new(0, 0, 3, 2);
        assert!(find(&img, area, false, 0).is_empty(), "one pixel differs");
        assert_eq!(find(&img, area, false, 1).len(), 1);
        assert!(
            find(&img, Rect::new(4, 2, 2, 2), false, 0).is_empty(),
            "a clear region matches nothing"
        );
    }
}
