//! Cubic Bézier curves.
//!
//! The curve is split with de Casteljau's construction until each piece is shorter than
//! a pixel, and the pieces' ends are joined with lines, so the result has no gaps however
//! sharp the bend. Corners where the path would turn into an L are then trimmed, as in
//! pixel perfect strokes, so the curve is one pixel thin.

use crate::line::line;

type P = (f64, f64);

fn mid(a: P, b: P) -> P {
    (f64::midpoint(a.0, b.0), f64::midpoint(a.1, b.1))
}

fn flatten(p: [P; 4], depth: u32, out: &mut Vec<P>) {
    let span = (p[0].0 - p[3].0).abs().max((p[0].1 - p[3].1).abs());
    let bend = [p[1], p[2]]
        .iter()
        .map(|c| (c.0 - p[0].0).abs().max((c.1 - p[0].1).abs()))
        .fold(span, f64::max);
    if depth > 16 || bend <= 0.5 {
        out.push(p[3]);
        return;
    }
    let (ab, bc, cd) = (mid(p[0], p[1]), mid(p[1], p[2]), mid(p[2], p[3]));
    let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
    let m = mid(abc, bcd);
    flatten([p[0], ab, abc, m], depth + 1, out);
    flatten([m, bcd, cd, p[3]], depth + 1, out);
}

/// The pixels of the cubic curve from `a` to `b` pulled toward the control points `c1`
/// and `c2`, in order from `a`. With both controls on the ends it is a straight line.
///
/// ```
/// use xd_art_paint::curve::bezier;
/// let px = bezier((0, 0), (0, 0), (8, 0), (8, 0));
/// assert_eq!(px.len(), 9);
/// ```
#[must_use]
pub fn bezier(a: (i32, i32), c1: (i32, i32), c2: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let f = |p: (i32, i32)| (f64::from(p.0), f64::from(p.1));
    let mut pts = vec![f(a)];
    flatten([f(a), f(c1), f(c2), f(b)], 0, &mut pts);
    let mut out: Vec<(i32, i32)> = Vec::new();
    let mut last = a;
    for p in pts.into_iter().skip(1) {
        let q = (p.0.round() as i32, p.1.round() as i32);
        if q != last {
            let seg = line(last, q);
            out.extend(seg.into_iter().skip(usize::from(!out.is_empty())));
            last = q;
        }
    }
    if out.is_empty() {
        out.push(a);
    }
    thin(out)
}

/// Removes the middle pixel of every L turn.
fn thin(path: Vec<(i32, i32)>) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::with_capacity(path.len());
    for p in path {
        out.push(p);
        let n = out.len();
        if n >= 3 {
            let (a, b, c) = (out[n - 3], out[n - 2], out[n - 1]);
            let diagonal = (a.0 - c.0).abs() == 1 && (a.1 - c.1).abs() == 1;
            let corner = (b.0 == a.0 && b.1 == c.1) || (b.1 == a.1 && b.0 == c.0);
            if diagonal && corner {
                out.remove(n - 2);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected(px: &[(i32, i32)]) -> bool {
        px.windows(2)
            .all(|w| (w[0].0 - w[1].0).abs() <= 1 && (w[0].1 - w[1].1).abs() <= 1 && w[0] != w[1])
    }

    #[test]
    fn curves_have_no_gaps_and_no_l_turns() {
        for (a, c1, c2, b) in [
            ((0, 0), (0, 30), (30, 30), (30, 0)),
            ((0, 0), (40, -20), (-20, 40), (20, 20)),
            ((5, 5), (100, 0), (0, 100), (6, 6)),
        ] {
            let px = bezier(a, c1, c2, b);
            assert_eq!(px.first(), Some(&a));
            assert_eq!(px.last(), Some(&b));
            assert!(connected(&px), "{a:?} {b:?}");
            for w in px.windows(3) {
                let (p, q, r) = (w[0], w[1], w[2]);
                let l =
                    (p.0 - r.0).abs() == 1 && (p.1 - r.1).abs() == 1 && (q.0 == p.0 || q.1 == p.1);
                assert!(!l, "L turn at {q:?}");
            }
        }
    }

    #[test]
    fn an_arch_is_symmetric() {
        let px = bezier((0, 0), (0, -12), (20, -12), (20, 0));
        let top = px.iter().map(|p| p.1).min();
        assert_eq!(top, Some(-9));
        for &(x, y) in &px {
            assert!(px.contains(&(20 - x, y)), "({x}, {y})");
        }
    }

    #[test]
    fn a_point_curve_is_one_pixel() {
        assert_eq!(bezier((3, 3), (3, 3), (3, 3), (3, 3)), [(3, 3)]);
    }
}
