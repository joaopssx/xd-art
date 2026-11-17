//! Cutting a sheet image into frames along a grid, and guessing that grid.
//!
//! Cells are `cell` pixels, `spacing` apart, `margin` from the image's edges, read left
//! to right and top to bottom. A cell cut off by the right or bottom edge is a partial
//! cell: left out, or with `partial` kept and filled with transparency to full size.
//!
//! [`detect`] guesses the grid of an image whose frames do not touch each other: it
//! tries each margin and spacing up to [`MAX_GAP`] and each cell size (at least
//! [`MIN_CELL`]) that divides what is left, keeps those whose edges cut through no
//! drawing and whose spacing is empty, and picks the one with the most cells holding a
//! drawing, then the fewest cells, then the least spacing and margin, then the smallest
//! cell. A sheet drawn with spacing can come
//! back as a grid without spacing whose cells take the gaps in; the frames are the same
//! drawings with a little more room. It is a guess to start from; the dialog shows the
//! grid over the image so it can be corrected.

use xd_art_doc::color::{self, ColorMode};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::sprite::Sprite;

use crate::container::Limits;
use crate::{Error, Result};

/// Largest margin and spacing [`detect`] tries.
pub const MAX_GAP: u32 = 8;

/// Smallest cell side [`detect`] proposes.
pub const MIN_CELL: u32 = 4;

/// How a sheet is cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// Cell width and height.
    pub cell: (u32, u32),
    /// Pixels between cells.
    pub spacing: u32,
    /// Pixels from the image's edges to the first cells.
    pub margin: u32,
    /// Keep cells cut off by the right or bottom edge.
    pub partial: bool,
    /// Leave out every empty cell, not only the ones at the end.
    pub skip_empty: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            cell: (16, 16),
            spacing: 0,
            margin: 0,
            partial: false,
            skip_empty: false,
        }
    }
}

/// The cells of `g` in an image of `size`, in reading order, clipped to the image.
#[must_use]
pub fn cells(size: (u32, u32), g: &Grid) -> Vec<Rect> {
    let (cw, ch) = (g.cell.0.max(1), g.cell.1.max(1));
    let starts = |len: u32, c: u32| -> Vec<u32> {
        let mut v = Vec::new();
        let mut at = g.margin;
        while at < len.saturating_sub(g.margin) {
            let whole = at + c <= len.saturating_sub(g.margin);
            if whole || g.partial {
                v.push(at);
            }
            if !whole {
                break;
            }
            at += c + g.spacing;
        }
        v
    };
    let (xs, ys) = (starts(size.0, cw), starts(size.1, ch));
    let mut out = Vec::with_capacity(xs.len() * ys.len());
    for &y in &ys {
        for &x in &xs {
            out.push(Rect::new(
                x as i32,
                y as i32,
                cw.min(size.0 - x),
                ch.min(size.1 - y),
            ));
        }
    }
    out
}

/// A sprite with one frame per cell of `img` (RGBA). Empty cells at the end are always
/// dropped; with `skip_empty`, every empty cell is.
///
/// # Errors
///
/// A cell size of zero, no cell in the image, or larger than `limits`.
pub fn import(img: &Image, g: &Grid, limits: &Limits) -> Result<Sprite> {
    let (cw, ch) = g.cell;
    if cw == 0 || ch == 0 {
        return Err(Error::Format("cell size of zero".into()));
    }
    let rects = cells((img.width(), img.height()), g);
    if rects.is_empty() {
        return Err(Error::Format("no whole cell in the sheet".into()));
    }
    if rects.len() > limits.chunks {
        return Err(Error::TooLarge);
    }
    let clear = color::pack([0; 4]);
    let mut frames: Vec<Image> = Vec::with_capacity(rects.len());
    for r in rects {
        let part = img.crop(r)?;
        let full = if (r.w, r.h) == (cw, ch) {
            part
        } else {
            let mut f = Image::new(cw, ch, ColorMode::Rgba)?;
            f.blit(&part, 0, 0);
            f
        };
        frames.push(full);
    }
    if g.skip_empty {
        frames.retain(|f| f.content(clear).is_some());
        if frames.is_empty() {
            frames.push(Image::new(cw, ch, ColorMode::Rgba)?);
        }
    }
    while frames.len() > 1 && frames.last().is_some_and(|c| c.content(clear).is_none()) {
        frames.pop();
    }
    let mut s = Sprite::bare(cw, ch, ColorMode::Rgba, limits.side)?;
    s.begin("open");
    let result = (|| {
        let l = s.add_layer("Layer 1", None, 0)?;
        for (i, f) in frames.into_iter().enumerate() {
            if i > 0 {
                s.add_frame(i);
            }
            if f.content(clear).is_some() {
                s.put_cel(l, i, f, (0, 0), 255)?;
            }
        }
        Ok::<(), Error>(())
    })();
    s.commit();
    s.clear_history();
    result.map(|()| s)
}

/// For each column (or row, with `rows`), whether any pixel in it is drawn.
fn drawn(img: &Image, rows: bool) -> Vec<bool> {
    let (w, h) = (img.width(), img.height());
    let (n, m) = if rows { (h, w) } else { (w, h) };
    (0..n)
        .map(|i| {
            (0..m).any(|j| {
                let v = if rows { img.at(j, i) } else { img.at(i, j) };
                color::unpack(v)[3] != 0
            })
        })
        .collect()
}

/// Whether some row (or column) has drawn pixels on both sides of line `x`.
fn cuts(img: &Image, x: u32, rows: bool) -> bool {
    let (w, h) = (img.width(), img.height());
    let along = if rows { w } else { h };
    (0..along).any(|j| {
        let (a, b) = if rows {
            (img.at(j, x - 1), img.at(j, x))
        } else {
            (img.at(x - 1, j), img.at(x, j))
        };
        color::unpack(a)[3] != 0 && color::unpack(b)[3] != 0
    })
}

/// How [`axis`] ranks a grid; smaller is better.
type Key = (std::cmp::Reverse<u32>, u32, u32, u32);

/// The best (cell, spacing, margin) along one axis.
fn axis(img: &Image, rows: bool) -> Option<(u32, u32, u32)> {
    let len = if rows { img.height() } else { img.width() };
    let used = drawn(img, rows);
    // Best so far, with its key: most cells with a drawing, fewest cells, least
    // spacing and margin, smallest cell.
    let mut best: Option<(Key, (u32, u32, u32))> = None;
    for margin in 0..=MAX_GAP.min(len / 4) {
        if used[..margin as usize].iter().any(|&u| u)
            || used[(len - margin) as usize..].iter().any(|&u| u)
        {
            continue;
        }
        let inner = len - 2 * margin;
        for spacing in 0..=MAX_GAP {
            for cell in MIN_CELL..=inner {
                if (inner + spacing) % (cell + spacing) != 0 {
                    continue;
                }
                let n = (inner + spacing) / (cell + spacing);
                let ok = (1..n).all(|k| {
                    let end = margin + k * (cell + spacing) - spacing;
                    let gap_empty = (end..end + spacing).all(|x| !used[x as usize]);
                    gap_empty && (spacing > 0 || !cuts(img, end, rows))
                });
                // Only grids with more than one cell say anything.
                if ok && n > 1 {
                    let full = (0..n)
                        .filter(|k| {
                            let at = margin + k * (cell + spacing);
                            (at..at + cell).any(|x| used[x as usize])
                        })
                        .count() as u32;
                    let key = (std::cmp::Reverse(full), n, spacing + margin, cell);
                    if best.is_none_or(|(k, _)| key < k) {
                        best = Some((key, (cell, spacing, margin)));
                    }
                    break;
                }
            }
        }
    }
    best.map(|(_, b)| b)
}

/// A guess at the grid of `img`; `None` when nothing fits, such as a single drawing.
/// When the two axes disagree on spacing or margin, the one with more cells wins and
/// the other axis is taken as one row or column.
#[must_use]
pub fn detect(img: &Image) -> Option<Grid> {
    let x = axis(img, false);
    let y = axis(img, true);
    let (w, h) = (img.width(), img.height());
    let (cw, ch, spacing, margin) = match (x, y) {
        (Some(a), Some(b)) if (a.1, a.2) == (b.1, b.2) => (a.0, b.0, a.1, a.2),
        (Some(a), Some(b)) => {
            if (w - 2 * a.2) / a.0 >= (h - 2 * b.2) / b.0 {
                (a.0, h - 2 * a.2, a.1, a.2)
            } else {
                (w - 2 * b.2, b.0, b.1, b.2)
            }
        }
        (Some(a), None) => (a.0, h.saturating_sub(2 * a.2), a.1, a.2),
        (None, Some(b)) => (w.saturating_sub(2 * b.2), b.0, b.1, b.2),
        (None, None) => return None,
    };
    Some(Grid {
        cell: (cw.max(1), ch.max(1)),
        spacing,
        margin,
        ..Grid::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cols` x `rows` cells of `cell`, with a `dot` sized square drawn in each at
    /// (3, 3), `spacing` and `margin` around.
    fn sheet(cols: u32, rows: u32, cell: u32, dot: u32, spacing: u32, margin: u32) -> Image {
        let w = 2 * margin + cols * cell + (cols - 1) * spacing;
        let h = 2 * margin + rows * cell + (rows - 1) * spacing;
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        for r in 0..rows {
            for c in 0..cols {
                let x = margin + c * (cell + spacing) + 3;
                let y = margin + r * (cell + spacing) + 3;
                for dy in 0..dot {
                    for dx in 0..dot {
                        img.put(x + dx, y + dy, color::pack([200, (c * 40) as u8, 0, 255]));
                    }
                }
            }
        }
        img
    }

    #[test]
    fn detects_plain_and_spaced_grids() {
        let g = detect(&sheet(3, 2, 16, 10, 0, 0)).unwrap();
        assert_eq!((g.cell, g.spacing, g.margin), ((16, 16), 0, 0));
        // Drawn with spacing 2 and margin 1, the guess is cells of 18 without spacing:
        // each takes in the gap after it, and every drawing sits 4 pixels in, as before.
        let spaced = sheet(3, 2, 16, 10, 2, 1);
        let g = detect(&spaced).unwrap();
        assert_eq!((g.cell, g.spacing, g.margin), ((18, 18), 0, 0));
        assert_eq!(
            import(&spaced, &g, &Limits::default())
                .unwrap()
                .frame_count(),
            6
        );
        // One row: the height is the whole image.
        let g = detect(&sheet(4, 1, 12, 6, 0, 0)).unwrap();
        assert_eq!(g.cell, (12, 12));
        // A single drawing has no grid.
        assert!(detect(&sheet(1, 1, 16, 10, 0, 0)).is_none());
    }

    #[test]
    fn partial_cells_and_empty_ones() {
        // 40 wide with 16 cells: two whole, one of 8 at the edge.
        let mut img = sheet(2, 1, 16, 4, 0, 0);
        let mut wide = Image::new(40, 16, ColorMode::Rgba).unwrap();
        wide.blit(&img, 0, 0);
        wide.put(35, 2, color::pack([1, 2, 3, 255]));
        let g = Grid::default();
        assert_eq!(cells((40, 16), &g).len(), 2);
        let with = Grid { partial: true, ..g };
        let r = cells((40, 16), &with);
        assert_eq!(r.len(), 3);
        assert_eq!((r[2].w, r[2].h), (8, 16));
        let s = import(&wide, &with, &Limits::default()).unwrap();
        assert_eq!((s.frame_count(), s.size()), (3, (16, 16)));
        let last = xd_art_paint::compose::frame_image(&s, 2);
        assert_eq!(color::unpack(last.at(3, 2)), [1, 2, 3, 255]);
        assert_eq!(color::unpack(last.at(12, 2))[3], 0, "padding is clear");
        // An empty cell in the middle stays unless skipped.
        img = sheet(3, 1, 16, 4, 0, 0);
        for y in 0..16 {
            for x in 16..32 {
                img.put(x, y, 0);
            }
        }
        assert_eq!(
            import(&img, &g, &Limits::default()).unwrap().frame_count(),
            3
        );
        let skip = Grid {
            skip_empty: true,
            ..g
        };
        assert_eq!(
            import(&img, &skip, &Limits::default())
                .unwrap()
                .frame_count(),
            2
        );
        assert!(import(&img, &Grid { cell: (0, 4), ..g }, &Limits::default()).is_err());
        assert!(
            import(
                &img,
                &Grid {
                    cell: (64, 64),
                    ..g
                },
                &Limits::default()
            )
            .is_err()
        );
    }
}
