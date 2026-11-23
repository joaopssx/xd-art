//! Snapping a position to the lines of a grid.
//!
//! A grid's lines run through `offset` and every `cell` from it, on both sides. Each
//! axis snaps on its own to its nearest line, and only when that line is within `reach`,
//! so a point near a vertical line but far from any horizontal one snaps across only.
//! Positions are in sprite pixels with fractions, as the pointer gives them, and may be
//! negative or past the sprite.
//!
//! ```
//! use xd_art_paint::snap::to_grid;
//!
//! assert_eq!(to_grid((9.4, 29.0), (8, 8), (0, 0), 2.0), (8.0, 29.0));
//! assert_eq!(to_grid((-3.5, 1.0), (4, 4), (1, 1), 1.0), (-3.0, 1.0));
//! ```

/// The nearest line to `v` on an axis with lines at `offset + k * cell`.
#[must_use]
pub fn nearest_line(v: f32, cell: u32, offset: i32) -> f32 {
    let c = cell.max(1) as f32;
    let o = offset as f32;
    o + ((v - o) / c).round() * c
}

/// `p` moved to the grid's nearest lines, each axis only when its line is within
/// `reach`.
#[must_use]
pub fn to_grid(p: (f32, f32), cell: (u32, u32), offset: (i32, i32), reach: f32) -> (f32, f32) {
    let axis = |v: f32, c: u32, o: i32| {
        let l = nearest_line(v, c, o);
        if (l - v).abs() <= reach { l } else { v }
    };
    (axis(p.0, cell.0, offset.0), axis(p.1, cell.1, offset.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_to_the_nearest_crossing_on_both_sides_of_zero() {
        // Lines at ..., -8, 0, 8, 16, ...
        assert_eq!(to_grid((6.5, 9.0), (8, 8), (0, 0), 4.0), (8.0, 8.0));
        assert_eq!(to_grid((-6.5, -9.5), (8, 8), (0, 0), 4.0), (-8.0, -8.0));
        assert_eq!(to_grid((-1.0, 3.9), (8, 8), (0, 0), 4.0), (0.0, 0.0));
        // Exactly between two lines goes away from the offset, the way rounding does.
        assert_eq!(nearest_line(4.0, 8, 0), 8.0);
        assert_eq!(nearest_line(-4.0, 8, 0), -8.0);
    }

    #[test]
    fn offsets_move_the_lines() {
        // Lines at 3 + 10k: ..., -7, 3, 13, ...
        assert_eq!(nearest_line(0.0, 10, 3), 3.0);
        assert_eq!(nearest_line(-2.5, 10, 3), -7.0);
        assert_eq!(nearest_line(9.0, 10, 3), 13.0);
        // An offset past a whole cell is the same grid.
        assert_eq!(nearest_line(9.0, 10, 23), 13.0);
        assert_eq!(nearest_line(9.0, 10, -17), 13.0);
        // Different cells and offsets across and down.
        assert_eq!(to_grid((5.0, 5.0), (4, 6), (1, -2), 3.0), (5.0, 4.0));
    }

    #[test]
    fn far_lines_do_not_pull() {
        assert_eq!(to_grid((4.0, 7.5), (8, 8), (0, 0), 1.0), (4.0, 8.0));
        assert_eq!(to_grid((4.0, 4.0), (8, 8), (0, 0), 0.0), (4.0, 4.0));
        assert_eq!(
            to_grid((3.0, 3.0), (0, 0), (0, 0), 0.5),
            (3.0, 3.0),
            "a zero cell counts as 1"
        );
    }
}
