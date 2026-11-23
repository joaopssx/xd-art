//! Despeckle: each pixel becomes the median of its neighbourhood.
//!
//! A lone pixel unlike its neighbours (salt and pepper noise) is outvoted and takes their
//! value, while edges between two areas stay sharp, since the median is always one of
//! the values there and never a blend.
//!
//! - The neighbourhood is the square of `2 * radius + 1` pixels a side (3 by 3 for
//!   radius 1, 5 by 5 for radius 2), repeating the edge pixels past the picture.
//! - [`Median::Channels`] takes the median of each channel on its own, alpha included.
//! - [`Median::Lightness`] picks the neighbour of median lightness (Rec. 601 luma) and
//!   takes its whole color, so the result is always a color already there. Indexed
//!   sprites use this, so the result keeps to the palette.
//! - With a threshold, only pixels that differ from their median by more than it (the
//!   largest difference of any channel) change, which keeps fine detail drawn on
//!   purpose when it is less contrasted than the noise.

use xd_art_doc::color::{ColorMode, Rgba, luma, pack, unpack};
use xd_art_doc::image::Image;
use xd_art_doc::sprite::Sprite;

use super::{Target, apply};
use crate::Result;

/// How the median is taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Median {
    /// Each channel on its own.
    #[default]
    Channels,
    /// The whole color of the neighbour of median lightness.
    Lightness,
}

/// Despeckle settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Despeckle {
    /// How far the neighbourhood reaches each way, 1 to 7.
    pub radius: u8,
    /// Only pixels differing from their median by more than this change; 0 for all.
    pub threshold: u8,
    /// How the median is taken.
    pub how: Median,
}

impl Default for Despeckle {
    fn default() -> Self {
        Self {
            radius: 1,
            threshold: 0,
            how: Median::Channels,
        }
    }
}

/// The largest difference between two colors in any channel.
fn differs(a: Rgba, b: Rgba) -> u8 {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
}

/// The neighbourhood of `(x, y)`, edge pixels repeated.
fn around(px: &[Rgba], (w, h): (i32, i32), (x, y): (i32, i32), r: i32, out: &mut Vec<Rgba>) {
    out.clear();
    for j in -r..=r {
        let sy = (y + j).clamp(0, h - 1);
        for i in -r..=r {
            let sx = (x + i).clamp(0, w - 1);
            out.push(px[(sy * w + sx) as usize]);
        }
    }
}

/// The median of `n`, by `how`. `n` is reordered.
fn median_of(n: &mut [Rgba], how: Median) -> Rgba {
    let mid = n.len() / 2;
    match how {
        Median::Channels => [0, 1, 2, 3].map(|c| {
            let mut v: Vec<u8> = n.iter().map(|p| p[c]).collect();
            *v.select_nth_unstable(mid).1
        }),
        Median::Lightness => {
            // Ties in lightness go by the color itself, so the pick never depends on order.
            n.sort_unstable_by_key(|p| (luma([p[0], p[1], p[2]]), *p));
            n[mid]
        }
    }
}

/// `img` despeckled.
#[must_use]
pub fn despeckle(img: &Image, d: &Despeckle) -> Image {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let px: Vec<Rgba> = img.pixels().map(unpack).collect();
    let r = i32::from(d.radius.clamp(1, 7));
    let mut out = img.clone();
    let mut n = Vec::with_capacity(((2 * r + 1) * (2 * r + 1)) as usize);
    for y in 0..h {
        for x in 0..w {
            around(&px, (w, h), (x, y), r, &mut n);
            let m = median_of(&mut n, d.how);
            let old = px[(y * w + x) as usize];
            if m != old && differs(m, old) > d.threshold {
                out.put(x as u32, y as u32, pack(m));
            }
        }
    }
    out
}

/// Despeckles the cels of `target` as one undo step; an indexed sprite always takes the
/// median by lightness. Returns how many pixels changed.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on, or a frame is past the end.
pub fn despeckle_in(s: &mut Sprite, target: &Target, d: &Despeckle) -> Result<usize> {
    let d = if s.mode() == ColorMode::Indexed {
        Despeckle {
            how: Median::Lightness,
            ..*d
        }
    } else {
        *d
    };
    apply(s, "despeckle", target, |img| despeckle(img, &d))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUND: Rgba = [40, 60, 80, 255];

    fn picture(f: impl Fn(i32, i32) -> Rgba) -> Image {
        let mut img = Image::new(9, 9, ColorMode::Rgba).unwrap();
        for y in 0..9 {
            for x in 0..9 {
                img.set(x, y, pack(f(x, y)));
            }
        }
        img
    }

    #[test]
    fn a_lone_pixel_goes_away() {
        let speck = picture(|x, y| {
            if (x, y) == (4, 4) {
                [250, 250, 250, 255]
            } else {
                GROUND
            }
        });
        for how in [Median::Channels, Median::Lightness] {
            for radius in [1, 2] {
                let d = Despeckle {
                    radius,
                    how,
                    ..Despeckle::default()
                };
                let out = despeckle(&speck, &d);
                assert!(
                    out.pixels().all(|v| unpack(v) == GROUND),
                    "{how:?} {radius}"
                );
            }
        }
    }

    #[test]
    fn a_threshold_keeps_a_faint_line_and_still_removes_the_speck() {
        let line = [80, 100, 120, 255];
        let img = picture(|x, y| match (x, y) {
            (2, 2) => [250, 250, 250, 255],
            (_, 6) => line,
            _ => GROUND,
        });
        let d = Despeckle {
            threshold: 100,
            ..Despeckle::default()
        };
        let out = despeckle(&img, &d);
        assert_eq!(
            unpack(out.at(2, 2)),
            GROUND,
            "the speck is far from its median"
        );
        assert!(
            (0..9).all(|x| unpack(out.at(x, 6)) == line),
            "the line is kept"
        );
        // Without a threshold the thin line is outvoted too.
        let all = despeckle(&img, &Despeckle::default());
        assert_eq!(unpack(all.at(4, 6)), GROUND);
    }

    #[test]
    fn by_lightness_only_colors_already_there_come_out() {
        let img = picture(|x, y| {
            let v = ((x * 7 + y * 13) % 5) as u8;
            [v * 50, 255 - v * 40, v * 20, 255]
        });
        let had: std::collections::HashSet<u32> = img.pixels().collect();
        let d = Despeckle {
            how: Median::Lightness,
            radius: 2,
            ..Despeckle::default()
        };
        assert!(despeckle(&img, &d).pixels().all(|v| had.contains(&v)));
    }
}
