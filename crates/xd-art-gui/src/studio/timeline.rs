//! The timeline: one row per layer (as the layers panel shows them), one column per
//! frame, with tags in a band above the frame numbers. Only the columns in view are
//! built, so a sprite with thousands of frames costs no more than one with ten. The
//! wheel scrolls it sideways; a click picks a frame, or a frame and a layer, and Shift
//! and click marks a range of frames.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, MouseButton, Pixels, Rgba, canvas, div, prelude::*, px};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::layers::rows;
use super::session::Session;

/// Width of a frame column.
pub const CELL: f32 = 22.0;
/// Height of a layer row.
pub const ROW: f32 = 20.0;
/// Width of the layer names on the left.
pub const NAMES: f32 = 110.0;

/// The frames whose columns show, with `scroll` pixels scrolled past and `width`
/// pixels of room, plus one column on each side so scrolling never shows a gap.
#[must_use]
pub fn visible(scroll: f32, width: f32, frames: usize) -> Range<usize> {
    let first = (scroll / CELL).floor().max(0.0) as usize;
    let count = (width / CELL).ceil() as usize + 2;
    first.min(frames)..(first + count).min(frames)
}

/// The furthest the grid scrolls.
#[must_use]
pub fn max_scroll(width: f32, frames: usize) -> f32 {
    (frames as f32 * CELL - width).max(0.0)
}

/// What a grid cell holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// No cel.
    Empty,
    /// A cel of its own.
    Cel,
    /// A cel that shares its image with other frames.
    Linked,
}

/// What the cell of `layer` at `frame` holds.
#[must_use]
pub fn mark(doc: &Session, layer: xd_art_doc::layer::LayerId, frame: usize) -> Mark {
    match doc.sprite.cel(layer, frame) {
        None => Mark::Empty,
        Some(c) if doc.sprite.is_linked(c.image) => Mark::Linked,
        Some(_) => Mark::Cel,
    }
}

/// The frames marked by a press on `frame`: from the anchor with Shift, or just it.
#[must_use]
pub fn pick(anchor: Option<usize>, frame: usize, shift: bool) -> (usize, usize) {
    match anchor {
        Some(a) if shift => (a.min(frame), a.max(frame)),
        _ => (frame, frame),
    }
}

fn rgb(c: [u8; 3]) -> Rgba {
    Rgba {
        r: f32::from(c[0]) / 255.0,
        g: f32::from(c[1]) / 255.0,
        b: f32::from(c[2]) / 255.0,
        a: 1.0,
    }
}

impl Studio {
    /// Shows `frame` and marks frames as [`pick`] says.
    pub(crate) fn go_to_frame(&mut self, frame: usize, shift: bool, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            doc.frames = Some(pick(doc.frame_anchor, frame, shift));
            if !shift || doc.frame_anchor.is_none() {
                doc.frame_anchor = Some(frame);
            }
            doc.frame = frame.min(doc.sprite.frame_count().saturating_sub(1));
            doc.refresh();
        }
        cx.notify();
    }

    fn timeline_scroll(&mut self, e: &gpui::ScrollWheelEvent, cx: &mut Context<Self>) {
        let d = match e.delta {
            gpui::ScrollDelta::Pixels(p) => f32::from(p.x) + f32::from(p.y),
            gpui::ScrollDelta::Lines(l) => (l.x + l.y) * CELL,
        };
        let width = f32::from(self.timeline_bounds.get().size.width) - NAMES;
        if let Some(doc) = self.docs.get_mut(self.active) {
            let max = max_scroll(width, doc.sprite.frame_count());
            doc.timeline_x = (doc.timeline_x - d).clamp(0.0, max);
        }
        cx.notify();
    }

    /// The timeline panel.
    pub(crate) fn timeline_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let bounds: Rc<Cell<Bounds<Pixels>>> = self.timeline_bounds.clone();
        let width = f32::from(bounds.get().size.width) - NAMES;
        let n = doc.sprite.frame_count();
        let cols = visible(doc.timeline_x, width.max(CELL), n);
        let shift = -(doc.timeline_x % CELL);
        let marked = doc.frames.unwrap_or((doc.frame, doc.frame));
        let current = doc.frame;
        let column = |f: usize| {
            div()
                .w(px(CELL))
                .flex_none()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .when(f == current, |d| d.bg(t.elevated))
                .when(
                    f >= marked.0 && f <= marked.1 && marked.0 != marked.1,
                    |d| d.border_b_2().border_color(t.selection),
                )
        };
        // Tags, clipped to the columns in view.
        let tags = doc.sprite.tags().iter().filter_map(|tag| {
            let from = tag.from.max(cols.start);
            let to = tag.to.min(cols.end.saturating_sub(1));
            (from <= to && !cols.is_empty()).then(|| {
                div()
                    .absolute()
                    .left(px((from - cols.start) as f32 * CELL))
                    .w(px((to - from + 1) as f32 * CELL))
                    .h_full()
                    .px_1()
                    .overflow_hidden()
                    .bg(gpui::Hsla {
                        a: 0.55,
                        ..rgb(tag.color).into()
                    })
                    .text_color(t.text)
                    .child(tag.name.clone())
            })
        });
        let header = cols.clone().map(|f| {
            let ms = doc.sprite.frames()[f].duration;
            column(f)
                .id(("frame", f))
                .text_color(if f == current { t.text } else { t.muted })
                .tooltip(Tooltip::text(
                    fill(tr("frame {0}, {1} ms"), &[&(f + 1), &ms]),
                    None,
                    t,
                ))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                        s.go_to_frame(f, e.modifiers.shift, cx);
                    }),
                )
                .child(format!("{}", f + 1))
        });
        let layer_rows = rows(doc);
        let names = layer_rows.iter().map(|r| {
            div()
                .h(px(ROW))
                .px_1()
                .pl(px(4.0 + 10.0 * r.depth as f32))
                .flex()
                .items_center()
                .overflow_hidden()
                .text_color(if r.active { t.text } else { t.muted })
                .when(r.active, |d| d.bg(t.elevated))
                .child(r.name.clone())
        });
        let grid = layer_rows.iter().enumerate().map(|(row, r)| {
            let id = r.id;
            let group = r.group;
            div()
                .h(px(ROW))
                .flex()
                .border_b_1()
                .border_color(t.border)
                .children(cols.clone().map(|f| {
                    let m = if group { Mark::Empty } else { mark(doc, id, f) };
                    let dot = match m {
                        Mark::Empty => None,
                        Mark::Cel => Some(div().size(px(7.0)).rounded_full().bg(t.text)),
                        Mark::Linked => Some(
                            div()
                                .size(px(9.0))
                                .rounded_full()
                                .border_2()
                                .border_color(t.accent),
                        ),
                    };
                    column(f)
                        .id(("cel", row * 1_000_000 + f))
                        .border_r_1()
                        .border_color(t.border)
                        .when(r.active, |d| d.bg(t.elevated))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                                if !group {
                                    s.layer_op(super::layers::Op::Select(id), cx);
                                }
                                s.go_to_frame(f, e.modifiers.shift, cx);
                            }),
                        )
                        .children(dot)
                }))
        });
        let place = {
            let bounds = bounds.clone();
            canvas(
                move |b, window, _| {
                    // The columns were chosen for last frame's width; a new width
                    // needs one more frame.
                    if bounds.get().size.width != b.size.width {
                        window.request_animation_frame();
                    }
                    bounds.set(b);
                },
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
        };
        let strip = |content: gpui::Div| {
            div()
                .flex_1()
                .overflow_hidden()
                .relative()
                .child(content.absolute().left(px(shift)))
        };
        div()
            .id("timeline")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme::size::small())
            .on_scroll_wheel(cx.listener(|s, e: &gpui::ScrollWheelEvent, _, cx| {
                s.timeline_scroll(e, cx);
            }))
            .child(place)
            .child(
                div()
                    .h(px(14.0))
                    .flex()
                    .child(div().w(px(NAMES)).flex_none())
                    .child(strip(
                        div()
                            .relative()
                            .h_full()
                            .w(px(cols.len() as f32 * CELL))
                            .children(tags),
                    )),
            )
            .child(
                div()
                    .h(px(18.0))
                    .flex()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .w(px(NAMES))
                            .flex_none()
                            .px_1()
                            .text_color(t.muted)
                            .child(fill(tr("{0} frames"), &[&n])),
                    )
                    .child(strip(div().h_full().flex().children(header))),
            )
            .child(
                div()
                    .id("timeline-rows")
                    .flex_1()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .child(div().w(px(NAMES)).flex_none().children(names))
                            .child(strip(div().flex().flex_col().children(grid))),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;
    use xd_art_doc::image::Rect;

    #[test]
    fn only_columns_in_view_are_built() {
        assert_eq!(visible(0.0, 100.0, 10_000), 0..7);
        assert_eq!(visible(CELL * 500.5, 100.0, 10_000), 500..507);
        assert_eq!(visible(0.0, 100.0, 3), 0..3);
        assert_eq!(visible(CELL * 9999.0, 100.0, 10_000), 9999..10_000);
        assert_eq!(max_scroll(100.0, 2), 0.0);
        assert_eq!(max_scroll(100.0, 100), 100.0 * CELL - 100.0);
    }

    #[test]
    fn marks_tell_cels_and_links_apart() {
        let mut d = Session::blank(4, 4, ColorMode::Rgba, 1).unwrap();
        let l = d.layer.unwrap();
        d.sprite.add_frame(1);
        d.sprite.add_frame(2);
        d.sprite.begin("x");
        d.sprite.ensure_cel(l, 0, Rect::new(0, 0, 1, 1)).unwrap();
        d.sprite.commit();
        d.sprite.link_cel(l, 0, 2).unwrap();
        assert_eq!(mark(&d, l, 0), Mark::Linked);
        assert_eq!(mark(&d, l, 1), Mark::Empty);
        assert_eq!(mark(&d, l, 2), Mark::Linked);
        d.sprite.unlink_cel(l, 2).unwrap();
        assert_eq!(mark(&d, l, 0), Mark::Cel);
    }

    #[test]
    fn shift_marks_a_range_from_the_anchor() {
        assert_eq!(pick(Some(5), 2, true), (2, 5));
        assert_eq!(pick(Some(5), 2, false), (2, 2));
        assert_eq!(pick(None, 7, true), (7, 7));
    }
}
