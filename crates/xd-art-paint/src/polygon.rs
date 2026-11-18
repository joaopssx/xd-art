//! Polygons and freehand contours.
//!
//! A polygon is a list of corners joined by lines, the last back to the first. Filling
//! looks at pixel centers with one of two rules ([`Rule`]): even-odd, where a pixel is
//! inside when a ray from its center crosses the outline an odd number of times, or
//! nonzero, where it is inside when the outline winds around it at all. They differ
//! only where the outline crosses itself: the middle of a star drawn in one stroke is
//! empty with even-odd and full with nonzero. The outline is always part of the result,
//! so a filled shape is never smaller than the outlined one. A freehand contour is the
//! same thing with one corner per pointer position.

use crate::line::line;

/// Which pixels a filled polygon covers where its outline crosses itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rule {
    /// Inside when a ray crosses the outline an odd number of times.
    #[default]
    EvenOdd,
    /// Inside when the outline winds around the pixel at all.
    NonZero,
}

/// The pixels of the closed polygon through `corners`, outlined or filled with the
/// even-odd rule.
///
/// ```
/// use xd_art_paint::polygon::polygon;
/// let tri = polygon(&[(0, 0), (4, 0), (0, 4)], true);
/// assert_eq!(tri.len(), 15);
/// ```
#[must_use]
pub fn polygon(corners: &[(i32, i32)], filled: bool) -> Vec<(i32, i32)> {
    polygon_with(corners, filled, Rule::EvenOdd)
}

/// The pixels of the closed polygon through `corners`, outlined or filled by `rule`.
#[must_use]
pub fn polygon_with(corners: &[(i32, i32)], filled: bool, rule: Rule) -> Vec<(i32, i32)> {
    let Some(&first) = corners.first() else {
        return Vec::new();
    };
    let mut out: Vec<(i32, i32)> = Vec::new();
    for (i, &a) in corners.iter().enumerate() {
        let b = corners.get(i + 1).copied().unwrap_or(first);
        out.extend(line(a, b));
    }
    if filled && corners.len() >= 3 {
        let ys = corners.iter().map(|c| c.1);
        let (top, bottom) = (ys.clone().min().unwrap_or(0), ys.max().unwrap_or(0));
        for y in top..=bottom {
            let cy = f64::from(y);
            // Where each edge crosses the row, and which way it goes.
            let mut xs: Vec<(f64, i32)> = Vec::new();
            for (i, &(x0, y0)) in corners.iter().enumerate() {
                let (x1, y1) = corners.get(i + 1).copied().unwrap_or(first);
                let (y0f, y1f) = (f64::from(y0), f64::from(y1));
                // Half open in y, so a corner on the scanline is counted once.
                if (y0f <= cy) != (y1f <= cy) {
                    let t = (cy - y0f) / (y1f - y0f);
                    let up = if y1 > y0 { 1 } else { -1 };
                    xs.push((f64::from(x0) + t * f64::from(x1 - x0), up));
                }
            }
            xs.sort_by(|a, b| a.0.total_cmp(&b.0));
            // Walk the crossings left to right, filling between two of them while inside.
            let mut winding = 0;
            for pair in xs.windows(2) {
                winding += pair[0].1;
                let inside = match rule {
                    Rule::EvenOdd => winding % 2 != 0,
                    Rule::NonZero => winding != 0,
                };
                if inside {
                    let (l, r) = (pair[0].0.ceil() as i32, pair[1].0.floor() as i32);
                    out.extend((l..=r).map(|x| (x, y)));
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// The corner of `corners` within `radius` pixels of `p`, for picking one up to move
/// it, or for closing the polygon by clicking its first corner.
#[must_use]
pub fn hit(corners: &[(i32, i32)], p: (i32, i32), radius: i32) -> Option<usize> {
    corners
        .iter()
        .position(|c| (c.0 - p.0).abs() <= radius && (c.1 - p.1).abs() <= radius)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(px: &[(i32, i32)], w: i32, h: i32) -> Vec<String> {
        (0..h)
            .map(|y| {
                (0..w)
                    .map(|x| if px.contains(&(x, y)) { '#' } else { '.' })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_two_rules_differ_inside_a_star() {
        // A five-pointed star drawn in one go: its middle is wound round twice.
        let star = [(10, 0), (16, 19), (0, 7), (20, 7), (4, 19)];
        let eo = polygon_with(&star, true, Rule::EvenOdd);
        let nz = polygon_with(&star, true, Rule::NonZero);
        assert!(!eo.contains(&(10, 10)), "even-odd leaves the middle empty");
        assert!(nz.contains(&(10, 10)), "nonzero fills it");
        // The points of the star are in both.
        assert!(eo.contains(&(10, 3)) && nz.contains(&(10, 3)));
        assert!(
            eo.iter().all(|p| nz.contains(p)),
            "nonzero covers everything even-odd does"
        );
        // A shape that does not cross itself fills the same either way.
        let tri = [(0, 0), (9, 2), (3, 8)];
        assert_eq!(
            polygon_with(&tri, true, Rule::EvenOdd),
            polygon_with(&tri, true, Rule::NonZero)
        );
        assert_eq!(polygon(&tri, true), polygon_with(&tri, true, Rule::EvenOdd));
    }

    #[test]
    fn outlines_close_back_to_the_start() {
        let px = polygon(&[(0, 0), (4, 0), (4, 3)], false);
        assert_eq!(draw(&px, 5, 4), ["#####", ".#..#", "..###", "....#"]);
    }

    #[test]
    fn fills_follow_even_odd() {
        // A U shape: the notch stays empty.
        let u = [
            (0, 0),
            (2, 0),
            (2, 3),
            (4, 3),
            (4, 0),
            (6, 0),
            (6, 5),
            (0, 5),
        ];
        assert_eq!(
            draw(&polygon(&u, true), 7, 6),
            [
                "###.###", "###.###", "###.###", "#######", "#######", "#######"
            ]
        );
    }

    #[test]
    fn freehand_contours_fill_too() {
        // A rough circle drawn as a path of pointer positions.
        let path: Vec<(i32, i32)> = (0..24)
            .map(|i| {
                let a = f64::from(i) * std::f64::consts::TAU / 24.0;
                (
                    (6.0 + 5.0 * a.cos()).round() as i32,
                    (6.0 + 5.0 * a.sin()).round() as i32,
                )
            })
            .collect();
        let px = polygon(&path, true);
        assert!(px.contains(&(6, 6)));
        assert!(!px.contains(&(0, 0)));
        assert!(px.len() > 70 && px.len() < 100, "{}", px.len());
    }

    #[test]
    fn degenerate_polygons() {
        assert!(polygon(&[], true).is_empty());
        assert_eq!(polygon(&[(2, 2)], true), [(2, 2)]);
        assert_eq!(polygon(&[(0, 0), (3, 0)], true).len(), 4);
    }

    #[test]
    fn hits() {
        let c = [(0, 0), (10, 10)];
        assert_eq!(hit(&c, (9, 11), 2), Some(1));
        assert_eq!(hit(&c, (5, 5), 2), None);
    }
}
