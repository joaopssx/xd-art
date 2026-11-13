//! Lines: Bresenham's algorithm, and snapping a line to pixel art angles.

/// The pixels of the line from `a` to `b`, both ends included, in order from `a`.
///
/// It is Bresenham's integer line, always computed from the same end so that `a` to
/// `b` and `b` to `a` cover the same pixels: a line drawn backwards looks the same.
///
/// ```
/// use xd_art_paint::line::line;
/// assert_eq!(line((0, 0), (3, 1)), [(0, 0), (1, 0), (2, 1), (3, 1)]);
/// ```
#[must_use]
pub fn line(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let swap = (b.0, b.1) < (a.0, a.1);
    let (p, q) = if swap { (b, a) } else { (a, b) };
    let dx = (q.0 - p.0).abs();
    let dy = -(q.1 - p.1).abs();
    let sx = if p.0 < q.0 { 1 } else { -1 };
    let sy = if p.1 < q.1 { 1 } else { -1 };
    let mut err = dx + dy;
    let (mut x, mut y) = p;
    let mut out = Vec::with_capacity((dx.max(-dy) + 1) as usize);
    loop {
        out.push((x, y));
        if (x, y) == q {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x += sx;
        }
        if e2 <= dx {
            err += dx;
            y += sy;
        }
    }
    if swap {
        out.reverse();
    }
    out
}

/// Pixel art directions as integer steps; a snapped end is one of them scaled to the
/// drag's length.
const DIRS: [(i32, i32); 16] = [
    (1, 0),
    (2, 1),
    (1, 1),
    (1, 2),
    (0, 1),
    (-1, 2),
    (-1, 1),
    (-2, 1),
    (-1, 0),
    (-2, -1),
    (-1, -1),
    (-1, -2),
    (0, -1),
    (1, -2),
    (1, -1),
    (2, -1),
];

/// The end point closest to `b` that makes a line from `a` at one of the angles pixel
/// art likes: horizontal, vertical, the diagonals, and the 2:1 and 1:2 slopes, which
/// draw as clean steps of two pixels.
#[must_use]
pub fn snap(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    if dx == 0 && dy == 0 {
        return b;
    }
    let len = f64::from(dx).hypot(f64::from(dy));
    let best = DIRS
        .iter()
        .max_by(|p, q| {
            let cos = |d: &(i32, i32)| {
                f64::from(d.0 * dx + d.1 * dy) / f64::from(d.0).hypot(f64::from(d.1))
            };
            cos(p).total_cmp(&cos(q))
        })
        .copied()
        .unwrap_or((1, 0));
    let k = (len / f64::from(best.0).hypot(f64::from(best.1))).round() as i32;
    (a.0 + best.0 * k, a.1 + best.1 * k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_no_gaps_and_no_doubles() {
        for (a, b) in [
            ((0, 0), (10, 3)),
            ((5, 5), (-4, 9)),
            ((2, 8), (2, -3)),
            ((0, 0), (-7, -7)),
            ((1, 1), (1, 1)),
        ] {
            let l = line(a, b);
            assert_eq!(l.first(), Some(&a));
            assert_eq!(l.last(), Some(&b));
            let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs());
            assert_eq!(l.len(), steps as usize + 1, "{a:?} {b:?}");
            for w in l.windows(2) {
                assert!((w[0].0 - w[1].0).abs() <= 1 && (w[0].1 - w[1].1).abs() <= 1);
                assert_ne!(w[0], w[1]);
            }
        }
    }

    #[test]
    fn backwards_lines_cover_the_same_pixels() {
        for (a, b) in [((0, 0), (7, 3)), ((3, -2), (-5, 4)), ((0, 0), (1, 5))] {
            let mut r = line(b, a);
            r.reverse();
            assert_eq!(line(a, b), r);
        }
    }

    #[test]
    fn two_to_one_slopes_step_evenly() {
        assert_eq!(
            line((0, 0), (5, 2)),
            [(0, 0), (1, 0), (2, 1), (3, 1), (4, 2), (5, 2)]
        );
    }

    #[test]
    fn snapping() {
        assert_eq!(snap((0, 0), (10, 1)), (10, 0));
        assert_eq!(snap((0, 0), (9, 8)), (9, 9)); // diagonal at the drag's length
        assert_eq!(snap((0, 0), (10, 4)), (10, 5));
        assert_eq!(snap((5, 5), (5, -3)), (5, -3));
        assert_eq!(snap((0, 0), (-3, 7)), (-3, 6));
    }
}
