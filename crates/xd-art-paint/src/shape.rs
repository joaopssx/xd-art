//! Shapes: rectangles and ellipses, outlined or filled.
//!
//! Every shape is computed in sprite pixels and comes out as a list of pixels; a tool
//! stamps the brush on an outline ([`crate::stroke::Stroke::stamp`]) or sets a filled
//! area pixel by pixel ([`crate::stroke::Stroke::pixels`]).

use xd_art_doc::image::Rect;

/// The rectangle a drag from `a` to `b` makes. `square` keeps the sides equal (the
/// larger one wins); `centered` makes `a` the center instead of a corner.
#[must_use]
pub fn drag(a: (i32, i32), b: (i32, i32), square: bool, centered: bool) -> Rect {
    let (mut dx, mut dy) = (b.0 - a.0, b.1 - a.1);
    if square {
        let m = dx.abs().max(dy.abs());
        dx = if dx < 0 { -m } else { m };
        dy = if dy < 0 { -m } else { m };
    }
    if centered {
        Rect::from_corners((a.0 - dx, a.1 - dy), (a.0 + dx, a.1 + dy))
    } else {
        Rect::from_corners(a, (a.0 + dx, a.1 + dy))
    }
}

/// The pixels of rectangle `r`, outlined or filled, with corners rounded by `radius`
/// pixels (0 for square corners).
#[must_use]
pub fn rect(r: Rect, filled: bool, radius: u32) -> Vec<(i32, i32)> {
    if r.is_empty() {
        return Vec::new();
    }
    let radius = radius.min(r.w / 2).min(r.h / 2);
    let spans: Vec<(i32, i32)> = (0..r.h as i32)
        .map(|dy| {
            // Distance into the corner zone from the nearer horizontal edge.
            let edge = dy.min(r.h as i32 - 1 - dy);
            let inset = if (edge as u32) < radius {
                let rf = f64::from(radius);
                let v = rf - f64::from(edge) - 0.5;
                (rf - (rf * rf - v * v).max(0.0).sqrt()).round() as i32
            } else {
                0
            };
            (r.x + inset, r.right() - 1 - inset)
        })
        .collect();
    from_spans(r.y, &spans, filled)
}

/// The pixels of the ellipse that fits rectangle `r`, outlined or filled, drawn with
/// the midpoint algorithm. One quarter is computed and mirrored, so the result is
/// symmetric; boxes with an even side get their two middle rows or columns from the
/// same quarter, shifted by one.
#[must_use]
pub fn ellipse(r: Rect, filled: bool) -> Vec<(i32, i32)> {
    if r.is_empty() {
        return Vec::new();
    }
    let (a, b) = ((i64::from(r.w) - 1) / 2, (i64::from(r.h) - 1) / 2);
    let (ox, oy) = ((r.w as i32 - 1) % 2, (r.h as i32 - 1) % 2);
    let (cx, _cy) = (r.x + a as i32, r.y + b as i32);
    // For each row offset from the center (0..=b), the farthest column offset.
    let mut reach = vec![-1i64; b as usize + 1];
    for (x, y) in quarter(a, b) {
        let row = &mut reach[y as usize];
        *row = (*row).max(x);
    }
    // Rows the quarter skipped (steep parts) take the reach of the row below them.
    for y in 1..reach.len() {
        if reach[y] < 0 {
            reach[y] = reach[y - 1];
        }
    }
    let mut spans = vec![(0, -1); r.h as usize];
    for (dy, &x) in reach.iter().enumerate() {
        let span = (cx - x as i32, cx + x as i32 + ox);
        spans[(b as usize) - dy] = span;
        spans[(b as usize) + dy + oy as usize] = span;
    }
    from_spans(r.y, &spans, filled)
}

/// Points `(x, y)`, `x, y >= 0`, of one quarter of an ellipse with radii `a` and `b`.
fn quarter(a: i64, b: i64) -> Vec<(i64, i64)> {
    if a == 0 || b == 0 {
        return (0..=a)
            .map(|x| (x, 0))
            .chain((0..=b).map(|y| (0, y)))
            .collect();
    }
    let (a2, b2) = (a * a, b * b);
    let mut out = Vec::new();
    let (mut x, mut y) = (0, b);
    // Region 1: the slope is under 1, step x.
    let mut d = 4 * b2 - 4 * a2 * b + a2;
    while b2 * x <= a2 * y {
        out.push((x, y));
        if d >= 0 {
            y -= 1;
            d -= 8 * a2 * y;
        }
        x += 1;
        d += 4 * b2 * (2 * x + 1);
    }
    // Region 2: step y.
    let (mut x, mut y) = (a, 0);
    let mut d = 4 * a2 - 4 * b2 * a + b2;
    while a2 * y <= b2 * x {
        out.push((x, y));
        if d >= 0 {
            x -= 1;
            d -= 8 * b2 * x;
        }
        y += 1;
        d += 4 * a2 * (2 * y + 1);
    }
    out
}

/// A shape from one horizontal span per row starting at `top`. Outlines keep the
/// pixels with an outside neighbour above, below or to a side.
fn from_spans(top: i32, spans: &[(i32, i32)], filled: bool) -> Vec<(i32, i32)> {
    let inside = |x: i32, row: i32| -> bool {
        usize::try_from(row)
            .ok()
            .and_then(|r| spans.get(r))
            .is_some_and(|&(l, r)| x >= l && x <= r)
    };
    let mut out = Vec::new();
    for (i, &(l, r)) in spans.iter().enumerate() {
        let row = i as i32;
        for x in l..=r {
            let edge = !inside(x - 1, row)
                || !inside(x + 1, row)
                || !inside(x, row - 1)
                || !inside(x, row + 1);
            if filled || edge {
                out.push((x, top + row));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(px: &[(i32, i32)], r: Rect) -> Vec<String> {
        (r.y..r.bottom())
            .map(|y| {
                (r.x..r.right())
                    .map(|x| if px.contains(&(x, y)) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    fn symmetric(px: &[(i32, i32)], r: Rect) -> bool {
        px.iter().all(|&(x, y)| {
            let mx = r.x + r.right() - 1 - x;
            let my = r.y + r.bottom() - 1 - y;
            px.contains(&(mx, y)) && px.contains(&(x, my))
        })
    }

    #[test]
    fn rectangles() {
        let r = Rect::new(0, 0, 5, 4);
        assert_eq!(
            draw(&rect(r, false, 0), r),
            ["#####", "#...#", "#...#", "#####"]
        );
        assert_eq!(rect(r, true, 0).len(), 20);
        let big = Rect::new(0, 0, 8, 7);
        assert_eq!(
            draw(&rect(big, false, 2), big),
            [
                ".######.", "#......#", "#......#", "#......#", "#......#", "#......#", ".######."
            ]
        );
        let round = rect(Rect::new(0, 0, 12, 12), false, 4);
        assert!(symmetric(&round, Rect::new(0, 0, 12, 12)));
    }

    #[test]
    fn small_ellipses_look_right() {
        let r5 = Rect::new(0, 0, 5, 5);
        assert_eq!(
            draw(&ellipse(r5, false), r5),
            [".###.", "#...#", "#...#", "#...#", ".###."]
        );
        let r4 = Rect::new(0, 0, 4, 4);
        assert_eq!(
            draw(&ellipse(r4, false), r4),
            [".##.", "#..#", "#..#", ".##."]
        );
        let wide = Rect::new(0, 0, 9, 3);
        assert_eq!(
            draw(&ellipse(wide, true), wide),
            [".#######.", "#########", ".#######."]
        );
        let line = Rect::new(0, 0, 4, 1);
        assert_eq!(draw(&ellipse(line, false), line), ["####"]);
    }

    #[test]
    fn ellipses_fit_their_box_and_are_symmetric() {
        for w in 1..24 {
            for h in 1..24 {
                let r = Rect::new(3, -2, w, h);
                for filled in [false, true] {
                    let px = ellipse(r, filled);
                    assert!(symmetric(&px, r), "{w}x{h}");
                    let xs = px.iter().map(|p| p.0);
                    let ys = px.iter().map(|p| p.1);
                    assert_eq!(
                        (xs.clone().min(), xs.max()),
                        (Some(r.x), Some(r.right() - 1)),
                        "{w}x{h}"
                    );
                    assert_eq!(
                        (ys.clone().min(), ys.max()),
                        (Some(r.y), Some(r.bottom() - 1)),
                        "{w}x{h}"
                    );
                    let mut sorted = px.clone();
                    sorted.sort_unstable();
                    sorted.dedup();
                    assert_eq!(sorted.len(), px.len(), "no pixel twice, {w}x{h}");
                }
            }
        }
    }

    /// Whether every pixel of an outline touches two others (sides or corners), so
    /// it closes with no gap.
    fn closed(px: &[(i32, i32)]) -> bool {
        px.iter().all(|&(x, y)| {
            px.iter()
                .filter(|&&(u, v)| (u, v) != (x, y) && (u - x).abs() <= 1 && (v - y).abs() <= 1)
                .count()
                >= 2
        })
    }

    #[test]
    fn circles_match_across_the_diagonal_and_outlines_close() {
        let mut lopsided = Vec::new();
        let mut open = Vec::new();
        for d in 3..40 {
            let r = Rect::new(0, 0, d, d);
            for filled in [false, true] {
                let px = ellipse(r, filled);
                if !px.iter().all(|&(x, y)| px.contains(&(y, x))) {
                    lopsided.push((d, filled));
                }
            }
            if !closed(&ellipse(r, false)) {
                open.push(("circle", d, 0));
            }
            for radius in 0..=d / 2 {
                let px = rect(r, false, radius);
                assert!(symmetric(&px, r), "rect {d} r{radius}");
                if !px.iter().all(|&(x, y)| px.contains(&(y, x))) {
                    lopsided.push((d, radius > 0));
                }
                if !closed(&px) {
                    open.push(("rect", d, radius));
                }
            }
        }
        for (w, h) in [(9, 5), (17, 6), (30, 11), (5, 23)] {
            if !closed(&ellipse(Rect::new(0, 0, w, h), false)) {
                open.push(("ellipse", w, h));
            }
        }
        assert!(lopsided.is_empty(), "not diagonal-symmetric: {lopsided:?}");
        assert!(open.is_empty(), "gaps: {open:?}");
    }

    #[test]
    fn drags() {
        assert_eq!(drag((2, 2), (5, 3), false, false), Rect::new(2, 2, 4, 2));
        assert_eq!(drag((2, 2), (5, 3), true, false), Rect::new(2, 2, 4, 4));
        assert_eq!(drag((2, 2), (0, 3), true, false), Rect::new(0, 2, 3, 3));
        assert_eq!(drag((5, 5), (7, 6), false, true), Rect::new(3, 4, 5, 3));
    }
}
