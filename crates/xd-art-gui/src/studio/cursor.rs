//! The brush under the pointer: the outline of what one dab would cover, drawn with
//! the same two-color dashes as the selection so it shows on any color.

use gpui::Context;
use xd_art_paint::brush::Mask;

use super::Studio;
use super::session::Segment;

/// The outline of `m` placed for a dab at `at`, as unit edges in sprite pixels.
#[must_use]
pub fn outline(m: &Mask, at: (i32, i32)) -> Vec<Segment> {
    let (w, h) = (m.w as i32, m.h as i32);
    let on = |x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && m.on[(y * w + x) as usize];
    let (ox, oy) = (at.0 - m.cx, at.1 - m.cy);
    let mut out = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if !on(x, y) {
                continue;
            }
            let (px, py) = (ox + x, oy + y);
            if !on(x, y - 1) {
                out.push(((px, py), (px + 1, py)));
            }
            if !on(x, y + 1) {
                out.push(((px, py + 1), (px + 1, py + 1)));
            }
            if !on(x - 1, y) {
                out.push(((px, py), (px, py + 1)));
            }
            if !on(x + 1, y) {
                out.push(((px + 1, py), (px + 1, py + 1)));
            }
        }
    }
    out
}

impl Studio {
    /// The sprite pixel under the pointer, when it is over the canvas of a document.
    pub(crate) fn pixel_under_pointer(&self) -> Option<(i32, i32)> {
        let doc = self.doc()?;
        if !self.canvas_bounds.get().contains(&self.last_pointer) {
            return None;
        }
        Some(doc.camera.pixel(self.local(self.last_pointer)))
    }

    /// Redraws when the pixel under the pointer changes.
    pub(crate) fn track_hover(&mut self, cx: &mut Context<Self>) {
        let now = self.pixel_under_pointer();
        if now != self.hover {
            self.hover = now;
            cx.notify();
        }
    }

    /// The brush outline to draw, if the tool in hand uses the brush.
    pub(crate) fn brush_outline(&self) -> Vec<Segment> {
        match self.hover {
            Some(at) if self.tools.tool.uses_brush() && !self.space && self.pan.is_none() => {
                outline(&self.tools.brush.mask(), at)
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_paint::brush::{Brush, Shape};

    #[test]
    fn one_pixel_has_four_edges_around_it() {
        let m = Brush::default().mask();
        let mut e = outline(&m, (3, 5));
        e.sort_unstable();
        assert_eq!(
            e,
            vec![
                ((3, 5), (3, 6)),
                ((3, 5), (4, 5)),
                ((3, 6), (4, 6)),
                ((4, 5), (4, 6)),
            ]
        );
    }

    #[test]
    fn a_square_is_outlined_on_its_border_only() {
        let m = Brush {
            shape: Shape::Square,
            size: 3,
        }
        .mask();
        let e = outline(&m, (0, 0));
        // Three unit edges per side, none inside.
        assert_eq!(e.len(), 12);
        let border = |v: i32| v == -1 || v == 2;
        assert!(
            e.iter()
                .all(|&((x0, y0), (x1, y1))| (x0 == x1 && border(x0)) || (y0 == y1 && border(y0)))
        );
    }

    #[test]
    fn the_outline_follows_a_custom_shape() {
        // An L: two on the top row, one below the left one.
        let m = Mask::custom(2, 2, vec![true, true, true, false]);
        assert_eq!(outline(&m, (0, 0)).len(), 8);
    }
}
