//! Making selections: rectangle, ellipse, lasso, polygon, magic wand and by color.
//!
//! Each builder returns a mask the size of the sprite, to combine with the current
//! selection through `Sprite::select`. [`edges`] gives the outline as line segments, so
//! the interface can draw the moving dashed border without walking every pixel of the
//! mask each frame.

use xd_art_doc::color::Rgba;
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::selection::Mask;
use xd_art_doc::sprite::Sprite;

use crate::fill::{Area, region_in};
use crate::polygon::polygon as polygon_px;
use crate::shape;

fn from_pixels(s: &Sprite, px: &[(i32, i32)]) -> Mask {
    let (w, h) = s.size();
    let mut m = Mask::new(w, h);
    for &(x, y) in px {
        m.set(x, y, 255);
    }
    m
}

/// The pixels inside `r`.
#[must_use]
pub fn rect(s: &Sprite, r: Rect) -> Mask {
    let (w, h) = s.size();
    Mask::rect(w, h, r)
}

/// The ellipse that fits `r`.
#[must_use]
pub fn ellipse(s: &Sprite, r: Rect) -> Mask {
    from_pixels(s, &shape::ellipse(r, true))
}

/// The inside of the closed outline through `corners`: a polygon clicked corner by
/// corner, or a lasso drawn freehand.
#[must_use]
pub fn polygon(s: &Sprite, corners: &[(i32, i32)]) -> Mask {
    from_pixels(s, &polygon_px(corners, true))
}

/// The magic wand: pixels like the one at `at`, connected to it or anywhere, compared
/// on the layer or on the visible image.
#[must_use]
pub fn wand(s: &Sprite, layer: LayerId, frame: usize, at: (i32, i32), area: Area) -> Mask {
    // The wand looks at the pixels, not at the selection it is about to change.
    from_pixels(s, &region_in(s, layer, frame, at, area, None))
}

/// Every pixel of the layer with value `v`, exactly.
#[must_use]
pub fn by_color(s: &Sprite, layer: LayerId, frame: usize, v: u32) -> Mask {
    let (w, h) = s.size();
    let mut m = Mask::new(w, h);
    if let (Some(c), Some(img)) = (s.cel(layer, frame), s.cel_image(layer, frame)) {
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if img.get(x - c.x, y - c.y) == Some(v) {
                    m.set(x, y, 255);
                }
            }
        }
    } else if v == s.clear() {
        m.invert();
    }
    m
}

/// The whole cells of a `cell` sized grid (from the sprite's corner) that the box from
/// `a` to `b` touches, cut to the sprite.
#[must_use]
pub fn cells(s: &Sprite, a: (i32, i32), b: (i32, i32), cell: (u32, u32)) -> Mask {
    let (w, h) = s.size();
    let (cw, ch) = (cell.0.max(1) as i32, cell.1.max(1) as i32);
    let (x0, x1) = (a.0.min(b.0).div_euclid(cw), a.0.max(b.0).div_euclid(cw));
    let (y0, y1) = (a.1.min(b.1).div_euclid(ch), a.1.max(b.1).div_euclid(ch));
    let r = Rect::new(
        x0 * cw,
        y0 * ch,
        ((x1 - x0 + 1) * cw) as u32,
        ((y1 - y0 + 1) * ch) as u32,
    );
    Mask::rect(w, h, r.intersect(Rect::new(0, 0, w, h)))
}

/// The number of the grid cell holding sprite pixel `p`, counted row by row from 0 at
/// the top left, the way a sprite sheet numbers its frames; `None` outside the sprite.
#[must_use]
pub fn cell_number(size: (u32, u32), p: (i32, i32), cell: (u32, u32)) -> Option<u32> {
    let (cw, ch) = (cell.0.max(1), cell.1.max(1));
    if p.0 < 0 || p.1 < 0 || p.0 as u32 >= size.0 || p.1 as u32 >= size.1 {
        return None;
    }
    let per_row = size.0.div_ceil(cw);
    Some(p.1 as u32 / ch * per_row + p.0 as u32 / cw)
}

/// How [`range`] compares colors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum By {
    /// Each channel, alpha included, within the tolerance.
    #[default]
    Channels,
    /// The hue within the tolerance in degrees, whatever the lightness and
    /// saturation, so every shade of one color comes along. Grays have no hue: a gray
    /// target takes the grays, a colored one leaves them.
    Hue,
    /// The CIELAB distance within the tolerance, on the scale replace color uses
    /// (black to white is 255), and the alpha within it too: close the way the eye
    /// sees it.
    Lab,
}

/// Hue in degrees and saturation 0 to 1 of `c`.
fn hue_sat(c: Rgba) -> (f32, f32) {
    let [r, g, b] = [c[0], c[1], c[2]].map(|v| f32::from(v) / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let d = mx - mn;
    if d <= f32::EPSILON {
        return (0.0, 0.0);
    }
    let h = if (mx - r).abs() <= f32::EPSILON {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if (mx - g).abs() <= f32::EPSILON {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    (h, d / mx)
}

/// Saturation under which a color counts as gray for [`By::Hue`].
const GRAY: f32 = 0.12;

/// Whether `c` is close enough to `target`.
#[must_use]
pub fn matches(target: Rgba, c: Rgba, by: By, tolerance: u8) -> bool {
    match by {
        By::Channels => (0..4).all(|i| target[i].abs_diff(c[i]) <= tolerance),
        By::Lab => {
            let r = crate::filter::replace::Replace {
                tolerance,
                distance: crate::filter::replace::Distance::Perceptual,
                ..crate::filter::replace::Replace::new(target, target)
            };
            crate::filter::replace::matches(&r, c)
        }
        By::Hue => {
            if c[3] == 0 {
                return target[3] == 0;
            }
            let ((th, ts), (h, s)) = (hue_sat(target), hue_sat(c));
            match (ts < GRAY, s < GRAY) {
                (true, true) => true,
                (true, false) | (false, true) => false,
                (false, false) => {
                    let d = (th - h).abs();
                    d.min(360.0 - d) <= f32::from(tolerance.min(180))
                }
            }
        }
    }
}

/// Every pixel of `layer` in `frame` whose color is close to `target`: channel by
/// channel, or by hue (the tolerance then in degrees, up to 180).
#[must_use]
pub fn range(
    s: &Sprite,
    layer: LayerId,
    frame: usize,
    target: Rgba,
    by: By,
    tolerance: u8,
) -> Mask {
    let (w, h) = s.size();
    let mut m = Mask::new(w, h);
    let cel = s.cel(layer, frame).copied().zip(s.cel_image(layer, frame));
    let clear = s.rgba(s.clear());
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let c = cel
                .and_then(|(c, img)| img.get(x - c.x, y - c.y))
                .map_or(clear, |v| s.rgba(v));
            if matches(target, c, by, tolerance) {
                m.set(x, y, 255);
            }
        }
    }
    m
}

/// The pixels of `layer` in `frame` close to the one at `at`, as [`matches`] says, and
/// joined to it through their sides: like the wand, with any way of comparing.
#[must_use]
pub fn contiguous(
    s: &Sprite,
    layer: LayerId,
    frame: usize,
    at: (i32, i32),
    by: By,
    tolerance: u8,
) -> Mask {
    let (w, h) = s.size();
    let all = range(s, layer, frame, pick_at(s, layer, frame, at), by, tolerance);
    let mut m = Mask::new(w, h);
    if !Rect::new(0, 0, w, h).contains(at.0, at.1) || all.get(at.0, at.1) == 0 {
        return m;
    }
    let mut todo = vec![at];
    m.set(at.0, at.1, 255);
    while let Some((x, y)) = todo.pop() {
        for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            if all.get(nx, ny) > 0 && m.get(nx, ny) == 0 {
                m.set(nx, ny, 255);
                todo.push((nx, ny));
            }
        }
    }
    m
}

/// The color of `layer` at `at` in `frame`, or the sprite's clear color where there is
/// no pixel.
fn pick_at(s: &Sprite, layer: LayerId, frame: usize, at: (i32, i32)) -> Rgba {
    s.cel(layer, frame)
        .copied()
        .zip(s.cel_image(layer, frame))
        .and_then(|(c, img)| img.get(at.0 - c.x, at.1 - c.y))
        .map_or_else(|| s.rgba(s.clear()), |v| s.rgba(v))
}

/// The border of the selection as segments between pixel corners, each `(from, to)`.
/// Neighbouring unit edges on the same line are joined, so a rectangle gives four
/// segments.
#[must_use]
pub fn edges(m: &Mask) -> Vec<((i32, i32), (i32, i32))> {
    let (w, h) = m.size();
    let (w, h) = (w as i32, h as i32);
    let mut out = Vec::new();
    // Horizontal edges at the top of each row y, between rows y - 1 and y.
    for y in 0..=h {
        let mut start = None;
        for x in 0..=w {
            let edge = x < w && m.contains(x, y) != m.contains(x, y - 1);
            match (edge, start) {
                (true, None) => start = Some(x),
                (false, Some(x0)) => {
                    out.push(((x0, y), (x, y)));
                    start = None;
                }
                _ => {}
            }
        }
    }
    // Vertical edges at the left of each column x.
    for x in 0..=w {
        let mut start = None;
        for y in 0..=h {
            let edge = y < h && m.contains(x, y) != m.contains(x - 1, y);
            match (edge, start) {
                (true, None) => start = Some(y),
                (false, Some(y0)) => {
                    out.push(((x, y0), (x, y)));
                    start = None;
                }
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::Stroke;
    use crate::stroke::tests::{blank, pencil};

    #[test]
    fn lab_matching_follows_the_eye_and_contiguous_stays_joined() {
        use xd_art_doc::color::{ColorMode, pack};
        // Two greens a few RGB steps apart are close in LAB; a blue the same RGB
        // distance from the first is not.
        let g = [40, 160, 60, 255];
        assert!(matches(g, [44, 166, 62, 255], By::Lab, 12));
        assert!(!matches(g, [40, 160, 255, 255], By::Lab, 60));
        let mut s = Sprite::new(5, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let all = Rect::new(0, 0, 5, 1);
        let id = s.ensure_cel(l, 0, all).unwrap();
        let img = s.edit(id, all).unwrap();
        for (x, c) in [g, g, [255, 0, 0, 255], g, g].into_iter().enumerate() {
            img.set(x as i32, 0, pack(c));
        }
        let joined = contiguous(&s, l, 0, (0, 0), By::Lab, 5);
        let everywhere = range(&s, l, 0, g, By::Lab, 5);
        assert_eq!(
            (0..5).map(|x| joined.get(x, 0)).collect::<Vec<_>>(),
            [255, 255, 0, 0, 0]
        );
        assert_eq!(
            (0..5).map(|x| everywhere.get(x, 0)).collect::<Vec<_>>(),
            [255, 255, 0, 255, 255]
        );
        assert_eq!(
            contiguous(&s, l, 0, (9, 9), By::Lab, 5).get(0, 0),
            0,
            "outside"
        );
    }

    #[test]
    fn whole_cells_and_their_numbers() {
        let s = Sprite::new(10, 6, xd_art_doc::color::ColorMode::Rgba).unwrap();
        let m = cells(&s, (5, 1), (3, 4), (4, 4));
        assert_eq!(
            m.bounds(),
            Some(Rect::new(0, 0, 8, 6)),
            "two columns, cut at the bottom"
        );
        assert_eq!(
            cells(&s, (9, 5), (9, 5), (4, 4)).bounds(),
            Some(Rect::new(8, 4, 2, 2))
        );
        // Three cells to a row (the last one partly outside), numbered row by row.
        assert_eq!(cell_number((10, 6), (0, 0), (4, 4)), Some(0));
        assert_eq!(cell_number((10, 6), (9, 0), (4, 4)), Some(2));
        assert_eq!(cell_number((10, 6), (1, 5), (4, 4)), Some(3));
        assert_eq!(cell_number((10, 6), (10, 0), (4, 4)), None);
    }

    #[test]
    fn color_ranges_by_channels_and_by_hue() {
        let mut s = Sprite::new(5, 1, xd_art_doc::color::ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let colors = [
            [200, 30, 30, 255],   // red
            [90, 10, 10, 255],    // dark red: same hue
            [205, 35, 28, 255],   // red, a little off
            [30, 200, 30, 255],   // green
            [128, 128, 128, 255], // gray
        ];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 5, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 5, 1)).unwrap();
        for (x, c) in colors.iter().enumerate() {
            img.set(x as i32, 0, xd_art_doc::color::pack(*c));
        }
        s.commit();
        let row = |m: &Mask| {
            (0..5)
                .map(|x| if m.contains(x, 0) { '#' } else { '.' })
                .collect::<String>()
        };
        let red = colors[0];
        assert_eq!(row(&range(&s, l, 0, red, By::Channels, 0)), "#....");
        assert_eq!(row(&range(&s, l, 0, red, By::Channels, 8)), "#.#..");
        assert_eq!(
            row(&range(&s, l, 0, red, By::Hue, 10)),
            "###..",
            "every red, light or dark"
        );
        assert_eq!(
            row(&range(&s, l, 0, red, By::Hue, 180)),
            "####.",
            "every hue, but not the gray"
        );
        assert_eq!(
            row(&range(&s, l, 0, [40, 40, 40, 255], By::Hue, 0)),
            "....#",
            "a gray takes grays"
        );
        // Hue wraps around: 355 and 5 degrees are 10 apart.
        assert!(matches([255, 0, 21, 255], [255, 21, 0, 255], By::Hue, 10));
    }

    fn shape(m: &Mask) -> Vec<String> {
        let (w, h) = m.size();
        (0..h as i32)
            .map(|y| {
                (0..w as i32)
                    .map(|x| if m.contains(x, y) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn shapes() {
        let (s, _) = blank(6, 5);
        assert_eq!(rect(&s, Rect::new(1, 1, 3, 2)).count(), 6);
        assert_eq!(
            shape(&ellipse(&s, Rect::new(0, 0, 5, 5))),
            [".###..", "#####.", "#####.", "#####.", ".###.."]
        );
        assert_eq!(polygon(&s, &[(0, 0), (4, 0), (0, 4)]).count(), 15);
    }

    #[test]
    fn wand_and_color() {
        let (mut s, l) = blank(5, 2);
        let mut st = Stroke::begin(&mut s, l, 0, &pencil(3), "x").unwrap();
        st.line(&mut s, (0, 0), (1, 0));
        st.line(&mut s, (4, 0), (4, 1));
        st.end(&mut s);
        let near = wand(
            &s,
            l,
            0,
            (0, 0),
            Area {
                contiguous: true,
                ..Area::default()
            },
        );
        assert_eq!(shape(&near), ["##...", "....."]);
        let all = by_color(&s, l, 0, 3);
        assert_eq!(shape(&all), ["##..#", "....#"]);
        // An existing selection does not limit the wand.
        s.select(
            &rect(&s, Rect::new(0, 1, 1, 1)),
            xd_art_doc::selection::Op::Replace,
        )
        .unwrap();
        assert_eq!(wand(&s, l, 0, (0, 0), Area::default()).count(), 4);
    }

    #[test]
    fn outline_segments() {
        let (s, _) = blank(6, 5);
        let mut e = edges(&rect(&s, Rect::new(1, 1, 3, 2)));
        e.sort_unstable();
        assert_eq!(
            e,
            [
                ((1, 1), (1, 3)),
                ((1, 1), (4, 1)),
                ((1, 3), (4, 3)),
                ((4, 1), (4, 3))
            ]
        );
        assert!(edges(&Mask::new(4, 4)).is_empty());
    }
}
