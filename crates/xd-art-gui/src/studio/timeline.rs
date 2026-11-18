//! The timeline: one row per layer (as the layers panel shows them), one column per
//! frame, with tags in a band above the frame numbers. Only the columns in view are
//! built, so a sprite with thousands of frames costs no more than one with ten. The
//! wheel scrolls it sideways; a click picks a frame, or a frame and a layer, and Shift
//! and click marks a range of frames. The buttons above work on the marked frames,
//! and a frame number dragged onto another moves that frame there.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, MouseButton, Pixels, Rgba, canvas, div, prelude::*, px};
use xd_art_text::{fill, mark as marked_text, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::cels::{CelDrag, CelOp};
use super::field::Target;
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

/// Whether the cel of `layer` at `frame` shares its pixels with the current cel (the
/// active layer at the shown frame), which is then linked; the current cel itself too.
#[must_use]
pub fn linked_to_current(doc: &Session, layer: xd_art_doc::layer::LayerId, frame: usize) -> bool {
    let Some(current) = doc.layer.and_then(|l| doc.sprite.cel(l, doc.frame)) else {
        return false;
    };
    doc.sprite.is_linked(current.image)
        && doc
            .sprite
            .cel(layer, frame)
            .is_some_and(|c| c.image == current.image)
}

/// The frame (from 0) that "go to frame" text means: a frame number from 1, or `+N`
/// and `-N` frames from `current`. Relative moves wrap like [`step`].
///
/// # Errors
///
/// Not a number, frame 0, or past the last frame; the message says which.
pub fn parse_goto(text: &str, current: usize, count: usize) -> Result<usize, String> {
    let t = text.trim();
    let bad = || xd_art_text::fill(xd_art_text::tr("{0} is not a frame number"), &[&t]);
    if let Some(rest) = t.strip_prefix('+').or_else(|| t.strip_prefix('-')) {
        let n: i64 = rest.trim().parse().map_err(|_| bad())?;
        let by = if t.starts_with('-') { -n } else { n };
        return Ok(step(current, count, by));
    }
    let n: usize = t.parse().map_err(|_| bad())?;
    if n == 0 || n > count {
        return Err(xd_art_text::fill(
            xd_art_text::tr("frames go from 1 to {0}"),
            &[&count],
        ));
    }
    Ok(n - 1)
}

/// The tag `frame` is in: the shortest one holding it, the first on a tie. `None`
/// outside every tag.
#[must_use]
pub fn tag_at(s: &xd_art_doc::sprite::Sprite, frame: usize) -> Option<usize> {
    s.tags()
        .iter()
        .enumerate()
        .filter(|(_, t)| (t.from..=t.to).contains(&frame))
        .min_by_key(|(i, t)| (t.to - t.from, *i))
        .map(|(i, _)| i)
}

/// A step of `by` frames from `frame` inside its tag (see [`tag_at`]), wrapping at the
/// tag's ends; outside every tag, a step over all frames like [`step`].
#[must_use]
pub fn step_in_tag(s: &xd_art_doc::sprite::Sprite, frame: usize, by: i64) -> usize {
    match tag_at(s, frame).map(|i| &s.tags()[i]) {
        Some(t) => t.from + step(frame - t.from, t.to - t.from + 1, by),
        None => step(frame, s.frame_count(), by),
    }
}

/// Where a step of `by` frames from `frame` lands among `count` frames: past either end
/// it wraps around, so the frame after the last is the first.
#[must_use]
pub fn step(frame: usize, count: usize, by: i64) -> usize {
    if count == 0 {
        return 0;
    }
    let n = count as i64;
    (frame as i64 + by).rem_euclid(n) as usize
}

/// What the cell of `layer` at `frame` holds, in words, for its tooltip: the cel's
/// size and place, its opacity when not full, and whether it is linked.
#[must_use]
pub fn cel_text(doc: &Session, layer: xd_art_doc::layer::LayerId, frame: usize) -> Option<String> {
    let s = &doc.sprite;
    let c = s.cel(layer, frame)?;
    let img = s.cel_image(layer, frame)?;
    let mut t = xd_art_text::fill(
        xd_art_text::tr("{0} x {1} at {2}, {3}"),
        &[&img.width(), &img.height(), &c.x, &c.y],
    );
    if c.opacity != 255 {
        t.push_str(&xd_art_text::fill(
            xd_art_text::tr(", opacity {0}"),
            &[&c.opacity],
        ));
    }
    if s.is_linked(c.image) {
        let n = s.cels().filter(|(_, _, o)| o.image == c.image).count();
        t.push_str(&xd_art_text::fill(
            xd_art_text::tr(", linked to {0} cels"),
            &[&(n - 1)],
        ));
    }
    Some(t)
}

/// The frames marked by a press on `frame`: from the anchor with Shift, or just it.
#[must_use]
pub fn pick(anchor: Option<usize>, frame: usize, shift: bool) -> (usize, usize) {
    match anchor {
        Some(a) if shift => (a.min(frame), a.max(frame)),
        _ => (frame, frame),
    }
}

/// A change to frames made from the timeline. Range operations use the marked
/// frames, or the shown frame when none are marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameOp {
    /// An empty frame after the shown one.
    Add,
    /// Copies of the marked frames, after them.
    Duplicate,
    /// Remove the marked frames.
    Remove,
    /// Reverse the order of the marked frames.
    Reverse,
    /// Set the duration of the marked frames, in milliseconds.
    Duration(u16),
    /// Move a frame to another place.
    Move(usize, usize),
}

/// The marked frames, or the shown one.
#[must_use]
pub fn marked(doc: &Session) -> (usize, usize) {
    let last = doc.sprite.frame_count().saturating_sub(1);
    let (a, b) = doc.frames.unwrap_or((doc.frame, doc.frame));
    (a.min(last), b.min(last))
}

/// Applies `op` to `doc`, as one undo step, and shows the frame it is about.
///
/// # Errors
///
/// The sprite refused the change.
pub fn apply(doc: &mut Session, op: FrameOp) -> Result<(), String> {
    let (a, b) = marked(doc);
    let s = &mut doc.sprite;
    let err = |e: xd_art_doc::Error| e.to_string();
    let show = match op {
        FrameOp::Add => s.add_frame(doc.frame + 1),
        FrameOp::Duplicate => {
            s.begin("duplicate frame");
            // Each copy lands right after its frame; going from the last one keeps
            // the indexes of the ones still to copy.
            for f in (a..=b).rev() {
                if let Err(e) = s.duplicate_frame(f) {
                    s.rollback();
                    return Err(err(e));
                }
            }
            s.commit();
            b + 1
        }
        FrameOp::Remove => {
            if b - a + 1 >= s.frame_count() {
                return Err("the last frame stays".into());
            }
            s.begin("remove frame");
            for f in (a..=b).rev() {
                if let Err(e) = s.remove_frame(f) {
                    s.rollback();
                    return Err(err(e));
                }
            }
            s.commit();
            a.min(s.frame_count() - 1)
        }
        FrameOp::Reverse => {
            s.reverse_frames(a..=b).map_err(err)?;
            doc.frame
        }
        FrameOp::Duration(ms) => {
            s.set_duration(a..=b, ms).map_err(err)?;
            doc.frame
        }
        FrameOp::Move(from, to) => {
            if from == to {
                return Ok(());
            }
            // Dragging a frame of the marked range moves the whole range, in order.
            if a < b && (a..=b).contains(&from) {
                if (a..=b).contains(&to) {
                    return Ok(());
                }
                let n = b - a + 1;
                s.begin("move frames");
                let moved = (0..n).try_for_each(|i| {
                    if to < a {
                        s.move_frame(a + i, to + i)
                    } else {
                        s.move_frame(a, to)
                    }
                });
                if let Err(e) = moved {
                    s.rollback();
                    return Err(err(e));
                }
                s.commit();
                if to < a { to } else { to + 1 - n }
            } else {
                s.move_frame(from, to).map_err(err)?;
                to
            }
        }
    };
    doc.frame = show.min(doc.sprite.frame_count() - 1);
    if matches!(op, FrameOp::Add | FrameOp::Remove | FrameOp::Move(..)) {
        doc.frames = None;
        doc.frame_anchor = Some(doc.frame);
    }
    doc.refresh();
    Ok(())
}

/// A frame number being dragged, and how many frames move with it.
#[derive(Clone, Debug)]
pub struct FrameDrag(usize, usize);

impl Render for FrameDrag {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::colors(cx);
        div()
            .px_2()
            .bg(t.elevated)
            .border_1()
            .border_color(t.accent)
            .text_color(t.text)
            .child(if self.1 > 1 {
                xd_art_text::fill(xd_art_text::tr("{0} frames"), &[&self.1])
            } else {
                format!("{}", self.0 + 1)
            })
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
    /// Applies a frame change to the active document and shows any error.
    pub(crate) fn frame_op(&mut self, op: FrameOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            if let Err(e) = apply(doc, op) {
                self.notice = Some(tr(&e).to_owned().into());
            }
        }
        cx.notify();
    }

    /// Moves `by` frames inside the tag of the frame shown (see [`step_in_tag`]).
    /// Stops playback first.
    pub(crate) fn move_in_tag(&mut self, by: i64, cx: &mut Context<Self>) {
        if self.player.playing {
            self.toggle_play(cx);
        }
        let Some(doc) = self.doc() else { return };
        let to = step_in_tag(&doc.sprite, doc.frame, by);
        self.go_to_frame(to, false, cx);
    }

    /// Moves `by` frames (wrapping around), or with `to_end` to the first (`by` < 0) or
    /// last frame. Stops playback first.
    pub(crate) fn move_frame_by(&mut self, by: i64, to_end: bool, cx: &mut Context<Self>) {
        if self.player.playing {
            self.toggle_play(cx);
        }
        let Some(doc) = self.doc() else { return };
        let n = doc.sprite.frame_count();
        let to = match (to_end, by < 0) {
            (true, true) => 0,
            (true, false) => n.saturating_sub(1),
            (false, _) => step(doc.frame, n, by),
        };
        self.go_to_frame(to, false, cx);
    }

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
        let buttons = self.frame_buttons(t, cx);
        let cel_buttons = self.cel_buttons(t, cx);
        let tag_row = self.tag_row(t, cx);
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
        let picked = self.tag_sel;
        let tags = doc.sprite.tags().iter().enumerate().filter_map(|(i, tag)| {
            let from = tag.from.max(cols.start);
            let to = tag.to.min(cols.end.saturating_sub(1));
            (from <= to && !cols.is_empty()).then(|| {
                div()
                    .id(("tag", i))
                    .absolute()
                    .when(picked == Some(i), |d| d.border_1().border_color(t.text))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            // Picking a tag also marks its frames and shows the first.
                            s.tag_sel = Some(i);
                            if let Some(d) = s.docs.get_mut(s.active)
                                && let Some(t) = d.sprite.tags().get(i).cloned()
                            {
                                d.frames = Some((t.from, t.to));
                                d.frame_anchor = Some(t.from);
                                d.frame = t.from;
                                d.refresh();
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                            s.tag_sel = Some(i);
                            s.open_menu(e.position, super::menu::for_tag(i), cx);
                        }),
                    )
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
        // A frame of the marked range drags the whole range along.
        let (ma, mb) = self::marked(doc);
        let dragged = move |f: usize| {
            if ma < mb && (ma..=mb).contains(&f) {
                mb - ma + 1
            } else {
                1
            }
        };
        let section = doc.sprite.loop_section();
        let header = cols.clone().map(|f| {
            let ms = doc.sprite.frames()[f].duration;
            // The loop section is underlined on the frame ruler.
            let looped = section.is_some_and(|(a, b)| (a..=b).contains(&f));
            column(f)
                .id(("frame", f))
                .when(looped, |d| d.border_b_2().border_color(t.accent))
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
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                        let inside = s
                            .doc()
                            .and_then(|d| d.frames)
                            .is_some_and(|(a, b)| (a..=b).contains(&f));
                        if !inside {
                            s.go_to_frame(f, false, cx);
                        }
                        s.open_menu(e.position, super::menu::for_frame(), cx);
                    }),
                )
                .on_drag(FrameDrag(f, dragged(f)), |d, _, _, cx| {
                    cx.new(|_| d.clone())
                })
                .drag_over::<FrameDrag>(move |st, _, _, _| st.border_l_2().border_color(t.accent))
                .on_drop(cx.listener(move |s, d: &FrameDrag, _, cx| {
                    s.frame_op(FrameOp::Move(d.0, f), cx);
                }))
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
                    let with_current = !group && linked_to_current(doc, id, f);
                    let dot = match m {
                        Mark::Empty => None,
                        Mark::Cel => Some(div().size(px(7.0)).rounded_full().bg(t.text)),
                        // Cels sharing the current cel's pixels are filled in.
                        Mark::Linked => Some(
                            div()
                                .size(px(9.0))
                                .rounded_full()
                                .border_2()
                                .border_color(t.accent)
                                .when(with_current, |d| d.bg(t.accent)),
                        ),
                    };
                    let tip = if group { None } else { cel_text(doc, id, f) };
                    column(f)
                        .id(("cel", row * 1_000_000 + f))
                        .when_some(tip, |d, tip| d.tooltip(Tooltip::text(tip, None, t)))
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
                        .when(!group, |d| {
                            d.on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                                    s.layer_op(super::layers::Op::Select(id), cx);
                                    let inside = s
                                        .doc()
                                        .and_then(|d| d.frames)
                                        .is_some_and(|(a, b)| (a..=b).contains(&f));
                                    if !inside {
                                        s.go_to_frame(f, false, cx);
                                    }
                                    s.open_menu(e.position, super::menu::for_cel(), cx);
                                }),
                            )
                        })
                        .when(m != Mark::Empty, |d| {
                            d.on_drag(CelDrag(id, f), |d, _, _, cx| cx.new(|_| d.clone()))
                        })
                        .when(!group, |d| {
                            d.drag_over::<CelDrag>(move |st, _, _, _| st.bg(t.selection))
                                .on_drop(cx.listener(move |s, d: &CelDrag, window, cx| {
                                    // With Alt held the cel is copied, not moved.
                                    let op = if window.modifiers().alt {
                                        CelOp::CopyTo((d.0, d.1), (id, f))
                                    } else {
                                        CelOp::Move((d.0, d.1), (id, f))
                                    };
                                    s.cel_op(op, cx);
                                }))
                        })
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
            .child(buttons)
            .child(cel_buttons)
            .child(tag_row)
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

impl Studio {
    /// The buttons above the timeline.
    fn frame_buttons(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let (a, b) = marked(doc);
        let ms = doc.sprite.frames()[a].duration;
        let play = self.play_buttons(t, cx);
        let button = |id: &'static str, label: &'static str, op: FrameOp| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| s.frame_op(op, cx)))
                .child(tr(label).to_owned())
        };
        let duration = self.field_view(Target::Duration, t).unwrap_or_else(|| {
            let text = ms.to_string();
            div()
                .id("frame-duration")
                .px_1()
                .rounded(px(3.0))
                .font(theme::number_font())
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .tooltip(Tooltip::text(tr("duration of the marked frames"), None, t))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.open_field(Target::Duration, &text, cx);
                }))
                .child(fill(tr("{0} ms"), &[&ms]))
                .into_any_element()
        });
        div()
            .h(px(20.0))
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .border_b_1()
            .border_color(t.border)
            .child(button("frame-add", marked_text("new frame"), FrameOp::Add))
            .child(button(
                "frame-dup",
                marked_text("duplicate"),
                FrameOp::Duplicate,
            ))
            .child(button(
                "frame-remove",
                marked_text("remove"),
                FrameOp::Remove,
            ))
            .child(button(
                "frame-reverse",
                marked_text("reverse"),
                FrameOp::Reverse,
            ))
            .child(div().w(px(8.0)))
            .child(play)
            .child(div().flex_1())
            .child(div().text_color(t.muted).child(if a == b {
                fill(tr("frame {0}"), &[&(a + 1)])
            } else {
                fill(tr("frames {0} to {1}"), &[&(a + 1), &(b + 1)])
            }))
            .child(duration)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn cel_tooltips_say_size_place_and_links() {
        use xd_art_doc::image::Rect;
        let mut d = Session::blank(8, 8, xd_art_doc::color::ColorMode::Rgba, 1).unwrap();
        d.sprite.add_frame(1);
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        d.sprite.ensure_cel(l, 0, Rect::new(2, 3, 4, 1)).unwrap();
        d.sprite.commit();
        assert!(cel_text(&d, l, 1).is_none(), "no cel");
        let t = cel_text(&d, l, 0).unwrap();
        assert!(t.starts_with("4 x 1 at 2, 3"), "{t}");
        d.sprite.link_cel(l, 0, 1).unwrap();
        d.sprite.set_cel_opacity(l, 0, 100);
        let t = cel_text(&d, l, 0).unwrap();
        assert!(
            t.contains("opacity 100") && t.contains("linked to 1 cels"),
            "{t}"
        );
    }

    #[test]
    fn steps_inside_a_tag_wrap_at_its_ends() {
        use xd_art_doc::tag::{Direction, Tag};
        let mut s =
            xd_art_doc::sprite::Sprite::new(1, 1, xd_art_doc::color::ColorMode::Rgba).unwrap();
        for f in 0..7 {
            s.add_frame(f);
        }
        let tag = |name: &str, from, to| Tag {
            name: name.into(),
            from,
            to,
            color: [0; 3],
            direction: Direction::Forward,
            repeat: 0,
        };
        s.add_tag(tag("all", 0, 7)).unwrap();
        s.add_tag(tag("walk", 2, 4)).unwrap();
        assert_eq!(tag_at(&s, 3), Some(1), "the shorter tag wins");
        assert_eq!(tag_at(&s, 6), Some(0));
        assert_eq!(step_in_tag(&s, 4, 1), 2, "wraps inside walk");
        assert_eq!(step_in_tag(&s, 2, -1), 4);
        assert_eq!(step_in_tag(&s, 6, 1), 7);
        assert_eq!(step_in_tag(&s, 7, 1), 0, "wraps inside all");
    }

    #[test]
    fn go_to_frame_text_is_checked() {
        assert_eq!(parse_goto("3", 0, 8), Ok(2));
        assert_eq!(parse_goto(" 8 ", 0, 8), Ok(7));
        assert_eq!(parse_goto("+2", 5, 8), Ok(7));
        assert_eq!(parse_goto("+3", 6, 8), Ok(1), "wraps");
        assert_eq!(parse_goto("-1", 0, 8), Ok(7));
        assert_eq!(parse_goto("- 2", 4, 8), Ok(2));
        assert!(parse_goto("0", 0, 8).unwrap_err().contains("1 to 8"));
        assert!(parse_goto("9", 0, 8).is_err());
        assert!(parse_goto("abc", 0, 8).unwrap_err().contains("abc"));
        assert!(parse_goto("+x", 0, 8).is_err());
        assert!(parse_goto("", 0, 8).is_err());
    }

    #[test]
    fn steps_wrap_around_both_ends() {
        assert_eq!(step(0, 4, 1), 1);
        assert_eq!(step(3, 4, 1), 0, "after the last comes the first");
        assert_eq!(step(0, 4, -1), 3, "before the first comes the last");
        assert_eq!(step(1, 4, -9), 0);
        assert_eq!(step(0, 1, 5), 0);
        assert_eq!(step(0, 0, 1), 0);
    }

    #[test]
    fn dragging_a_marked_frame_moves_the_range() {
        use xd_art_doc::color::ColorMode;
        let mut d = Session::blank(2, 2, ColorMode::Rgba, 1).unwrap();
        for f in 0..5 {
            d.sprite.add_frame(f);
            d.sprite.set_duration(f..=f, 100 + f as u16).unwrap();
        }
        d.sprite.set_duration(5..=5, 105).unwrap();
        let order = |d: &Session| {
            d.sprite
                .frames()
                .iter()
                .map(|f| f.duration - 100)
                .collect::<Vec<_>>()
        };
        d.frames = Some((1, 2));
        apply(&mut d, FrameOp::Move(2, 4)).unwrap();
        assert_eq!(order(&d), [0, 3, 4, 1, 2, 5], "1 and 2 end at 4");
        assert_eq!(d.frame, 3);
        d.sprite.undo();
        assert_eq!(order(&d), [0, 1, 2, 3, 4, 5], "one step");
        d.frames = Some((3, 4));
        apply(&mut d, FrameOp::Move(3, 0)).unwrap();
        assert_eq!(order(&d), [3, 4, 0, 1, 2, 5]);
    }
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
        d.layer = Some(l);
        d.frame = 0;
        assert!(linked_to_current(&d, l, 0), "the current cel itself");
        assert!(
            (0..d.sprite.frame_count())
                .filter(|&f| linked_to_current(&d, l, f))
                .count()
                >= 2
        );
        assert_eq!(mark(&d, l, 1), Mark::Empty);
        assert_eq!(mark(&d, l, 2), Mark::Linked);
        d.sprite.unlink_cel(l, 2).unwrap();
        assert_eq!(mark(&d, l, 0), Mark::Cel);
    }

    fn frames(n: usize) -> Session {
        let mut d = Session::blank(2, 2, ColorMode::Rgba, 1).unwrap();
        for _ in 1..n {
            d.sprite.add_frame(1);
        }
        for f in 0..n {
            d.sprite.set_duration(f..=f, 100 + f as u16).unwrap();
        }
        d
    }

    fn durations(d: &Session) -> Vec<u16> {
        d.sprite.frames().iter().map(|f| f.duration).collect()
    }

    #[test]
    fn frame_operations_on_the_marked_range() {
        let mut d = frames(4);
        d.frames = Some((1, 2));
        apply(&mut d, FrameOp::Reverse).unwrap();
        assert_eq!(durations(&d), [100, 102, 101, 103]);
        apply(&mut d, FrameOp::Duplicate).unwrap();
        assert_eq!(durations(&d), [100, 102, 102, 101, 101, 103]);
        let steps = d.sprite.history().done().count();
        d.frames = Some((1, 4));
        apply(&mut d, FrameOp::Remove).unwrap();
        assert_eq!(durations(&d), [100, 103]);
        assert_eq!(d.sprite.history().done().count(), steps + 1, "one step");
        d.frames = Some((0, 1));
        assert!(apply(&mut d, FrameOp::Remove).is_err());
        apply(&mut d, FrameOp::Duration(40)).unwrap();
        assert_eq!(durations(&d), [40, 40]);
        d.frames = None;
        d.frame = 0;
        apply(&mut d, FrameOp::Add).unwrap();
        assert_eq!(d.sprite.frame_count(), 3);
        assert_eq!(d.frame, 1);
    }

    #[test]
    fn dragging_a_frame_moves_it() {
        let mut d = frames(3);
        apply(&mut d, FrameOp::Move(0, 2)).unwrap();
        assert_eq!(durations(&d), [101, 102, 100]);
        assert_eq!(d.frame, 2);
    }

    #[test]
    fn shift_marks_a_range_from_the_anchor() {
        assert_eq!(pick(Some(5), 2, true), (2, 5));
        assert_eq!(pick(Some(5), 2, false), (2, 2));
        assert_eq!(pick(None, 7, true), (7, 7));
    }
}
