//! Finding irregular steps in one pixel lines and curves, with a fix for each to take
//! or leave.
//!
//! Two kinds are found, both reading which pixels are drawn (not clear):
//!
//! - a doubled corner: a pixel with exactly two drawn neighbours, one across and one up
//!   or down, which touch each other at a corner: the line turns through an L where a
//!   diagonal step would do, so it looks thicker there. The fix clears it.
//! - a bump: a pixel whose only drawn neighbours are the two diagonal ones on the same
//!   side, with the pixel between them on that side clear: one pixel stuck out of a
//!   straight run. The fix moves it back into the run.

use xd_art_doc::color::unpack;
use xd_art_doc::image::Image;

/// What is wrong at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A doubled corner pixel.
    Corner,
    /// A pixel stuck out of a straight run.
    Bump,
}

/// One suggestion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Jag {
    /// The pixel at fault.
    pub at: (i32, i32),
    /// What is wrong.
    pub kind: Kind,
    /// Where a bump's pixel goes; `None` for a corner, which is cleared.
    pub to: Option<(i32, i32)>,
}

/// Every jag of `img`, in reading order.
#[must_use]
pub fn find(img: &Image) -> Vec<Jag> {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let on = |x: i32, y: i32| {
        x >= 0 && y >= 0 && x < w && y < h && unpack(img.at(x as u32, y as u32))[3] > 0
    };
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if !on(x, y) {
                continue;
            }
            let around: Vec<(i32, i32)> = [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ]
            .into_iter()
            .filter(|&(dx, dy)| on(x + dx, y + dy))
            .collect();
            if around.len() != 2 {
                continue;
            }
            let (a, b) = (around[0], around[1]);
            let straight = |d: (i32, i32)| d.0 == 0 || d.1 == 0;
            // One across and one up or down, touching at a corner.
            if straight(a)
                && straight(b)
                && a.0 * b.0 == 0
                && a.1 * b.1 == 0
                && (a.0 + b.0).abs() == 1
                && (a.1 + b.1).abs() == 1
            {
                out.push(Jag {
                    at: (x, y),
                    kind: Kind::Corner,
                    to: None,
                });
                continue;
            }
            // Both diagonal and on one side: above, below, left or right.
            if !straight(a) && !straight(b) {
                let side = if a.1 == b.1 {
                    Some((0, a.1))
                } else if a.0 == b.0 {
                    Some((a.0, 0))
                } else {
                    None
                };
                if let Some((sx, sy)) = side
                    && !on(x + sx, y + sy)
                {
                    out.push(Jag {
                        at: (x, y),
                        kind: Kind::Bump,
                        to: Some((x + sx, y + sy)),
                    });
                }
            }
        }
    }
    out
}

/// `img` with `jags` fixed: corners cleared to `clear`, bumps moved into their run.
#[must_use]
pub fn fix(img: &Image, jags: &[Jag], clear: u32) -> Image {
    let mut out = img.clone();
    for j in jags {
        let v = img.at(j.at.0 as u32, j.at.1 as u32);
        out.set(j.at.0, j.at.1, clear);
        if let Some(to) = j.to {
            out.set(to.0, to.1, v);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    fn draw(points: &[(i32, i32)]) -> Image {
        let mut img = Image::new(16, 8, ColorMode::Rgba).unwrap();
        for &(x, y) in points {
            img.set(x, y, pack([9, 9, 9, 255]));
        }
        img
    }

    #[test]
    fn one_pixel_out_of_a_line_is_found_and_put_back() {
        let mut pts: Vec<(i32, i32)> = (1..12).map(|x| (x, 4)).collect();
        pts.retain(|&p| p != (6, 4));
        pts.push((6, 3));
        let img = draw(&pts);
        let jags = find(&img);
        assert_eq!(
            jags,
            [Jag {
                at: (6, 3),
                kind: Kind::Bump,
                to: Some((6, 4))
            }]
        );
        let fixed = fix(&img, &jags, 0);
        assert_eq!(
            fixed,
            draw(&(1..12).map(|x| (x, 4)).collect::<Vec<_>>()),
            "exactly that pixel moved"
        );
    }

    #[test]
    fn doubled_corners_are_found_and_clean_lines_are_left() {
        // A staircase with an L at (4, 2).
        let img = draw(&[(2, 0), (3, 1), (4, 1), (4, 2), (5, 3), (6, 4)]);
        let jags = find(&img);
        assert_eq!(jags.len(), 1);
        assert_eq!(jags[0].kind, Kind::Corner);
        assert!(find(&fix(&img, &jags, 0)).is_empty());
        let clean = draw(&[(0, 0), (1, 0), (2, 1), (3, 1), (4, 2), (5, 2), (6, 3)]);
        assert!(find(&clean).is_empty(), "a 2:1 line is regular");
        assert!(find(&draw(&(0..10).map(|x| (x, 2)).collect::<Vec<_>>())).is_empty());
    }
}
