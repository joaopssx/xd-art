//! The slices panel and the slices drawn on the canvas.
//!
//! A slice is made from the selection's bounds (or the whole sprite). For the slice
//! picked in the panel, "key here" gives it the selection's bounds from the shown
//! frame on, the nine-patch border grows or shrinks by a pixel, and "place pivot" makes
//! the next click on the canvas set its pivot instead of drawing. Every slice's outline
//! shows on the canvas in its color, its pivot as a small cross and its nine-patch
//! middle as a thinner rectangle.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::image::Rect;
use xd_art_doc::slice::Key;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;
use super::session::Session;
use super::tagbar::COLORS;

/// A change to slices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SliceOp {
    /// A slice over the selection, or the whole sprite.
    New,
    /// A new name for slice `i`.
    Rename(usize, String),
    /// Slice `i` takes the selection's bounds from the shown frame on.
    KeyHere(usize),
    /// Slice `i`'s pivot at a sprite pixel, in the key in effect at the shown frame.
    Pivot(usize, (i32, i32)),
    /// Slice `i`'s nine-patch border one pixel wider (`true`) or narrower.
    Border(usize, bool),
    /// Remove slice `i`.
    Remove(usize),
}

/// The selection's bounds, or the whole sprite.
fn area(doc: &Session) -> Rect {
    let (w, h) = doc.sprite.size();
    doc.sprite
        .selection()
        .and_then(xd_art_doc::selection::Mask::bounds)
        .unwrap_or_else(|| Rect::new(0, 0, w, h))
}

/// The border of a key's nine-patch, 0 for none.
#[must_use]
pub fn border(k: &Key) -> u32 {
    k.center.map_or(0, |c| c.x.max(0) as u32)
}

/// The middle part for a border of `m` pixels inside `b`, if there is room.
#[must_use]
pub fn center(b: Rect, m: u32) -> Option<Rect> {
    (m > 0 && b.w > 2 * m && b.h > 2 * m)
        .then(|| Rect::new(m as i32, m as i32, b.w - 2 * m, b.h - 2 * m))
}

/// Applies `op` to `doc`; returns the slice picked afterwards.
///
/// # Errors
///
/// No such slice, or the sprite refused the change.
pub fn apply(doc: &mut Session, op: SliceOp) -> Result<Option<usize>, String> {
    let frame = doc.frame;
    let bounds = area(doc);
    let s = &mut doc.sprite;
    let err = |e: xd_art_doc::Error| e.to_string();
    let key = |s: &xd_art_doc::sprite::Sprite, i: usize| -> Result<Key, String> {
        s.slices()
            .get(i)
            .and_then(|sl| sl.at(frame))
            .copied()
            .ok_or_else(|| "no slice".to_owned())
    };
    match op {
        SliceOp::New => {
            let n = s.slices().len();
            let mut name = fill(tr("slice {0}"), &[&(n + 1)]);
            let mut k = n + 1;
            while s.slices().iter().any(|sl| sl.name == name) {
                k += 1;
                name = fill(tr("slice {0}"), &[&k]);
            }
            let key = Key {
                frame: 0,
                bounds,
                center: None,
                pivot: None,
            };
            s.add_slice(&name, COLORS[(n + 4) % COLORS.len()], key)
                .map(Some)
                .map_err(err)
        }
        SliceOp::Rename(i, name) => s
            .rename_slice(i, name.trim())
            .map(|()| Some(i))
            .map_err(err),
        SliceOp::KeyHere(i) => {
            let old = key(s, i)?;
            let k = Key {
                frame,
                bounds,
                center: center(bounds, border(&old)),
                pivot: old.pivot,
            };
            s.set_slice_key(i, k).map(|()| Some(i)).map_err(err)
        }
        SliceOp::Pivot(i, (x, y)) => {
            let old = key(s, i)?;
            let k = Key {
                pivot: Some((x - old.bounds.x, y - old.bounds.y)),
                ..old
            };
            s.set_slice_key(i, k).map(|()| Some(i)).map_err(err)
        }
        SliceOp::Border(i, wider) => {
            let old = key(s, i)?;
            let m = border(&old);
            let m = if wider { m + 1 } else { m.saturating_sub(1) };
            let k = Key {
                center: center(old.bounds, m),
                ..old
            };
            s.set_slice_key(i, k).map(|()| Some(i)).map_err(err)
        }
        SliceOp::Remove(i) => {
            key(s, i)?;
            s.remove_slice(i);
            Ok(None)
        }
    }
}

/// Lines to draw for the slices at `frame`, in sprite pixels: `(x, y, w, h, color,
/// thick)`. Outlines are thick, nine-patch middles and pivot crosses thin.
#[must_use]
pub fn shapes(doc: &Session, frame: usize) -> Vec<(f32, f32, f32, f32, [u8; 3], bool)> {
    let mut out = Vec::new();
    for sl in doc.sprite.slices() {
        let Some(k) = sl.at(frame) else { continue };
        let b = k.bounds;
        let (x, y, w, h) = (b.x as f32, b.y as f32, b.w as f32, b.h as f32);
        out.push((x, y, w, h, sl.color, true));
        if let Some(c) = k.center {
            out.push((
                x + c.x as f32,
                y + c.y as f32,
                c.w as f32,
                c.h as f32,
                sl.color,
                false,
            ));
        }
        if let Some((px, py)) = k.pivot {
            out.push((
                x + px as f32 + 0.5,
                y + py as f32 - 1.0,
                0.0,
                3.0,
                sl.color,
                false,
            ));
            out.push((
                x + px as f32 - 1.0,
                y + py as f32 + 0.5,
                3.0,
                0.0,
                sl.color,
                false,
            ));
        }
    }
    out
}

impl Studio {
    /// Applies a slice change and shows any error.
    pub(crate) fn slice_op(&mut self, op: SliceOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            match apply(doc, op) {
                Ok(sel) => self.slice_sel = sel,
                Err(e) => self.notice = Some(tr(&e).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// Takes a canvas press when a pivot is waiting to be placed; returns whether it
    /// did.
    pub(crate) fn place_pivot(&mut self, at: (i32, i32), cx: &mut Context<Self>) -> bool {
        let Some(i) = self.pivot_arm.take() else {
            return false;
        };
        self.slice_op(SliceOp::Pivot(i, at), cx);
        true
    }

    /// The slices panel.
    pub(crate) fn slices_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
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
        let frame = doc.frame;
        let rows = doc.sprite.slices().iter().enumerate().map(|(i, sl)| {
            let picked = self.slice_sel == Some(i);
            let k = sl.at(frame).copied();
            let c = sl.color;
            let name = self.field_view(Target::SliceName(i), t).unwrap_or_else(|| {
                let old = sl.name.clone();
                div()
                    .id(("slice-name", i))
                    .flex_1()
                    .text_color(if picked { t.text } else { t.muted })
                    .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                        s.slice_sel = Some(i);
                        if e.click_count() == 2 {
                            s.open_field(Target::SliceName(i), &old, cx);
                        }
                        cx.notify();
                    }))
                    .child(sl.name.clone())
                    .into_any_element()
            });
            div()
                .flex()
                .items_center()
                .gap_1()
                .px_1()
                .when(picked, |d| d.bg(t.elevated))
                .child(div().size(px(10.0)).rounded(px(2.0)).bg(gpui::Rgba {
                    r: f32::from(c[0]) / 255.0,
                    g: f32::from(c[1]) / 255.0,
                    b: f32::from(c[2]) / 255.0,
                    a: 1.0,
                }))
                .child(name)
                .children(k.map(|k| {
                    div()
                        .text_color(t.muted)
                        .font(theme::number_font())
                        .child(format!(
                            "{},{} {}x{}",
                            k.bounds.x, k.bounds.y, k.bounds.w, k.bounds.h
                        ))
                }))
        });
        let picked = self.slice_sel.and_then(|i| {
            doc.sprite
                .slices()
                .get(i)
                .map(|sl| (i, sl.at(frame).copied()))
        });
        let edit = picked.map(|(i, k)| {
            let m = k.as_ref().map_or(0, border);
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .p_1()
                .border_t_1()
                .border_color(t.border)
                .child(
                    button(("slice-key", i), tr("key here").to_owned(), false).on_click(
                        cx.listener(move |s, _, _, cx| s.slice_op(SliceOp::KeyHere(i), cx)),
                    ),
                )
                .child(
                    button(
                        ("slice-pivot", i),
                        tr("place pivot").to_owned(),
                        self.pivot_arm == Some(i),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.pivot_arm = if s.pivot_arm == Some(i) {
                            None
                        } else {
                            Some(i)
                        };
                        cx.notify();
                    })),
                )
                .child(div().text_color(t.muted).child(tr("border").to_owned()))
                .child(button(("slice-thin", i), "-".into(), false).on_click(
                    cx.listener(move |s, _, _, cx| s.slice_op(SliceOp::Border(i, false), cx)),
                ))
                .child(div().font(theme::number_font()).child(m.to_string()))
                .child(button(("slice-thick", i), "+".into(), false).on_click(
                    cx.listener(move |s, _, _, cx| s.slice_op(SliceOp::Border(i, true), cx)),
                ))
                .child(
                    button(("slice-remove", i), tr("remove").to_owned(), false).on_click(
                        cx.listener(move |s, _, _, cx| s.slice_op(SliceOp::Remove(i), cx)),
                    ),
                )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme::size::small())
            .child(
                div()
                    .flex()
                    .items_center()
                    .p_1()
                    .border_b_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .flex_1()
                            .text_color(t.muted)
                            .child(tr("from the selection").to_owned()),
                    )
                    .child(
                        button(("slice-new", 0), tr(mark("new slice")).to_owned(), false)
                            .on_click(cx.listener(|s, _, _, cx| s.slice_op(SliceOp::New, cx))),
                    ),
            )
            .child(
                div()
                    .id("slice-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .children(rows),
            )
            .children(edit)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        let mut d = Session::blank(16, 16, ColorMode::Rgba, 1).unwrap();
        d.sprite.add_frame(1);
        d
    }

    #[test]
    fn slices_come_from_the_selection_and_change_per_frame() {
        let mut d = doc();
        assert_eq!(apply(&mut d, SliceOp::New).unwrap(), Some(0));
        assert_eq!(d.sprite.slices()[0].keys[0].bounds, Rect::new(0, 0, 16, 16));
        d.sprite
            .select(
                &xd_art_doc::selection::Mask::rect(16, 16, Rect::new(2, 3, 8, 6)),
                xd_art_doc::selection::Op::Replace,
            )
            .unwrap();
        d.frame = 1;
        apply(&mut d, SliceOp::KeyHere(0)).unwrap();
        let sl = &d.sprite.slices()[0];
        assert_eq!(sl.at(0).unwrap().bounds, Rect::new(0, 0, 16, 16));
        assert_eq!(sl.at(1).unwrap().bounds, Rect::new(2, 3, 8, 6));
        apply(&mut d, SliceOp::New).unwrap();
        assert_eq!(d.sprite.slices()[1].name, "slice 2");
    }

    #[test]
    fn pivot_and_border_edit_the_key_in_effect() {
        let mut d = doc();
        apply(&mut d, SliceOp::New).unwrap();
        d.frame = 1;
        apply(&mut d, SliceOp::Pivot(0, (5, 15))).unwrap();
        apply(&mut d, SliceOp::Border(0, true)).unwrap();
        apply(&mut d, SliceOp::Border(0, true)).unwrap();
        let k = *d.sprite.slices()[0].at(1).unwrap();
        assert_eq!(k.frame, 0, "the key in effect changed, no new one");
        assert_eq!(k.pivot, Some((5, 15)));
        assert_eq!(k.center, Some(Rect::new(2, 2, 12, 12)));
        apply(&mut d, SliceOp::Border(0, false)).unwrap();
        apply(&mut d, SliceOp::Border(0, false)).unwrap();
        assert_eq!(d.sprite.slices()[0].keys[0].center, None);
        assert_eq!(shapes(&d, 0).len(), 3, "outline and a pivot cross");
        apply(&mut d, SliceOp::Rename(0, "feet".into())).unwrap();
        assert_eq!(d.sprite.slices()[0].name, "feet");
        assert_eq!(apply(&mut d, SliceOp::Remove(0)).unwrap(), None);
        assert!(apply(&mut d, SliceOp::Remove(0)).is_err());
    }
}
