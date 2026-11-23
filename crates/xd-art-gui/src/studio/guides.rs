//! Rulers along the canvas, guides dragged out of them, and snapping to the guides.
//!
//! Guides lie on pixel edges. Pressing on the top ruler grabs the vertical guide marked
//! there or pulls out a new horizontal one; the left ruler does the same the other way
//! round. A guide let go of over a ruler is removed. The pixel grid needs no snapping:
//! every tool already works in whole pixels.

use gpui::{AnyElement, Bounds, Context, Pixels, Window, canvas, div, prelude::*, px};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::canvas::Camera;
use super::panels::Drag;

/// How thick the rulers are, in logical pixels.
pub const RULER: f32 = 16.0;

/// The guides of a document, kept in the sprite and saved with it.
pub use xd_art_doc::guide::Guides;

/// `at` snapped to the guides and to the grid's lines, each within `reach`; on each
/// axis the nearer of the two wins. Like a guide, a grid line pulls the pointer onto
/// the pixel beside it on the pointer's side, so a drag from one crossing to the next
/// covers exactly one cell.
#[must_use]
pub fn snap_both(
    g: &Guides,
    grid: Option<xd_art_doc::guide::Grid>,
    at: (f32, f32),
    reach: f32,
) -> (f32, f32) {
    let by_guides = snap(g, at, reach);
    let Some(grid) = grid else {
        return by_guides;
    };
    let line = xd_art_paint::snap::to_grid(at, grid.cell, grid.offset, reach);
    let beside = |v: f32, l: f32| {
        if l == v {
            v
        } else if v < l {
            l - 0.5
        } else {
            l + 0.5
        }
    };
    let by_grid = (beside(at.0, line.0), beside(at.1, line.1));
    let pick = |v: f32, a: f32, b: f32| {
        let (da, db) = ((a - v).abs(), (b - v).abs());
        match (a != v, b != v) {
            (true, true) => {
                if da <= db {
                    a
                } else {
                    b
                }
            }
            (true, false) => a,
            (false, _) => b,
        }
    };
    (
        pick(at.0, by_guides.0, by_grid.0),
        pick(at.1, by_guides.1, by_grid.1),
    )
}

/// The guide in `list` within `reach` of `v`, the nearest one.
#[must_use]
pub fn nearest(list: &[i32], v: f32, reach: f32) -> Option<usize> {
    list.iter()
        .enumerate()
        .map(|(i, &g)| (i, (g as f32 - v).abs()))
        .filter(|&(_, d)| d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

fn snap_axis(list: &[i32], v: f32, reach: f32) -> f32 {
    match nearest(list, v, reach) {
        // Into the pixel on the pointer's side of the edge.
        Some(i) if v >= list[i] as f32 => list[i] as f32 + 0.5,
        Some(i) => list[i] as f32 - 0.5,
        None => v,
    }
}

/// `at` pulled onto the pixel next to a guide within `reach`, axis by axis.
#[must_use]
pub fn snap(g: &Guides, at: (f32, f32), reach: f32) -> (f32, f32) {
    (snap_axis(&g.x, at.0, reach), snap_axis(&g.y, at.1, reach))
}

/// Sprite pixels between numbered ticks, so that numbers stay at least 48 logical
/// pixels apart.
#[must_use]
pub fn step(zoom: f32) -> i32 {
    [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000]
        .into_iter()
        .find(|&s| s as f32 * zoom >= 48.0)
        .unwrap_or(10_000)
}

/// Numbered ticks along a ruler `length` long whose sprite 0 is at `origin`:
/// `(position on the ruler, sprite coordinate)`.
#[must_use]
pub fn ticks(origin: f32, zoom: f32, length: f32) -> Vec<(f32, i32)> {
    let s = step(zoom);
    let first = ((-origin / zoom) / s as f32).floor() as i32 * s;
    (0..)
        .map(|i| first + i * s)
        .map(|v| (origin + v as f32 * zoom, v))
        .take_while(|&(p, _)| p <= length)
        .filter(|&(p, _)| p >= 0.0)
        .collect()
}

impl Studio {
    /// Starts dragging a guide from a ruler: `top` for the top ruler.
    fn grab_guide(&mut self, top: bool, at: (f32, f32), cx: &mut Context<Self>) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let cam = doc.camera;
        let p = cam.to_sprite(at);
        // The top ruler shows vertical guides by their x.
        let (vertical, along) = if top { (true, p.0) } else { (false, p.1) };
        let reach = 4.0 / cam.zoom;
        let index = match nearest(doc.guides.list(vertical), along, reach) {
            Some(i) => i,
            None => {
                // A new guide runs across the ruler it came out of.
                let list = doc.guides.list(!vertical);
                list.push(if top { p.1 } else { p.0 }.round() as i32);
                self.drag = Some(Drag::Guide(!vertical, list.len() - 1));
                cx.notify();
                return;
            }
        };
        self.drag = Some(Drag::Guide(vertical, index));
        cx.notify();
    }

    /// Follows a guide drag to window position `p`.
    pub(crate) fn guide_moved(&mut self, vertical: bool, i: usize, p: gpui::Point<Pixels>) {
        let at = self.local(p);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let s = doc.camera.to_sprite(at);
        if let Some(g) = doc.guides.list(vertical).get_mut(i) {
            *g = if vertical { s.0 } else { s.1 }.round() as i32;
        }
    }

    /// Ends a guide drag at window position `p`, removing the guide over a ruler.
    pub(crate) fn guide_dropped(&mut self, vertical: bool, i: usize, p: gpui::Point<Pixels>) {
        let at = self.local(p);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let off = if vertical { at.0 < 0.0 } else { at.1 < 0.0 };
        let list = doc.guides.list(vertical);
        if off && i < list.len() {
            list.remove(i);
        }
        // The drag worked on the session's copy; the sprite takes it as one step.
        doc.sprite.set_guides(doc.guides.clone());
    }

    /// The pointer snapped to the active document's guides and work grid, when
    /// snapping is on.
    pub(crate) fn snapped(&self, at: (f32, f32)) -> (f32, f32) {
        match self.doc() {
            Some(d) if self.snap => snap_both(&d.guides, d.sprite.grid(), at, 6.0 / d.camera.zoom),
            _ => at,
        }
    }

    /// The canvas with a ruler above and one to the left.
    pub(crate) fn with_rulers(
        &self,
        body: AnyElement,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(doc) = self
            .doc()
            .filter(|_| self.prefs.overlays.shows(super::overlays::Overlay::Rulers))
        else {
            return body;
        };
        let cam = doc.camera;
        let area = self.canvas_bounds.get().size;
        let top = ruler(true, cam, f32::from(area.width), &doc.guides.x, t).on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                let at = s.local(e.position);
                s.grab_guide(true, at, cx);
                cx.stop_propagation();
            }),
        );
        let left = ruler(false, cam, f32::from(area.height), &doc.guides.y, t).on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                let at = s.local(e.position);
                s.grab_guide(false, at, cx);
                cx.stop_propagation();
            }),
        );
        div()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .child(div().size(px(RULER)).flex_none().bg(t.panel))
                    .child(top),
            )
            .child(div().flex_1().min_h(px(0.0)).flex().child(left).child(body))
            .into_any_element()
    }
}

/// One ruler: ticks, numbers and the marks of the guides it holds.
fn ruler(
    top: bool,
    cam: Camera,
    length: f32,
    guides: &[i32],
    t: Palette,
) -> gpui::Stateful<gpui::Div> {
    let origin = if top { cam.origin.0 } else { cam.origin.1 };
    let marks = ticks(origin, cam.zoom, length);
    let minor = (step(cam.zoom) as f32 * cam.zoom / 5.0).max(4.0);
    let guides: Vec<f32> = guides
        .iter()
        .map(|&g| origin + g as f32 * cam.zoom)
        .collect();
    let (tick, mark) = (t.muted, t.guide);
    let painted = marks.clone();
    let lines = canvas(
        |_: Bounds<Pixels>, _: &mut Window, _: &mut gpui::App| {},
        move |b: Bounds<Pixels>, (), window: &mut Window, _| {
            let quad = |window: &mut Window, along: f32, across: f32, size: f32, c: gpui::Rgba| {
                let (at, sz) = if top {
                    (
                        gpui::point(px(along), px(RULER - across)),
                        gpui::size(px(size), px(across)),
                    )
                } else {
                    (
                        gpui::point(px(RULER - across), px(along)),
                        gpui::size(px(across), px(size)),
                    )
                };
                window.paint_quad(gpui::fill(Bounds::new(b.origin + at, sz), c));
            };
            for &(p, _) in &painted {
                quad(window, p, RULER, 1.0, tick);
                for k in 1..5 {
                    quad(window, p + k as f32 * minor, 4.0, 1.0, tick);
                }
            }
            for &g in &guides {
                quad(window, g - 1.0, RULER, 3.0, mark);
            }
        },
    )
    .absolute()
    .size_full();
    let labels = marks.into_iter().map(|(p, v)| {
        let d = div()
            .absolute()
            .text_size(px(9.0))
            .text_color(t.muted)
            .child(v.to_string());
        if top {
            d.left(px(p + 2.0)).top(px(0.0))
        } else {
            d.top(px(p + 1.0)).left(px(2.0))
        }
    });
    div()
        .id(if top { "ruler-top" } else { "ruler-left" })
        .relative()
        .overflow_hidden()
        .flex_none()
        .bg(t.panel)
        .font(theme::ui_font())
        .map(|d| {
            if top {
                d.h(px(RULER)).flex_1()
            } else {
                d.w(px(RULER)).h_full()
            }
        })
        .child(lines)
        .children(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapping_pulls_onto_the_pixel_beside_a_guide() {
        let g = Guides {
            x: vec![8],
            y: vec![],
        };
        assert_eq!(snap(&g, (9.4, 3.2), 2.0), (8.5, 3.2), "right of the edge");
        assert_eq!(snap(&g, (6.9, 3.2), 2.0), (7.5, 3.2), "left of the edge");
        assert_eq!(snap(&g, (12.0, 3.2), 2.0), (12.0, 3.2), "too far");
        assert_eq!(nearest(&[1, 5, 6], 5.8, 1.0), Some(2));
    }

    #[test]
    fn grid_snapping_with_offsets_and_guides() {
        use xd_art_doc::guide::Grid;
        let none = Guides::default();
        let grid = |cell, offset| {
            Some(Grid {
                cell,
                offset,
                ..Grid::default()
            })
        };
        // Lines at 3 + 8k across and -2 + 8k down.
        let g = grid((8, 8), (3, -2));
        assert_eq!(snap_both(&none, g, (10.2, 5.4), 1.0), (10.5, 5.5));
        assert_eq!(snap_both(&none, g, (11.8, 6.6), 1.0), (11.5, 6.5));
        // Below zero the lines continue.
        assert_eq!(snap_both(&none, g, (-5.4, -9.7), 1.0), (-5.5, -9.5));
        // Too far from any line: that axis stays.
        assert_eq!(snap_both(&none, g, (7.0, 2.0), 1.0), (7.0, 2.0));
        // Pressed just inside a cell at both corners, a drag covers that cell: 3 to 10.
        let a = snap_both(&none, g, (3.2, 0.0), 1.0).0.floor() as i32;
        let b = snap_both(&none, g, (10.9, 0.0), 1.0).0.floor() as i32;
        assert_eq!((a, b), (3, 10));
        // From outside, the pixel on that side, as with guides.
        assert_eq!(snap_both(&none, g, (2.8, 0.0), 1.0).0.floor() as i32, 2);
        // With a guide nearer than the grid line, the guide wins on that axis.
        let guide = Guides {
            x: vec![10],
            y: vec![],
        };
        assert_eq!(snap_both(&guide, g, (10.3, 5.4), 1.0), (10.5, 5.5));
        assert_eq!(
            snap_both(&guide, g, (9.4, 5.4), 1.0).0,
            9.5,
            "the guide at 10"
        );
        assert_eq!(snap_both(&guide, None, (9.4, 5.4), 1.0), (9.5, 5.4));
    }

    #[test]
    fn ticks_keep_their_distance() {
        assert_eq!(step(16.0), 5);
        assert_eq!(step(1.0), 50);
        let t = ticks(10.0, 16.0, 200.0);
        assert_eq!(t.first(), Some(&(10.0, 0)));
        assert!(t.windows(2).all(|w| w[1].0 - w[0].0 >= 48.0));
        assert!(ticks(-100.0, 16.0, 200.0).iter().all(|&(p, _)| p >= 0.0));
    }

    #[test]
    fn lists_by_direction() {
        let mut g = Guides::default();
        g.list(true).push(3);
        g.list(false).push(4);
        assert_eq!((g.x.clone(), g.y.clone()), (vec![3], vec![4]));
    }
}
