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
//!
//! The channel median keeps a histogram of each channel for the window and slides it
//! along the row: one column comes in, one goes out, and the median moves
//! from where it was instead of being sorted again. Rows are split into bands, one per
//! thread; every pixel depends only on the input, so the result is the same with any
//! number of threads.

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

/// One channel's histogram over the window, with the median found by moving from
/// the last one.
struct Window {
    count: [u16; 256],
    /// The current median.
    med: usize,
    /// How many values in the window are below `med`.
    below: usize,
}

impl Window {
    fn new() -> Self {
        Self {
            count: [0; 256],
            med: 0,
            below: 0,
        }
    }

    fn add(&mut self, v: u8) {
        self.count[usize::from(v)] += 1;
        if usize::from(v) < self.med {
            self.below += 1;
        }
    }

    fn remove(&mut self, v: u8) {
        self.count[usize::from(v)] -= 1;
        if usize::from(v) < self.med {
            self.below -= 1;
        }
    }

    /// The value at position `mid` once sorted.
    fn median(&mut self, mid: usize) -> u8 {
        while self.below > mid {
            self.med -= 1;
            self.below -= usize::from(self.count[self.med]);
        }
        while self.below + usize::from(self.count[self.med]) <= mid {
            self.below += usize::from(self.count[self.med]);
            self.med += 1;
        }
        self.med as u8
    }
}

/// The channel medians of `rows`, by sliding histograms.
fn sliding_rows(px: &[Rgba], (w, h): (i32, i32), r: i32, rows: std::ops::Range<i32>) -> Vec<Rgba> {
    let mid = (((2 * r + 1) * (2 * r + 1)) / 2) as usize;
    let at = |x: i32, y: i32| px[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
    let mut out = Vec::with_capacity(rows.len() * w as usize);
    for y in rows {
        let mut win: [Window; 4] = std::array::from_fn(|_| Window::new());
        for i in -r..=r {
            for j in -r..=r {
                let p = at(i, y + j);
                for (c, wn) in win.iter_mut().enumerate() {
                    wn.add(p[c]);
                }
            }
        }
        for x in 0..w {
            if x > 0 {
                for j in -r..=r {
                    let (gone, new) = (at(x - r - 1, y + j), at(x + r, y + j));
                    for (c, wn) in win.iter_mut().enumerate() {
                        wn.remove(gone[c]);
                        wn.add(new[c]);
                    }
                }
            }
            out.push([0, 1, 2, 3].map(|c| win[c].median(mid)));
        }
    }
    out
}

/// The medians of `rows`, sorting one window at a time.
fn sorted_rows(
    px: &[Rgba],
    (w, h): (i32, i32),
    r: i32,
    how: Median,
    rows: std::ops::Range<i32>,
) -> Vec<Rgba> {
    let mut n = Vec::with_capacity(((2 * r + 1) * (2 * r + 1)) as usize);
    let mut out = Vec::with_capacity(rows.len() * w as usize);
    for y in rows {
        for x in 0..w {
            around(px, (w, h), (x, y), r, &mut n);
            out.push(median_of(&mut n, how));
        }
    }
    out
}

/// `img` despeckled, on as many threads as the machine has.
#[must_use]
pub fn despeckle(img: &Image, d: &Despeckle) -> Image {
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    despeckle_on(img, d, threads)
}

/// `img` despeckled with its rows split into `threads` bands, each on its own thread.
/// The result does not depend on `threads`.
#[must_use]
pub fn despeckle_on(img: &Image, d: &Despeckle, threads: usize) -> Image {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let px: Vec<Rgba> = img.pixels().map(unpack).collect();
    let r = i32::from(d.radius.clamp(1, 7));
    let band = img
        .height()
        .div_ceil(threads.clamp(1, h.max(1) as usize) as u32)
        .max(1) as i32;
    let medians: Vec<Rgba> = std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..h)
            .step_by(band as usize)
            .map(|y0| {
                let rows = y0..(y0 + band).min(h);
                let px = &px;
                scope.spawn(move || {
                    if d.how == Median::Channels {
                        sliding_rows(px, (w, h), r, rows)
                    } else {
                        sorted_rows(px, (w, h), r, d.how, rows)
                    }
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    let mut out = img.clone();
    for (i, (&m, &old)) in medians.iter().zip(&px).enumerate() {
        if m != old && differs(m, old) > d.threshold {
            out.put(i as u32 % w as u32, i as u32 / w as u32, pack(m));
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

    fn noise(w: u32, h: u32) -> Image {
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        let mut seed = 0x2545_f491_u32;
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                img.set(x, y, seed);
            }
        }
        img
    }

    #[test]
    fn the_sliding_histogram_matches_sorting_on_any_number_of_threads() {
        let img = noise(23, 17);
        let (w, h) = (23, 17);
        let px: Vec<Rgba> = img.pixels().map(unpack).collect();
        for r in [1, 3, 5, 7] {
            assert_eq!(
                sliding_rows(&px, (w, h), r, 0..h),
                sorted_rows(&px, (w, h), r, Median::Channels, 0..h),
                "radius {r}"
            );
            let d = Despeckle {
                radius: r as u8,
                ..Despeckle::default()
            };
            let one = despeckle_on(&img, &d, 1);
            for threads in [2, 3, 8, 64] {
                assert_eq!(
                    despeckle_on(&img, &d, threads).bytes(),
                    one.bytes(),
                    "{r} {threads}"
                );
            }
        }
        let tiny = noise(1, 1);
        assert_eq!(
            despeckle_on(&tiny, &Despeckle::default(), 4).bytes(),
            tiny.bytes()
        );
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

    /// Prints how long each way takes on a 512 by 512 picture of noise, best of five.
    /// `cargo test --release -p xd-art-paint median::tests::timing -- --ignored --nocapture`
    #[test]
    #[ignore = "a timing, not a check"]
    fn timing() {
        let img = noise(512, 512);
        let px: Vec<Rgba> = img.pixels().map(unpack).collect();
        for r in [1, 2, 3, 5, 7] {
            let mut best = [f64::MAX; 3];
            for _ in 0..5 {
                let t = std::time::Instant::now();
                let _ = sorted_rows(&px, (512, 512), r, Median::Channels, 0..512);
                best[0] = best[0].min(t.elapsed().as_secs_f64() * 1000.0);
                let t = std::time::Instant::now();
                let _ = sliding_rows(&px, (512, 512), r, 0..512);
                best[1] = best[1].min(t.elapsed().as_secs_f64() * 1000.0);
                let d = Despeckle {
                    radius: r as u8,
                    ..Despeckle::default()
                };
                let t = std::time::Instant::now();
                let _ = despeckle(&img, &d);
                best[2] = best[2].min(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!(
                "radius {r}: sorting {:.1} ms, sliding {:.1} ms, sliding on every thread {:.1} ms",
                best[0], best[1], best[2]
            );
        }
    }
}
