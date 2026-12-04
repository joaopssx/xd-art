//! Snapping lines to perspective guides (`xd_art_doc::perspective`).
//!
//! A line from `a` toward `b` is turned to the nearest of the directions the guides
//! allow from `a`: toward each vanishing point (or straight away from it), level and
//! upright as the mode keeps them, and its end is `b` brought onto that direction. A
//! line toward a vanishing point therefore runs through it, within the rounding of its
//! end to a pixel.

use xd_art_doc::perspective::{Mode, Perspective};

/// The directions lines from `a` may take with `p`, as unit vectors (screen y down).
#[must_use]
pub fn directions(p: &Perspective, a: (i32, i32)) -> Vec<(f32, f32)> {
    let c = (a.0 as f32 + 0.5, a.1 as f32 + 0.5);
    let mut out: Vec<(f32, f32)> = p
        .points()
        .into_iter()
        .filter_map(|v| {
            let (dx, dy) = (v.0 - c.0, v.1 - c.1);
            let len = dx.hypot(dy);
            (len > 1e-3).then(|| (dx / len, dy / len))
        })
        .collect();
    // Upright lines stay upright in every mode; level ones in one point and horizon.
    out.push((0.0, 1.0));
    if p.mode != Mode::Two {
        out.push((1.0, 0.0));
    }
    out
}

/// The end for a line from `a` dragged to `b`, snapped to the guides of `p`. Among the
/// pixels within 3 of the exact end it takes the one whose line from `a` passes closest
/// to the vanishing point it heads for (for level and upright lines, the exact one), so
/// the rounding to whole pixels costs as little aim as it can.
#[must_use]
pub fn snap(p: &Perspective, a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    let (dx, dy) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
    let len = dx.hypot(dy);
    if len < 0.5 {
        return b;
    }
    let c = (a.0 as f32 + 0.5, a.1 as f32 + 0.5);
    // Each direction counts both ways along its line; vanishing points come first.
    let points = p.points();
    let best = directions(p, a)
        .into_iter()
        .enumerate()
        .map(|(i, d)| (i, d, d.0 * dx + d.1 * dy))
        .max_by(|x, y| x.2.abs().total_cmp(&y.2.abs()));
    let Some((i, d, along)) = best else { return b };
    let exact = (c.0 + d.0 * along, c.1 + d.1 * along);
    let Some(&v) = points
        .iter()
        .filter(|v| (v.0 - c.0).hypot(v.1 - c.1) > 1e-3)
        .nth(i)
    else {
        return (
            a.0 + (d.0 * along).round() as i32,
            a.1 + (d.1 * along).round() as i32,
        );
    };
    // How far `v` is from the line through the centers of `a` and `e`.
    let miss = |e: (i32, i32)| {
        let (ex, ey) = (e.0 as f32 + 0.5 - c.0, e.1 as f32 + 0.5 - c.1);
        let l = ex.hypot(ey);
        if l < 0.5 {
            f32::INFINITY
        } else {
            ((v.0 - c.0) * ey - (v.1 - c.1) * ex).abs() / l
        }
    };
    let (ex, ey) = (exact.0.floor() as i32, exact.1.floor() as i32);
    let mut pick = (ex, ey);
    let mut score = (f32::INFINITY, f32::INFINITY);
    for oy in -3..=3 {
        for ox in -3..=3 {
            let e = (ex + ox, ey + oy);
            let off = (e.0 as f32 + 0.5 - exact.0).hypot(e.1 as f32 + 0.5 - exact.1);
            let s = (miss(e), off);
            if s.0 < score.0 - 1e-4 || ((s.0 - score.0).abs() <= 1e-4 && s.1 < score.1) {
                pick = e;
                score = s;
            }
        }
    }
    pick
}

#[cfg(test)]
mod tests {
    use super::*;

    fn persp(mode: Mode, a: (f32, f32), b: (f32, f32)) -> Perspective {
        Perspective {
            mode,
            a,
            b,
            horizon: a.1,
            shown: true,
            snap: true,
        }
    }

    /// How far the vanishing point `v` is from the line through the pixel centers of
    /// `a` and `e`.
    fn miss(a: (i32, i32), e: (i32, i32), v: (f32, f32)) -> f32 {
        let (ax, ay) = (a.0 as f32 + 0.5, a.1 as f32 + 0.5);
        let (ex, ey) = (e.0 as f32 + 0.5, e.1 as f32 + 0.5);
        let (dx, dy) = (ex - ax, ey - ay);
        ((v.0 - ax) * dy - (v.1 - ay) * dx).abs() / dx.hypot(dy)
    }

    #[test]
    fn a_snapped_stroke_runs_through_the_vanishing_point() {
        let v = (40.5, 12.5);
        let p = persp(Mode::One, v, (0.0, 0.0));
        for (a, b) in [
            ((2, 30), (25, 22)),
            ((60, 40), (50, 31)),
            ((5, 2), (30, 9)),
            ((70, 0), (52, 9)),
        ] {
            let e = snap(&p, a, b);
            assert!(
                miss(a, e, v) <= 0.5,
                "{a:?} to {e:?} misses by {}",
                miss(a, e, v)
            );
        }
        // Dragged straight along the point's line, the end lands exactly on it.
        assert_eq!(snap(&p, (0, 12), (40, 12)), (40, 12));
    }

    #[test]
    fn modes_keep_their_level_and_upright_lines() {
        let one = persp(Mode::One, (50.0, 10.0), (0.0, 0.0));
        assert_eq!(snap(&one, (5, 40), (25, 41)), (25, 40), "level");
        assert_eq!(snap(&one, (5, 40), (6, 10)), (5, 10), "upright");
        let two = persp(Mode::Two, (-100.0, 10.0), (200.0, 10.0));
        let e = snap(&two, (50, 40), (80, 37));
        assert!(
            miss((50, 40), e, (200.0, 10.0)) <= 0.5,
            "toward the right point: {e:?}"
        );
        assert_eq!(
            directions(&two, (50, 40)).len(),
            3,
            "two points and upright"
        );
        let horizon = persp(Mode::Horizon, (0.0, 10.0), (0.0, 10.0));
        assert_eq!(snap(&horizon, (3, 3), (20, 5)), (20, 3));
        assert_eq!(snap(&one, (4, 4), (4, 4)), (4, 4));
    }
}
