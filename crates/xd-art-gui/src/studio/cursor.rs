//! The brush under the pointer: the outline of what one dab would cover, drawn with
//! the same two-color dashes as the selection so it shows on any color. Also the loupe:
//! the pixels around the pointer, enlarged, while picking a color.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::color::{self, Rgba};
use xd_art_doc::image::Image;
use xd_art_paint::brush::Mask;
use xd_art_ui::theme::{self, Palette};

/// Pixels on a side of the loupe; odd, so the picked pixel is in the middle.
pub const LOUPE: i32 = 9;

/// The `LOUPE` by `LOUPE` pixels of `img` around `at`, row by row, `None` outside it.
#[must_use]
pub fn loupe(img: &Image, at: (i32, i32)) -> Vec<Option<Rgba>> {
    let r = LOUPE / 2;
    (at.1 - r..=at.1 + r)
        .flat_map(|y| (at.0 - r..=at.0 + r).map(move |x| (x, y)))
        .map(|(x, y)| img.get(x, y).map(color::unpack))
        .collect()
}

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

/// The mark for selection mode `op`, or `None` for replacing.
#[must_use]
pub fn mode_symbol(op: xd_art_doc::selection::Op) -> Option<&'static str> {
    use xd_art_doc::selection::Op;
    match op {
        Op::Replace => None,
        Op::Add => Some("+"),
        Op::Subtract => Some("-"),
        Op::Intersect => Some("x"),
    }
}

/// `segs` moved by `at`.
#[must_use]
pub fn moved(segs: &[Segment], at: (i32, i32)) -> Vec<Segment> {
    segs.iter()
        .map(|&((x0, y0), (x1, y1))| ((x0 + at.0, y0 + at.1), (x1 + at.0, y1 + at.1)))
        .collect()
}

impl Studio {
    /// Whether a press now would pick a color: the picker, or Alt held with a tool
    /// that picks with Alt.
    pub(crate) fn picking(&self) -> bool {
        let t = self.tools.tool;
        t == super::tool::Tool::Picker || (self.alt_held && t.picks_with_alt())
    }

    /// The loupe for the canvas corner, while picking over the sprite.
    pub(crate) fn loupe_view(&self, t: Palette) -> Option<AnyElement> {
        const CELL: f32 = 10.0;
        if !self.picking() || self.space {
            return None;
        }
        let at = self.hover?;
        let doc = self.doc()?;
        let cells = loupe(doc.view.image(), at);
        let mid = (LOUPE * LOUPE / 2) as usize;
        let rows = cells.chunks(LOUPE as usize).enumerate().map(|(row, line)| {
            div()
                .flex()
                .children(line.iter().enumerate().map(|(col, c)| {
                    let fill = c.map_or(t.canvas, |c| gpui::rgba(u32::from_be_bytes(c)));
                    div()
                        .size(px(CELL))
                        .bg(fill)
                        .when(row * LOUPE as usize + col == mid, |d| {
                            d.border_1().border_color(t.text)
                        })
                }))
        });
        let seen = cells[mid].map_or_else(String::new, |c| {
            format!("#{:02x}{:02x}{:02x} {}", c[0], c[1], c[2], c[3])
        });
        Some(
            div()
                .absolute()
                .top(px(8.0))
                .right(px(8.0))
                .p_1()
                .rounded(px(4.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(xd_art_ui::theme::size::small())
                .text_color(t.muted)
                .child(div().border_1().border_color(t.border).children(rows))
                .child(div().font(xd_art_ui::theme::number_font()).child(seen))
                .into_any_element(),
        )
    }

    /// The mark beside the pointer saying how a selection tool will combine: `+` adds,
    /// `-` takes away, `x` keeps the overlap; nothing when it replaces. It follows Shift
    /// and Alt as they are held, and the tool's own mode otherwise.
    pub(crate) fn mode_mark(&self, t: Palette) -> Option<AnyElement> {
        use super::tool::Tool;
        use xd_art_doc::selection::Op;
        if !matches!(
            self.tools.tool,
            Tool::SelectRect | Tool::SelectEllipse | Tool::Lasso | Tool::Wand
        ) {
            return None;
        }
        self.hover?;
        let op = match (self.shift_held, self.alt_held) {
            (true, true) => Op::Intersect,
            (true, false) => Op::Add,
            (false, true) => Op::Subtract,
            (false, false) => self.tools.select_op,
        };
        let mark = mode_symbol(op)?;
        let (x, y) = self.local(self.last_pointer);
        Some(
            div()
                .absolute()
                .left(px(x + 12.0))
                .top(px(y + 10.0))
                .px(px(3.0))
                .rounded(px(2.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .text_color(t.text)
                .font(theme::number_font())
                .child(mark)
                .into_any_element(),
        )
    }

    /// The numbers of the grid cells in view, over the canvas, while the box selection
    /// takes whole cells; left out when the cells are too small on screen to read or
    /// there are too many.
    pub(crate) fn cell_numbers(&self, t: Palette) -> Option<AnyElement> {
        let n = self.tools.select_cells;
        if n == 0 || self.tools.tool != super::tool::Tool::SelectRect {
            return None;
        }
        let doc = self.doc()?;
        let cam = doc.camera;
        let side = n as f32 * cam.zoom;
        if side < 24.0 {
            return None;
        }
        let size = doc.sprite.size();
        let view = self.canvas_bounds.get().size;
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let cols = size.0.div_ceil(n);
        let rows = size.1.div_ceil(n);
        let first = |origin: f32| ((-origin) / side).floor().max(0.0) as u32;
        let (c0, r0) = (first(cam.origin.0), first(cam.origin.1));
        let (c1, r1) = (
            (c0 + (vw / side).ceil() as u32 + 1).min(cols),
            (r0 + (vh / side).ceil() as u32 + 1).min(rows),
        );
        if (c1 - c0) * (r1 - r0) > 400 {
            return None;
        }
        let labels = (r0..r1)
            .flat_map(|r| (c0..c1).map(move |c| (c, r)))
            .map(|(c, r)| {
                div()
                    .absolute()
                    .left(px(cam.origin.0 + c as f32 * side + 2.0))
                    .top(px(cam.origin.1 + r as f32 * side + 1.0))
                    .px(px(2.0))
                    .rounded(px(2.0))
                    .bg(t.panel)
                    .text_size(theme::size::small())
                    .text_color(t.muted)
                    .font(theme::number_font())
                    .child(format!("{}", r * cols + c))
            });
        Some(
            div()
                .absolute()
                .size_full()
                .children(labels)
                .into_any_element(),
        )
    }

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

    /// The brush outline to draw, if the tool in hand uses the brush. The outline is
    /// worked out once per brush, at the origin, and only moved to the pointer here, so
    /// a redraw does not rebuild the brush's mask.
    pub(crate) fn brush_outline(&self) -> Vec<Segment> {
        match self.hover {
            Some(at) if self.tools.tool.uses_brush() && !self.space && self.pan.is_none() => {
                let mut cache = self.outline_cache.borrow_mut();
                if cache.as_ref().is_none_or(|(b, _)| *b != self.tools.brush) {
                    let segs = outline(&self.tools.brush.mask(), (0, 0));
                    *cache = Some((self.tools.brush.clone(), segs));
                }
                cache
                    .as_ref()
                    .map_or_else(Vec::new, |(_, segs)| moved(segs, at))
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn mode_marks_match_the_modifiers() {
        use crate::studio::input::Pointer;
        use crate::studio::selecting::op;
        use xd_art_doc::selection::Op;
        let p = |shift, alt| Pointer {
            shift,
            alt,
            ..Pointer::default()
        };
        assert_eq!(mode_symbol(op(&p(false, false), Op::Replace)), None);
        assert_eq!(mode_symbol(op(&p(true, false), Op::Replace)), Some("+"));
        assert_eq!(mode_symbol(op(&p(false, true), Op::Replace)), Some("-"));
        assert_eq!(mode_symbol(op(&p(true, true), Op::Replace)), Some("x"));
        assert_eq!(
            mode_symbol(op(&p(false, false), Op::Subtract)),
            Some("-"),
            "the sticky mode"
        );
    }

    /// The cursor outline against what a dab really draws: for every shape and size up
    /// to 16, the edge of the drawn pixels is the outline, and the pixel under the
    /// pointer is always drawn, even for even sizes.
    #[test]
    fn the_cursor_outline_is_the_edge_of_a_real_dab() {
        use std::collections::HashSet;
        use xd_art_paint::brush::{Brush, Shape};
        use xd_art_paint::stroke::{Options, Stroke};
        let at = (12, 12);
        for shape in [
            Shape::Circle,
            Shape::Square,
            Shape::Line { angle: 45 },
            Shape::Line { angle: 0 },
        ] {
            for size in 1..=16 {
                let brush = Brush {
                    shape: shape.clone(),
                    size,
                };
                let mut s =
                    xd_art_doc::sprite::Sprite::new(24, 24, xd_art_doc::color::ColorMode::Indexed)
                        .unwrap();
                let l = s.image_layers()[0];
                let opts = Options {
                    brush: brush.clone(),
                    color: 1,
                    ..Options::default()
                };
                let mut st = Stroke::begin(&mut s, l, 0, &opts, "dab").unwrap();
                st.to(&mut s, at);
                st.end(&mut s);
                let c = *s.cel(l, 0).unwrap();
                let img = s.cel_image(l, 0).unwrap();
                let drawn: HashSet<(i32, i32)> = (0..24)
                    .flat_map(|y| (0..24).map(move |x| (x, y)))
                    .filter(|&(x, y)| img.get(x - c.x, y - c.y) == Some(1))
                    .collect();
                assert!(
                    drawn.contains(&at),
                    "{shape:?} {size}: the pixel under the pointer"
                );
                let mut edges: Vec<Segment> = Vec::new();
                for &(x, y) in &drawn {
                    if !drawn.contains(&(x, y - 1)) {
                        edges.push(((x, y), (x + 1, y)));
                    }
                    if !drawn.contains(&(x, y + 1)) {
                        edges.push(((x, y + 1), (x + 1, y + 1)));
                    }
                    if !drawn.contains(&(x - 1, y)) {
                        edges.push(((x, y), (x, y + 1)));
                    }
                    if !drawn.contains(&(x + 1, y)) {
                        edges.push(((x + 1, y), (x + 1, y + 1)));
                    }
                }
                let mut cursor = outline(&brush.mask(), at);
                edges.sort_unstable();
                cursor.sort_unstable();
                assert_eq!(cursor, edges, "{shape:?} {size}");
            }
        }
    }

    #[test]
    fn a_moved_outline_is_the_outline_there() {
        use xd_art_paint::brush::{Brush, Shape};
        for size in [1, 4, 7, 16] {
            let m = Brush {
                shape: Shape::Circle,
                size,
            }
            .mask();
            assert_eq!(moved(&outline(&m, (0, 0)), (-3, 9)), outline(&m, (-3, 9)));
        }
    }

    #[test]
    fn the_loupe_centers_the_picked_pixel() {
        let mut img = Image::new(3, 3, xd_art_doc::color::ColorMode::Rgba).unwrap();
        img.set(1, 1, color::pack([1, 2, 3, 255]));
        let l = loupe(&img, (1, 1));
        assert_eq!(l.len(), (LOUPE * LOUPE) as usize);
        assert_eq!(l[(LOUPE * LOUPE / 2) as usize], Some([1, 2, 3, 255]));
        // Corner: outside the image is None, inside is the clear pixel.
        let l = loupe(&img, (0, 0));
        assert_eq!(l[0], None);
        assert_eq!(l[(LOUPE * LOUPE / 2) as usize], Some([0, 0, 0, 0]));
    }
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
