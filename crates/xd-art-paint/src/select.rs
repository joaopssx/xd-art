//! Making selections: rectangle, ellipse, lasso, polygon, magic wand and by color.
//!
//! Each builder returns a mask the size of the sprite, to combine with the current
//! selection through `Sprite::select`. [`edges`] gives the outline as line segments, so
//! the interface can draw the moving dashed border without walking every pixel of the
//! mask each frame.

use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::selection::Mask;
use xd_art_doc::sprite::Sprite;

use crate::fill::{Area, region};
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
    let mut plain = s.clone();
    plain.deselect();
    from_pixels(s, &region(&plain, layer, frame, at, area))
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
