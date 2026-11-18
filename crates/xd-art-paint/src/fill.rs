//! The bucket: flood fill, contiguous or over the whole canvas.
//!
//! The area is found with a scanline fill: from the clicked pixel, take the whole run of
//! matching pixels on its row, then look for new runs on the rows above and below. Each
//! pixel is visited once, and the stack holds runs rather than pixels.

use xd_art_doc::color::{self, Rgba};
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::compose;
use crate::stroke::{Options, Stroke};

/// What the fill looks at to decide where to spread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Source {
    /// The layer being filled.
    #[default]
    Layer,
    /// Everything visible in the frame.
    Composite,
}

/// Where a fill spreads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Area {
    /// Largest difference per channel still counted as the same color, 0 for exact.
    pub tolerance: u8,
    /// Only pixels connected to the clicked one (up, down, left, right), or every
    /// matching pixel.
    pub contiguous: bool,
    /// What is compared.
    pub source: Source,
    /// Cells of this width and height from the sprite's corner: the fill stays inside
    /// the cell it starts in, as if the grid lines were walls.
    pub cell: Option<(u32, u32)>,
}

impl Area {
    /// Whether `a` and `b` are in the same grid cell (always, without a grid).
    #[must_use]
    pub fn same_cell(&self, a: (i32, i32), b: (i32, i32)) -> bool {
        self.cell.is_none_or(|(w, h)| {
            let (w, h) = (w.max(1) as i32, h.max(1) as i32);
            a.0.div_euclid(w) == b.0.div_euclid(w) && a.1.div_euclid(h) == b.1.div_euclid(h)
        })
    }
}

/// What `(x, y)` looks like to the fill: an index or value compared exactly at
/// tolerance 0 on the layer, and a color otherwise.
struct Probe {
    w: u32,
    h: u32,
    rgba: Vec<Rgba>,
    raw: Option<Vec<u32>>,
}

impl Probe {
    fn new(s: &Sprite, layer: LayerId, frame: usize, area: Area) -> Self {
        let (w, h) = s.size();
        match area.source {
            Source::Composite => {
                let img = compose::frame_image(s, frame);
                Self {
                    w,
                    h,
                    rgba: img.pixels().map(color::unpack).collect(),
                    raw: None,
                }
            }
            Source::Layer => {
                let clear = s.clear();
                let raw: Vec<u32> = (0..h as i32)
                    .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                    .map(|(x, y)| {
                        s.cel(layer, frame)
                            .zip(s.cel_image(layer, frame))
                            .and_then(|(c, img)| img.get(x - c.x, y - c.y))
                            .unwrap_or(clear)
                    })
                    .collect();
                Self {
                    w,
                    h,
                    rgba: raw.iter().map(|&v| s.rgba(v)).collect(),
                    raw: (area.tolerance == 0).then_some(raw),
                }
            }
        }
    }

    fn index(&self, x: i32, y: i32) -> usize {
        y as usize * self.w as usize + x as usize
    }

    fn same(&self, a: usize, b: usize, tolerance: u8) -> bool {
        if let Some(raw) = &self.raw {
            return raw[a] == raw[b];
        }
        let (p, q) = (self.rgba[a], self.rgba[b]);
        // Fully transparent pixels match whatever color they hide.
        if p[3] == 0 && q[3] == 0 {
            return true;
        }
        (0..4).all(|i| p[i].abs_diff(q[i]) <= tolerance)
    }
}

/// The pixels a click at `(x, y)` fills, inside the canvas and the selection.
#[must_use]
pub fn region(
    s: &Sprite,
    layer: LayerId,
    frame: usize,
    at: (i32, i32),
    area: Area,
) -> Vec<(i32, i32)> {
    region_in(s, layer, frame, at, area, s.selection())
}

/// Like [`region`], limited by `sel` instead of the sprite's selection.
#[must_use]
pub fn region_in(
    s: &Sprite,
    layer: LayerId,
    frame: usize,
    at: (i32, i32),
    area: Area,
    sel: Option<&xd_art_doc::selection::Mask>,
) -> Vec<(i32, i32)> {
    let probe = Probe::new(s, layer, frame, area);
    let (w, h) = (probe.w as i32, probe.h as i32);
    if !Rect::new(0, 0, probe.w, probe.h).contains(at.0, at.1) {
        return Vec::new();
    }
    let seed = probe.index(at.0, at.1);
    let ok = |x: i32, y: i32| {
        sel.is_none_or(|m| m.contains(x, y))
            && area.same_cell(at, (x, y))
            && probe.same(seed, probe.index(x, y), area.tolerance)
    };
    if !area.contiguous {
        return (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| ok(x, y))
            .collect();
    }
    if !ok(at.0, at.1) {
        return Vec::new();
    }
    let mut seen = vec![false; probe.rgba.len()];
    let mut out = Vec::new();
    let mut stack = vec![at];
    while let Some((x, y)) = stack.pop() {
        if seen[probe.index(x, y)] {
            continue;
        }
        let mut left = x;
        while left > 0 && !seen[probe.index(left - 1, y)] && ok(left - 1, y) {
            left -= 1;
        }
        let mut right = x;
        while right + 1 < w && !seen[probe.index(right + 1, y)] && ok(right + 1, y) {
            right += 1;
        }
        for px in left..=right {
            seen[probe.index(px, y)] = true;
            out.push((px, y));
        }
        for ny in [y - 1, y + 1] {
            if ny < 0 || ny >= h {
                continue;
            }
            let mut px = left;
            while px <= right {
                if !seen[probe.index(px, ny)] && ok(px, ny) {
                    stack.push((px, ny));
                    // Skip the rest of this run; the push covers it.
                    while px <= right && ok(px, ny) {
                        px += 1;
                    }
                }
                px += 1;
            }
        }
    }
    out
}

/// Fills from `(x, y)` on `layer` in `frame` as one undo step, with the color and ink of
/// `opts` (a pattern ink fills with a dither pattern). Returns the area changed.
///
/// # Errors
///
/// The layer cannot be drawn on, or there is no such frame.
pub fn fill(
    s: &mut Sprite,
    layer: LayerId,
    frame: usize,
    at: (i32, i32),
    area: Area,
    opts: &Options,
) -> Result<Rect> {
    let px = region(s, layer, frame, at, area);
    let mut st = Stroke::begin(s, layer, frame, opts, "fill")?;
    st.pixels(s, &px);
    Ok(st.end(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ink::Ink;
    use crate::stroke::tests::{blank, pencil, text};
    use xd_art_core::settings::DitherMode;

    /// A 6x4 sprite with a wall of 1s splitting it.
    fn walled() -> (Sprite, LayerId) {
        let (mut s, l) = blank(6, 4);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(1), "wall").unwrap();
        st.line(&mut s, (3, 0), (3, 3));
        st.line(&mut s, (3, 2), (1, 2));
        st.end(&mut s);
        (s, l)
    }

    /// The scanline search against the plain one, a pixel at a time, on random
    /// pictures of three values: the same pixels, each once.
    #[test]
    fn scanline_matches_a_plain_flood() {
        let mut seed = 0x9e37_79b9_u32;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for _ in 0..300 {
            let (w, h) = (1 + next() % 13, 1 + next() % 9);
            let (mut s, l) = blank(w, h);
            s.begin("noise");
            let id = s.ensure_cel(l, 0, Rect::new(0, 0, w, h)).unwrap();
            let img = s.edit(id, Rect::new(0, 0, w, h)).unwrap();
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    img.set(x, y, next() % 3);
                }
            }
            s.commit();
            let at = ((next() % w) as i32, (next() % h) as i32);
            let area = Area {
                contiguous: true,
                ..Area::default()
            };
            let mut got = region_in(&s, l, 0, at, area, None);
            let n = got.len();
            got.sort_unstable();
            got.dedup();
            assert_eq!(got.len(), n, "a pixel came out twice");
            // Plain flood: one pixel at a time, four neighbours.
            let img = s.cel_image(l, 0).unwrap();
            let v = img.get(at.0, at.1);
            let mut seen = vec![false; (w * h) as usize];
            let mut stack = vec![at];
            let mut want = Vec::new();
            while let Some((x, y)) = stack.pop() {
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let i = (y as u32 * w + x as u32) as usize;
                if seen[i] || img.get(x, y) != v {
                    continue;
                }
                seen[i] = true;
                want.push((x, y));
                stack.extend([(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]);
            }
            want.sort_unstable();
            assert_eq!(got, want, "{w}x{h} from {at:?}");
        }
    }

    #[test]
    fn fills_stay_inside_their_grid_cell() {
        let (mut s, l) = blank(6, 4);
        let area = Area {
            contiguous: true,
            cell: Some((3, 2)),
            ..Area::default()
        };
        fill(&mut s, l, 0, (4, 3), area, &pencil(2)).unwrap();
        assert_eq!(text(&s, l), ["......", "......", "...222", "...222"]);
        // Over the whole canvas, the cell still limits it.
        let global = Area {
            contiguous: false,
            ..area
        };
        fill(&mut s, l, 0, (0, 0), global, &pencil(3)).unwrap();
        assert_eq!(text(&s, l), ["333...", "333...", "...222", "...222"]);
        assert!(
            area.same_cell((-1, 0), (-3, 1)),
            "cells continue past the corner"
        );
        assert!(!area.same_cell((-1, 0), (0, 0)));
    }

    #[test]
    fn contiguous_fill_stops_at_walls() {
        let (mut s, l) = walled();
        let area = Area {
            contiguous: true,
            ..Area::default()
        };
        fill(&mut s, l, 0, (0, 0), area, &pencil(2)).unwrap();
        assert_eq!(text(&s, l), ["2221..", "2221..", "2111..", "2221.."]);
        assert_eq!(s.history().done().last(), Some("fill"));
    }

    #[test]
    fn global_fill_takes_every_match() {
        let (mut s, l) = walled();
        let area = Area::default();
        fill(&mut s, l, 0, (3, 0), area, &pencil(5)).unwrap();
        assert_eq!(text(&s, l), ["...5..", "...5..", ".555..", "...5.."]);
    }

    #[test]
    fn fill_respects_the_selection_and_draws_patterns() {
        let (mut s, l) = blank(4, 2);
        let m = xd_art_doc::selection::Mask::rect(4, 2, Rect::new(0, 0, 3, 2));
        s.select(&m, xd_art_doc::selection::Op::Replace).unwrap();
        let opts = Options {
            color: 3,
            ink: Ink::Pattern {
                matrix: DitherMode::Bayer2,
                density: 128,
                other: None,
            },
            ..Options::default()
        };
        let area = Area {
            contiguous: true,
            ..Area::default()
        };
        fill(&mut s, l, 0, (0, 0), area, &opts).unwrap();
        assert_eq!(text(&s, l), ["3.3.", ".3.."]);
    }

    #[test]
    fn tolerance_and_composite_source() {
        let mut s = Sprite::new(4, 1, xd_art_doc::color::ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let shades = [
            [100, 100, 100, 255],
            [104, 100, 100, 255],
            [120, 100, 100, 255],
            [100, 100, 100, 255],
        ];
        for (x, c) in shades.iter().enumerate() {
            let mut st = Stroke::begin(&mut s, l, 0, &pencil(color::pack(*c)), "x").unwrap();
            st.to(&mut s, (x as i32, 0));
            st.end(&mut s);
        }
        let area = Area {
            tolerance: 5,
            contiguous: true,
            source: Source::Composite,
            cell: None,
        };
        assert_eq!(region(&s, l, 0, (0, 0), area), [(0, 0), (1, 0)]);
        let exact = Area {
            tolerance: 0,
            contiguous: false,
            source: Source::Layer,
            cell: None,
        };
        assert_eq!(region(&s, l, 0, (0, 0), exact), [(0, 0), (3, 0)]);
    }
}
