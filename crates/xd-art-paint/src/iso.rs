//! Isometric pixel art: boxes on the 2:1 grid and quarter turns of isometric tiles.
//!
//! The grid's two ground axes go two pixels across for one down: `u` toward the lower
//! right, `v` toward the lower left. A point `(u, v)` of the ground, measured from a
//! corner, is the pixel `(2u - 2v, u + v)` from it; height goes straight up.
//!
//! A box stands on a ground rectangle `w` along `u` by `d` along `v` and rises `h`
//! pixels. Seen from above, three faces show: the top, the face along the front left
//! edge and the face along the front right edge, drawn in three colors (usually light,
//! middle and dark) with an optional outline.

use xd_art_doc::color::{ColorMode, unpack};
use xd_art_doc::image::Image;

use crate::Result;

/// A box on the isometric grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IsoBox {
    /// The top face's back corner, in pixels.
    pub at: (i32, i32),
    /// Length along `u` (toward the lower right), in grid steps.
    pub w: u32,
    /// Length along `v` (toward the lower left), in grid steps.
    pub d: u32,
    /// Height in pixels.
    pub h: u32,
}

/// Which face of a box a pixel belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Face {
    /// The top.
    Top,
    /// The face along the front left edge.
    Left,
    /// The face along the front right edge.
    Right,
}

impl IsoBox {
    /// The box dragged on the ground from `from` to `to` (pixels), `h` pixels high:
    /// the drag's two ends are opposite corners of the ground rectangle.
    #[must_use]
    pub fn from_drag(from: (i32, i32), to: (i32, i32), h: u32) -> Self {
        let (dx, dy) = ((to.0 - from.0) as f32, (to.1 - from.1) as f32);
        // Ground steps along each axis between the two ends.
        let u = f32::midpoint(dx / 2.0, dy);
        let v = (dy - dx / 2.0) / 2.0;
        let (u0, v0) = (u.min(0.0).round() as i32, v.min(0.0).round() as i32);
        Self {
            at: (from.0 + 2 * u0 - 2 * v0, from.1 + u0 + v0),
            w: u.abs().round() as u32,
            d: v.abs().round() as u32,
            h,
        }
    }

    /// The face the pixel `p` shows, if it is on the box. The top covers its ground
    /// rectangle `h` pixels up from where the ground faces stand.
    #[must_use]
    pub fn face(&self, p: (i32, i32)) -> Option<Face> {
        let (w, d, h) = (self.w as f32, self.d as f32, self.h as f32);
        // Pixel centers, relative to the top's back corner.
        let x = (p.0 - self.at.0) as f32 + 0.5;
        let y = (p.1 - self.at.1) as f32 + 0.5;
        let inside = |a: f32, top: f32| a >= -0.25 && a <= top + 0.25;
        let (u, v) = (f32::midpoint(x / 2.0, y), (y - x / 2.0) / 2.0);
        if inside(u, w) && inside(v, d) {
            return Some(Face::Top);
        }
        // The left face hangs from the front left edge (v = d), u from 0 to w.
        let u = f32::midpoint(x, 2.0 * d);
        let z = y - u - d;
        if inside(u, w) && z > 0.0 && z <= h {
            return Some(Face::Left);
        }
        // The right face hangs from the front right edge (u = w), v from 0 to d.
        let v = (2.0 * w - x) / 2.0;
        let z = y - w - v;
        if inside(v, d) && z > 0.0 && z <= h {
            return Some(Face::Right);
        }
        None
    }

    /// The pixels the box covers: `(x, y)` from `at - (2d, 0)` to `at + (2w, w + d + h)`.
    #[must_use]
    pub fn bounds(&self) -> (i32, i32, i32, i32) {
        let (w, d, h) = (self.w as i32, self.d as i32, self.h as i32);
        (
            self.at.0 - 2 * d - 1,
            self.at.1 - 1,
            self.at.0 + 2 * w + 1,
            self.at.1 + w + d + h + 1,
        )
    }

    /// Every pixel of the box with its face.
    #[must_use]
    pub fn pixels(&self) -> Vec<((i32, i32), Face)> {
        let (x0, y0, x1, y1) = self.bounds();
        (y0..=y1)
            .flat_map(|y| (x0..=x1).map(move |x| (x, y)))
            .filter_map(|p| self.face(p).map(|f| (p, f)))
            .collect()
    }
}

/// Drawing a box with the mouse: press and drag the ground, release, move up or down
/// for the height, and click to place it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gesture {
    /// Nothing yet.
    #[default]
    Idle,
    /// Dragging the ground from the first point to the second.
    Base((i32, i32), (i32, i32)),
    /// The ground is set; the pointer's height above the release point is the box's.
    Height((i32, i32), (i32, i32), u32),
}

impl Gesture {
    /// A press at `p`: starts the ground, or places the box when the height is being
    /// set, which it returns.
    pub fn press(&mut self, p: (i32, i32)) -> Option<IsoBox> {
        if let Self::Height(a, b, h) = *self {
            *self = Self::Idle;
            return Some(IsoBox::from_drag(a, b, h));
        }
        *self = Self::Base(p, p);
        None
    }

    /// The pointer moved to `p` (with or without a button).
    pub fn moved(&mut self, p: (i32, i32)) {
        match self {
            Self::Base(_, b) => *b = p,
            Self::Height(_, b, h) => *h = (b.1 - p.1).max(0) as u32,
            Self::Idle => {}
        }
    }

    /// The button came up at `p`: the ground is set and the height follows next.
    pub fn released(&mut self, p: (i32, i32)) {
        if let Self::Base(a, _) = *self {
            *self = Self::Height(a, p, 0);
        }
    }

    /// The box as it would be placed now.
    #[must_use]
    pub fn preview(&self) -> Option<IsoBox> {
        match *self {
            Self::Base(a, b) => Some(IsoBox::from_drag(a, b, 0)),
            Self::Height(a, b, h) => Some(IsoBox::from_drag(a, b, h)),
            Self::Idle => None,
        }
    }
}

/// Whether `p` is on the edge of its face: a neighbour across or down is on another
/// face or off the box.
fn on_edge(b: &IsoBox, p: (i32, i32), f: Face) -> bool {
    [(1, 0), (-1, 0), (0, 1), (0, -1)]
        .iter()
        .any(|&(dx, dy)| b.face((p.0 + dx, p.1 + dy)) != Some(f))
}

/// The box's pixels with their values: the face colors `[top, left, right]`, and the
/// face edges in `outline` when given.
#[must_use]
pub fn shade(b: &IsoBox, colors: [u32; 3], outline: Option<u32>) -> Vec<((i32, i32), u32)> {
    b.pixels()
        .into_iter()
        .map(|(p, f)| {
            let face = match f {
                Face::Top => colors[0],
                Face::Left => colors[1],
                Face::Right => colors[2],
            };
            (p, outline.filter(|_| on_edge(b, p, f)).unwrap_or(face))
        })
        .collect()
}

/// An isometric tile (a diamond twice as wide as high, filling `img`) turned a quarter
/// clockwise as seen from above: the top corner goes to the right, the right to the
/// bottom. Each output pixel takes the source pixel its ground position came from;
/// diamonds of pixels do not map one to one onto themselves, so this resamples and four
/// turns do not give the tile back exactly.
///
/// # Errors
///
/// The image is not twice as wide as high.
pub fn turn_tile(img: &Image) -> Result<Image> {
    let (w, h) = (img.width(), img.height());
    if w != 2 * h || h == 0 {
        return Err(crate::Error::Doc(xd_art_doc::Error::Invalid(
            "an isometric tile is twice as wide as high",
        )));
    }
    let n = h as f32;
    let mut out = Image::new(w, h, img.mode())?;
    out.fill(if img.mode() == ColorMode::Rgba {
        0
    } else {
        img.at(0, 0)
    });
    for y in 0..h {
        for x in (0..w).filter(|&x| in_diamond(x, y, w, h)) {
            // The ground position of this pixel's center, from the top corner.
            let (px, py) = (x as f32 + 0.5 - n, y as f32 + 0.5);
            let (u, v) = (f32::midpoint(px / 2.0, py), (py - px / 2.0) / 2.0);
            // Turned back: (u, v) came from (v, n/2 ... ) on a ground of n/2 steps.
            let half = n / 2.0;
            let (su, sv) = (v, half - u);
            let (sx, sy) = (2.0 * su - 2.0 * sv + n, su + sv);
            let (ix, iy) = (sx.floor() as i32, sy.floor() as i32);
            if let Some(val) = img.get(ix, iy) {
                out.set(x as i32, y as i32, val);
            }
        }
    }
    Ok(out)
}

/// Whether pixel `(x, y)` of a `w` by `h` tile lies inside its diamond.
#[must_use]
pub fn in_diamond(x: u32, y: u32, w: u32, h: u32) -> bool {
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let (dx, dy) = (
        (x as f32 + 0.5 - cx).abs() / cx,
        (y as f32 + 0.5 - cy).abs() / cy,
    );
    dx + dy <= 1.0
}

/// Whether `img`'s visible pixels all lie inside its diamond.
#[must_use]
pub fn only_diamond(img: &Image) -> bool {
    (0..img.height())
        .flat_map(|y| (0..img.width()).map(move |x| (x, y)))
        .all(|(x, y)| unpack(img.at(x, y))[3] == 0 || in_diamond(x, y, img.width(), img.height()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::pack;

    #[test]
    fn a_box_shows_three_faces_on_2_to_1_edges() {
        let b = IsoBox {
            at: (20, 2),
            w: 4,
            d: 3,
            h: 5,
        };
        // The top's corners: back (20, 2), right (28, 6), front (22, 9), left (14, 5).
        assert_eq!(b.face((20, 2)), Some(Face::Top), "the back corner");
        assert_eq!(b.face((22, 8)), Some(Face::Top), "by the front corner");
        assert_eq!(
            b.face((17, 11)),
            Some(Face::Left),
            "under the front left edge"
        );
        assert_eq!(
            b.face((25, 11)),
            Some(Face::Right),
            "under the front right edge"
        );
        assert_eq!(b.face((22, 9 + 5 + 2)), None, "below the box");
        // The back edges climb one pixel every two across.
        let top: Vec<(i32, i32)> = b
            .pixels()
            .into_iter()
            .filter(|(_, f)| *f == Face::Top)
            .map(|(p, _)| p)
            .collect();
        let first_row = |x: i32| top.iter().filter(|p| p.0 == x).map(|p| p.1).min();
        for k in 1..4 {
            let step = |x0: i32, x1: i32| first_row(x1).zip(first_row(x0)).map(|(a, b)| a - b);
            assert_eq!(step(20 + 2 * k - 2, 20 + 2 * k), Some(1), "right, {k}");
            if k < 3 {
                assert_eq!(step(19 - 2 * k + 2, 19 - 2 * k), Some(1), "left, {k}");
            }
        }
        let flat = IsoBox { h: 0, ..b };
        assert!(
            flat.pixels().iter().all(|(_, f)| *f == Face::Top),
            "no height, no sides"
        );
    }

    #[test]
    fn drags_make_the_same_box_from_either_corner() {
        let a = IsoBox::from_drag((10, 10), (18, 14), 3);
        assert_eq!((a.at, a.w, a.d), ((10, 10), 4, 0));
        // From the back corner to the front corner of a 4 by 3 ground, and back.
        let b = IsoBox::from_drag((20, 2), (22, 9), 2);
        let c = IsoBox::from_drag((22, 9), (20, 2), 2);
        assert_eq!((b.at, b.w, b.d), ((20, 2), 4, 3));
        assert_eq!(b, c);
        let s = shade(&b, [1, 2, 3], Some(9));
        assert!(s.iter().any(|(_, v)| *v == 9) && s.iter().any(|(_, v)| *v == 1));
    }

    #[test]
    fn a_turn_takes_each_corner_to_the_next() {
        let (w, h) = (32u32, 16u32);
        // Each pixel colored by the corner it is nearest: top, right, bottom, left.
        let corner = |x: u32, y: u32| {
            let (dx, dy) = (x as f32 + 0.5 - 16.0, (y as f32 + 0.5 - 8.0) * 2.0);
            if dy.abs() > dx.abs() {
                if dy < 0.0 { 0 } else { 2 }
            } else if dx > 0.0 {
                1
            } else {
                3
            }
        };
        let colors = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 0, 255],
        ];
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        for y in 0..h {
            for x in 0..w {
                if in_diamond(x, y, w, h) {
                    img.set(x as i32, y as i32, pack(colors[corner(x, y)]));
                }
            }
        }
        let once = turn_tile(&img).unwrap();
        assert!(only_diamond(&once), "stays a diamond");
        // Most pixels near each corner now show the color of the corner before it.
        let (mut right, mut total) = (0, 0);
        for y in 0..h {
            for x in 0..w {
                let c = unpack(once.at(x, y));
                if c[3] > 0 {
                    total += 1;
                    if c == colors[(corner(x, y) + 3) % 4] {
                        right += 1;
                    }
                }
            }
        }
        assert!(right * 10 >= total * 8, "{right} of {total}");
        assert!(turn_tile(&Image::new(5, 5, ColorMode::Rgba).unwrap()).is_err());
    }

    #[test]
    fn the_mouse_sets_the_ground_then_the_height() {
        let mut g = Gesture::default();
        assert_eq!(g.press((20, 2)), None);
        g.moved((22, 9));
        assert_eq!(g.preview().map(|b| (b.w, b.d, b.h)), Some((4, 3, 0)));
        g.released((22, 9));
        g.moved((40, 4));
        assert_eq!(g.preview().map(|b| b.h), Some(5), "five pixels up");
        g.moved((40, 12));
        assert_eq!(g.preview().map(|b| b.h), Some(0), "never below the ground");
        g.moved((40, 3));
        let placed = g.press((40, 3)).unwrap();
        assert_eq!(
            (placed.at, placed.w, placed.d, placed.h),
            ((20, 2), 4, 3, 6)
        );
        assert_eq!(g, Gesture::Idle);
    }
}
