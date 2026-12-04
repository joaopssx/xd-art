//! Lines: one pixel per step along the longer axis, and snapping a line to pixel art
//! angles.

/// The pixels of the line from `a` to `b`, both ends included, in order from `a`.
///
/// There is one pixel per step along the longer axis. On the shorter axis the first
/// half of the line takes the nearest whole position, a tie going toward the start,
/// and the second half is the first half turned half round about the middle. So every
/// line is symmetric about its middle, the steps are as even at one end as at the
/// other, and `a` to `b` covers the same pixels as `b` to `a`. Each half is within half
/// a pixel of the true line, so neighbouring pixels always touch.
///
/// ```
/// use xd_art_paint::line::line;
/// assert_eq!(line((0, 0), (3, 1)), [(0, 0), (1, 0), (2, 1), (3, 1)]);
/// ```
#[must_use]
pub fn line(a: (i32, i32), b: (i32, i32)) -> Vec<(i32, i32)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx.abs().max(dy.abs());
    if n == 0 {
        return vec![a];
    }
    // Distance moved after `i` of `n` steps along an axis that moves `d` in all, the
    // nearest whole number with ties toward zero.
    let near = |i: i32, d: i32| {
        let (i, n, m) = (i64::from(i), i64::from(n), i64::from(d.abs()));
        let v = ((2 * i * m + n - 1) / (2 * n)) as i32;
        if d < 0 { -v } else { v }
    };
    let at = |i: i32| {
        if 2 * i <= n {
            (a.0 + near(i, dx), a.1 + near(i, dy))
        } else {
            (b.0 - near(n - i, dx), b.1 - near(n - i, dy))
        }
    };
    (0..=n).map(at).collect()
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

/// What a line from one pixel to another measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readout {
    /// Pixels the line draws, both ends included.
    pub pixels: u32,
    /// Its length from center to center.
    pub length: f64,
    /// Across, right being positive.
    pub run: i32,
    /// Up, which is screen minus y, up being positive.
    pub rise: i32,
    /// Its angle in degrees from 0 (to the right) counterclockwise to under 360.
    pub degrees: f64,
}

/// What the line from `a` to `b` measures.
#[must_use]
pub fn readout(a: (i32, i32), b: (i32, i32)) -> Readout {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let deg = f64::from(-dy).atan2(f64::from(dx)).to_degrees();
    Readout {
        pixels: dx.unsigned_abs().max(dy.unsigned_abs()) + 1,
        length: f64::from(dx).hypot(f64::from(dy)),
        run: dx,
        rise: -dy,
        degrees: if deg < 0.0 { deg + 360.0 } else { deg },
    }
}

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
    fn readouts_measure_run_rise_length_and_angle() {
        let r = readout((0, 0), (4, -2));
        assert_eq!((r.pixels, r.run, r.rise), (5, 4, 2));
        assert!((r.degrees - 26.565).abs() < 1e-3);
        assert!((r.length - 20f64.sqrt()).abs() < 1e-9);
        assert_eq!(readout((3, 3), (3, 3)).pixels, 1);
        assert!(
            (readout((0, 0), (0, 5)).degrees - 270.0).abs() < 1e-9,
            "straight down"
        );
    }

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

    /// Many lines: each one continuous, and its sideways steps read the same from either
    /// end, so the line is as even at one end as at the other. When the line's middle
    /// falls between two pixels (an even number of steps, an odd sideways move), the two
    /// middle steps cannot match and are left out.
    #[test]
    fn lines_step_the_same_from_either_end() {
        let mut seed = 0x2545_f491_u32;
        let mut next = move |n: i32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % (2 * n as u32 + 1)) as i32 - n
        };
        let mut lopsided = Vec::new();
        for _ in 0..2000 {
            let (a, b) = ((next(20), next(20)), (next(20), next(20)));
            let l = line(a, b);
            for w in l.windows(2) {
                assert!((w[0].0 - w[1].0).abs() <= 1 && (w[0].1 - w[1].1).abs() <= 1);
            }
            let steps: Vec<(i32, i32)> = l
                .windows(2)
                .map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1))
                .collect();
            let n = steps.len();
            let even = (0..n).all(|i| {
                let j = n - 1 - i;
                (n.is_multiple_of(2) && (i == n / 2 - 1 || i == n / 2)) || steps[i] == steps[j]
            });
            if !even {
                lopsided.push((a, b));
            }
        }
        assert!(
            lopsided.is_empty(),
            "{} lopsided, first {:?}",
            lopsided.len(),
            lopsided.first()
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
