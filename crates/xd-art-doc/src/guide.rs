//! Guides and the work grid: lines to draw against, saved with the document.
//!
//! Neither changes a pixel. They are part of the document so that a tileset keeps its
//! grid and a layout its guides from one session to the next, and each change is an
//! undo step like any other.

use crate::color::Rgba;
use crate::sprite::Sprite;

/// Lines along pixel edges.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Guides {
    /// Vertical guides, by their x.
    pub x: Vec<i32>,
    /// Horizontal guides, by their y.
    pub y: Vec<i32>,
}

impl Guides {
    /// The vertical (`true`) or horizontal guides.
    pub fn list(&mut self, vertical: bool) -> &mut Vec<i32> {
        if vertical { &mut self.x } else { &mut self.y }
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.x.is_empty() && self.y.is_empty()
    }
}

/// A grid of cells to work against: tiles, sprite cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Grid {
    /// Width and height of a cell, at least 1.
    pub cell: (u32, u32),
    /// Where the lines start: a line runs through `offset` and every cell from it.
    pub offset: (i32, i32),
    /// The lines' color; its alpha is their opacity.
    pub color: Rgba,
    /// Fade the lines out when the zoom makes cells small.
    pub auto: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            cell: (16, 16),
            offset: (0, 0),
            color: [255, 255, 255, 96],
            auto: true,
        }
    }
}

impl Sprite {
    /// The guides.
    #[must_use]
    pub fn guides(&self) -> &Guides {
        &self.s.guides
    }

    /// Replaces the guides, as one undo step.
    pub fn set_guides(&mut self, guides: Guides) {
        if guides != self.s.guides {
            self.change("guides", |this| this.s.guides = guides);
        }
    }

    /// The work grid, when there is one.
    #[must_use]
    pub fn grid(&self) -> Option<Grid> {
        self.s.grid
    }

    /// Sets or clears the work grid, as one undo step. Cell sides of 0 count as 1.
    pub fn set_grid(&mut self, grid: Option<Grid>) {
        let grid = grid.map(|g| Grid {
            cell: (g.cell.0.max(1), g.cell.1.max(1)),
            ..g
        });
        if grid != self.s.grid {
            self.change("grid", |this| this.s.grid = grid);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::ColorMode;

    #[test]
    fn guides_and_grid_are_undo_steps() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let steps = s.history().done().count();
        s.set_guides(Guides {
            x: vec![3],
            y: vec![],
        });
        s.set_guides(s.guides().clone());
        assert_eq!(
            s.history().done().count(),
            steps + 1,
            "no step for no change"
        );
        s.set_grid(Some(Grid {
            cell: (0, 8),
            ..Grid::default()
        }));
        assert_eq!(s.grid().map(|g| g.cell), Some((1, 8)));
        s.undo();
        assert_eq!(s.grid(), None);
        s.undo();
        assert!(s.guides().is_empty());
    }
}
