//! The third row of the timeline: onion skin settings on the left, tags on the right.
//!
//! The onion skin shows frames before the current one tinted red and frames after it
//! tinted blue (or in their own colors), fading with distance. Tags are made from the
//! marked frames; a click on a tag in the band above the frame numbers picks it, and
//! the row then edits its name, color, direction and range.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::tag::{Direction, Tag};
use xd_art_paint::onion::{self, Decay, Onion};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;
use super::session::Session;
use super::timeline::marked;

/// Colors new tags take in turn, and the color button steps through.
pub const COLORS: [[u8; 3]; 8] = [
    [200, 80, 60],
    [220, 160, 50],
    [90, 170, 80],
    [60, 160, 170],
    [70, 110, 210],
    [140, 90, 200],
    [200, 90, 150],
    [130, 130, 130],
];

/// A change to tags made from the timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TagOp {
    /// A tag over the marked frames.
    New,
    /// A new name for tag `i`.
    Rename(usize, String),
    /// The next color for tag `i`.
    Color(usize),
    /// The next direction for tag `i`.
    Direction(usize),
    /// Tag `i` covers the marked frames.
    Range(usize),
    /// Remove tag `i`.
    Remove(usize),
    /// Tag `i` plays this many more (or fewer) times; 0 is over and over.
    Repeat(usize, i32),
}

fn next<T: PartialEq + Copy>(all: &[T], now: T) -> T {
    let i = all
        .iter()
        .position(|&x| x == now)
        .map_or(0, |i| (i + 1) % all.len());
    all[i]
}

/// Applies `op` to `doc`; returns the tag picked afterwards.
///
/// # Errors
///
/// No such tag, or the sprite refused the change.
pub fn apply(doc: &mut Session, op: TagOp) -> Result<Option<usize>, String> {
    let (a, b) = marked(doc);
    let s = &mut doc.sprite;
    let err = |e: xd_art_doc::Error| e.to_string();
    let get = |s: &xd_art_doc::sprite::Sprite, i: usize| s.tags().get(i).cloned().ok_or("no tag");
    match op {
        TagOp::New => {
            let n = s.tags().len();
            let tag = Tag {
                name: fill(tr("tag {0}"), &[&(n + 1)]),
                from: a,
                to: b,
                color: COLORS[n % COLORS.len()],
                direction: Direction::Forward,
                repeat: 0,
            };
            s.add_tag(tag).map(Some).map_err(err)
        }
        TagOp::Remove(i) => {
            get(s, i)?;
            s.remove_tag(i);
            Ok(None)
        }
        TagOp::Rename(i, name) => {
            let t = Tag { name, ..get(s, i)? };
            s.set_tag(i, t).map(|()| Some(i)).map_err(err)
        }
        TagOp::Color(i) => {
            let t = get(s, i)?;
            let t = Tag {
                color: next(&COLORS, t.color),
                ..t
            };
            s.set_tag(i, t).map(|()| Some(i)).map_err(err)
        }
        TagOp::Direction(i) => {
            let t = get(s, i)?;
            let t = Tag {
                direction: next(&Direction::ALL, t.direction),
                ..t
            };
            s.set_tag(i, t).map(|()| Some(i)).map_err(err)
        }
        TagOp::Repeat(i, by) => {
            let t = get(s, i)?;
            let t = Tag {
                repeat: (i32::from(t.repeat) + by).clamp(0, 99) as u16,
                ..t
            };
            s.set_tag(i, t).map(|()| Some(i)).map_err(err)
        }
        TagOp::Range(i) => {
            let t = Tag {
                from: a,
                to: b,
                ..get(s, i)?
            };
            s.set_tag(i, t).map(|()| Some(i)).map_err(err)
        }
    }
}

fn direction_name(d: Direction) -> &'static str {
    match d {
        Direction::Forward => mark("forward"),
        Direction::Reverse => mark("backward"),
        Direction::PingPong => mark("ping-pong"),
    }
}

/// Onion settings after a step of `by` on `what` (0 before, 1 after, 2 opacity).
#[must_use]
pub fn step_onion(o: Onion, what: u8, by: i32) -> Onion {
    let frames = |v: u8| (i32::from(v) + by).clamp(0, 8) as u8;
    match what {
        0 => Onion {
            before: frames(o.before),
            ..o
        },
        1 => Onion {
            after: frames(o.after),
            ..o
        },
        _ => Onion {
            opacity: (i32::from(o.opacity) + by * 25).clamp(25, 250) as u8,
            ..o
        },
    }
}

impl Studio {
    /// Applies a tag change to the active document and shows any error.
    pub(crate) fn tag_op(&mut self, op: TagOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            match apply(doc, op) {
                Ok(sel) => self.tag_sel = sel,
                Err(e) => self.notice = Some(tr(&e).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// The onion and tag row.
    pub(crate) fn tag_row(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let button = |id: (&'static str, usize), text: String, on: bool| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(if on { t.text } else { t.muted })
                .when(on, |d| d.bg(t.elevated))
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text)
        };
        let o = self.onion.unwrap_or_default();
        let on = self.onion.is_some();
        let stepper = |what: u8, label: &'static str, value: String| {
            div()
                .flex()
                .items_center()
                .child(div().text_color(t.muted).child(tr(label).to_owned()))
                .child(
                    button(("onion-less", what.into()), "-".into(), false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.onion = Some(step_onion(s.onion.unwrap_or_default(), what, -1));
                            cx.notify();
                        },
                    )),
                )
                .child(div().font(theme::number_font()).child(value))
                .child(
                    button(("onion-more", what.into()), "+".into(), false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.onion = Some(step_onion(s.onion.unwrap_or_default(), what, 1));
                            cx.notify();
                        },
                    )),
                )
        };
        // A switch that changes the onion settings with `f`.
        let flag =
            |key: usize, label: &'static str, active: bool, f: fn(Onion, &Studio) -> Onion| {
                button(("onion-flag", key), tr(label).to_owned(), active).on_click(cx.listener(
                    move |s, _, _, cx| {
                        let o = s.onion.unwrap_or_default();
                        s.onion = Some(f(o, s));
                        cx.notify();
                    },
                ))
            };
        let onion = div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                button(("onion", 0), tr("onion skin").to_owned(), on).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.onion = if on { None } else { Some(o) };
                        cx.notify();
                    },
                )),
            )
            .when(on, |d| {
                d.child(stepper(0, mark("before"), o.before.to_string()))
                    .child(stepper(1, mark("after"), o.after.to_string()))
                    .child(stepper(
                        2,
                        mark("opacity"),
                        format!("{}%", (u32::from(o.opacity) * 100 + 127) / 255),
                    ))
                    .child(
                        button(("onion-tint", 0), tr("tint").to_owned(), o.tint).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.onion = Some(Onion { tint: !o.tint, ..o });
                                cx.notify();
                            }),
                        ),
                    )
                    .child(flag(
                        4,
                        mark("this layer only"),
                        o.layer.is_some(),
                        |o, s| Onion {
                            layer: match o.layer {
                                Some(_) => None,
                                None => s.doc().and_then(|d| d.layer),
                            },
                            ..o
                        },
                    ))
                    .child(flag(5, mark("in front"), o.front, |o, _| Onion {
                        front: !o.front,
                        ..o
                    }))
                    .child(flag(3, mark("inside the tag"), o.in_tag, |o, _| Onion {
                        in_tag: !o.in_tag,
                        ..o
                    }))
                    .child(flag(2, mark("outline"), o.outline, |o, _| Onion {
                        outline: !o.outline,
                        ..o
                    }))
                    .child(flag(
                        0,
                        mark("halving"),
                        o.decay == Decay::Halving,
                        |o, _| Onion {
                            decay: if o.decay == Decay::Halving {
                                Decay::Even
                            } else {
                                Decay::Halving
                            },
                            ..o
                        },
                    ))
                    .child(flag(
                        1,
                        mark("tints from the colors"),
                        o.before_tint != onion::BEFORE,
                        |o, s| {
                            if o.before_tint == onion::BEFORE {
                                let (f, b) = (s.tools.fg, s.tools.bg);
                                Onion {
                                    before_tint: [f[0], f[1], f[2]],
                                    after_tint: [b[0], b[1], b[2]],
                                    ..o
                                }
                            } else {
                                Onion {
                                    before_tint: onion::BEFORE,
                                    after_tint: onion::AFTER,
                                    ..o
                                }
                            }
                        },
                    ))
            });
        let sel = self
            .tag_sel
            .and_then(|i| doc.sprite.tags().get(i).map(|t| (i, t.clone())));
        let edit = sel.map(|(i, tag)| {
            let name = self.field_view(Target::TagName(i), t).unwrap_or_else(|| {
                let old = tag.name.clone();
                button(("tag-name", i), tag.name.clone(), true)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open_field(Target::TagName(i), &old, cx);
                    }))
                    .into_any_element()
            });
            let c = tag.color;
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(name)
                .child(
                    div()
                        .id(("tag-color", i))
                        .size(px(12.0))
                        .rounded(px(2.0))
                        .bg(gpui::Rgba {
                            r: f32::from(c[0]) / 255.0,
                            g: f32::from(c[1]) / 255.0,
                            b: f32::from(c[2]) / 255.0,
                            a: 1.0,
                        })
                        .on_click(cx.listener(move |s, _, _, cx| s.tag_op(TagOp::Color(i), cx))),
                )
                .child(
                    button(
                        ("tag-dir", i),
                        tr(direction_name(tag.direction)).to_owned(),
                        false,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.tag_op(TagOp::Direction(i), cx))),
                )
                .child(
                    button(("tag-repeat-less", i), "-".to_owned(), false).on_click(
                        cx.listener(move |s, _, _, cx| s.tag_op(TagOp::Repeat(i, -1), cx)),
                    ),
                )
                .child(div().text_color(t.muted).child(if tag.repeat == 0 {
                    tr("plays over and over").to_owned()
                } else {
                    fill(tr("plays {0} times"), &[&tag.repeat])
                }))
                .child(
                    button(("tag-repeat-more", i), "+".to_owned(), false).on_click(
                        cx.listener(move |s, _, _, cx| s.tag_op(TagOp::Repeat(i, 1), cx)),
                    ),
                )
                .child(
                    button(("tag-range", i), tr("to marked").to_owned(), false)
                        .on_click(cx.listener(move |s, _, _, cx| s.tag_op(TagOp::Range(i), cx))),
                )
                .child(
                    button(("tag-remove", i), tr("remove").to_owned(), false)
                        .on_click(cx.listener(move |s, _, _, cx| s.tag_op(TagOp::Remove(i), cx))),
                )
        });
        div()
            .h(px(20.0))
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(onion)
            .child(div().flex_1())
            .children(edit)
            .child(
                button(("tag-new", 0), tr("new tag").to_owned(), false)
                    .on_click(cx.listener(|s, _, _, cx| s.tag_op(TagOp::New, cx))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn repeats_step_and_stay_in_range() {
        let mut d = Session::blank(2, 2, xd_art_doc::color::ColorMode::Rgba, 1).unwrap();
        apply(&mut d, TagOp::New).unwrap();
        apply(&mut d, TagOp::Repeat(0, -1)).unwrap();
        assert_eq!(d.sprite.tags()[0].repeat, 0, "not below over and over");
        apply(&mut d, TagOp::Repeat(0, 3)).unwrap();
        assert_eq!(d.sprite.tags()[0].repeat, 3);
        assert!(apply(&mut d, TagOp::Repeat(5, 1)).is_err());
    }

    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        let mut d = Session::blank(2, 2, ColorMode::Rgba, 1).unwrap();
        for _ in 0..5 {
            d.sprite.add_frame(1);
        }
        d
    }

    #[test]
    fn tags_are_made_and_edited() {
        let mut d = doc();
        d.frames = Some((1, 3));
        assert_eq!(apply(&mut d, TagOp::New).unwrap(), Some(0));
        let t = &d.sprite.tags()[0];
        assert_eq!((t.from, t.to, t.name.as_str()), (1, 3, "tag 1"));
        apply(&mut d, TagOp::Rename(0, "walk".into())).unwrap();
        apply(&mut d, TagOp::Color(0)).unwrap();
        apply(&mut d, TagOp::Direction(0)).unwrap();
        d.frames = Some((4, 5));
        apply(&mut d, TagOp::Range(0)).unwrap();
        let t = &d.sprite.tags()[0];
        assert_eq!(t.name, "walk");
        assert_eq!(t.color, COLORS[1]);
        assert_eq!(t.direction, Direction::Reverse);
        assert_eq!((t.from, t.to), (4, 5));
        assert!(apply(&mut d, TagOp::Rename(0, " ".into())).is_err());
        assert_eq!(apply(&mut d, TagOp::Remove(0)).unwrap(), None);
        assert!(d.sprite.tags().is_empty());
        assert!(apply(&mut d, TagOp::Color(3)).is_err());
    }

    #[test]
    fn onion_steps_stay_in_range() {
        let o = Onion::default();
        assert_eq!(step_onion(o, 0, -5).before, 0);
        assert_eq!(step_onion(o, 1, 20).after, 8);
        assert_eq!(step_onion(o, 2, 1).opacity, 125);
        assert_eq!(step_onion(o, 2, -10).opacity, 25);
    }
}
