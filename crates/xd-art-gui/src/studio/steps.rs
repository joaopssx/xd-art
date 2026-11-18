//! The history panel: every undo step, oldest first, then the steps that can be
//! redone. A click goes back or forward to that point. Steps that can be redone are
//! dimmed and struck through: drawing anything new now would lose them.
//!
//! Each step shows a small picture of the frame on screen right after it. The picture
//! composites only the pixels it shows (a few hundred, whatever the sprite's size) and
//! is hung on the step in the history, so it follows the step through undo, redo and
//! trimming.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;
use super::session::Session;

/// One line of the panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The step's label, or `None` for the line standing for the start.
    pub label: Option<String>,
    /// How many steps are done when this line is the current one.
    pub done: usize,
    /// It is where the document is now.
    pub current: bool,
    /// It can only be redone, and a new change would drop it.
    pub ahead: bool,
}

/// Side of a step picture, in logical pixels.
const THUMB: f32 = 16.0;

/// Hangs a picture of the current frame on the newest step if it has none yet. Waits
/// while a stroke or another change is still open.
pub fn note_newest(doc: &mut Session, dpr: f32) {
    let h = doc.sprite.history();
    if h.is_open() || h.done_notes().last().is_none_or(|n| n.is_some()) {
        return;
    }
    // Only the pixels the picture shows are composited, one at a time, so a large
    // sprite costs no more than a small one.
    let (iw, ih) = doc.sprite.size();
    let side = (THUMB * dpr).round().max(1.0) as u32;
    let k = side as f32 / iw.max(ih).max(1) as f32;
    let (w, h) = (
        ((iw as f32 * k).round() as u32).clamp(1, iw),
        ((ih as f32 * k).round() as u32).clamp(1, ih),
    );
    let mut out = xd_art_paint::compose::canvas(&doc.sprite);
    let Ok(mut small) = xd_art_doc::image::Image::new(w, h, xd_art_doc::color::ColorMode::Rgba)
    else {
        return;
    };
    for y in 0..h {
        for x in 0..w {
            let sx = ((u64::from(x) * 2 + 1) * u64::from(iw) / (u64::from(w) * 2)) as i32;
            let sy = ((u64::from(y) * 2 + 1) * u64::from(ih) / (u64::from(h) * 2)) as i32;
            let at = xd_art_doc::image::Rect::new(sx, sy, 1, 1);
            xd_art_paint::compose::frame(&doc.sprite, doc.frame, at, &mut out);
            small.put(x, y, out.at(sx as u32, sy as u32));
        }
    }
    let rgba = super::anim::sample(&small, (w, h), [[40, 42, 48], [52, 55, 62]]);
    let bytes = rgba.as_raw().len();
    let picture: Arc<RenderImage> = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
    doc.sprite
        .history_mut()
        .note_newest(Arc::new(picture), bytes);
}

/// The pictures of the lines, in the order of [`lines`]: none for the start.
#[must_use]
pub fn pictures(doc: &Session) -> Vec<Option<Arc<RenderImage>>> {
    let h = doc.sprite.history();
    let pick = |n: Option<&xd_art_doc::history::Note>| {
        n.and_then(|n| n.downcast_ref::<Arc<RenderImage>>())
            .cloned()
    };
    std::iter::once(None)
        .chain(h.done_notes().map(pick))
        .chain(h.undone_notes().map(pick))
        .collect()
}

/// The lines of the panel, the start first.
#[must_use]
pub fn lines(doc: &Session) -> Vec<Line> {
    let h = doc.sprite.history();
    let done: Vec<&str> = h.done().collect();
    let n = done.len();
    let mut out = vec![Line {
        label: None,
        done: 0,
        current: n == 0,
        ahead: false,
    }];
    out.extend(done.iter().enumerate().map(|(i, l)| Line {
        label: Some((*l).to_owned()),
        done: i + 1,
        current: i + 1 == n,
        ahead: false,
    }));
    out.extend(h.undone().enumerate().map(|(i, l)| Line {
        label: Some(l.to_owned()),
        done: n + i + 1,
        current: false,
        ahead: true,
    }));
    out
}

impl Studio {
    /// Goes back or forward to `done` steps.
    pub(crate) fn go_to_step(&mut self, done: usize, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            if doc.sprite.undo_to(done) {
                doc.refresh();
            }
        }
        cx.notify();
    }

    /// Goes to the end of history branch `i`.
    pub(crate) fn go_to_branch(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            if doc.sprite.switch_branch(i) {
                doc.refresh();
            }
        }
        cx.notify();
    }

    /// The history panel.
    pub(crate) fn history_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let pics = pictures(doc);
        let rows = lines(doc).into_iter().enumerate().map(|(i, l)| {
            let pic = pics.get(i).cloned().flatten();
            let done = l.done;
            let text = match &l.label {
                Some(s) => tr(s).to_owned(),
                None => tr("start").to_owned(),
            };
            div()
                .id(("step", i))
                .h(px(20.0))
                .px_2()
                .flex()
                .items_center()
                .when(l.current, |d| d.bg(t.elevated).text_color(t.text))
                .when(!l.current, |d| d.text_color(t.muted))
                .when(l.ahead, |d| d.line_through().opacity(0.6))
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| s.go_to_step(done, cx)))
                .gap_2()
                .child(
                    div()
                        .size(px(THUMB))
                        .flex_none()
                        .when_some(pic, |d, img| d.child(super::anim::picture(img, Vec::new()))),
                )
                .child(text)
        });
        // Branches, when the history keeps them: name (click to rename), steps, pin, go.
        let branches: Vec<_> = doc.sprite.history().branches().collect();
        let small = |id: (&'static str, usize), text: String, on: bool| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.text_color(t.text))
                .child(text)
        };
        let branch_rows = branches.iter().enumerate().map(|(i, b)| {
            let pinned = b.pinned;
            let name = self
                .field_view(Target::BranchName(i), t)
                .unwrap_or_else(|| {
                    let current = b.name.clone();
                    div()
                        .id(("branch-name", i))
                        .flex_1()
                        .overflow_hidden()
                        .text_color(t.text)
                        .child(tr(&b.name).to_owned())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.open_field(Target::BranchName(i), &current, cx);
                        }))
                        .into_any_element()
                });
            div()
                .h(px(22.0))
                .px_2()
                .flex()
                .items_center()
                .gap_1()
                .child(name)
                .child(
                    div()
                        .text_color(t.muted)
                        .child(fill(tr("{0} steps after {1}"), &[&b.len, &b.base])),
                )
                .child(
                    small(("branch-pin", i), tr("pin").to_owned(), pinned).on_click(cx.listener(
                        move |s, _, _, cx| {
                            if let Some(doc) = s.docs.get_mut(s.active) {
                                doc.sprite.history_mut().pin_branch(i, !pinned);
                            }
                            cx.notify();
                        },
                    )),
                )
                .child(
                    small(("branch-go", i), tr("go").to_owned(), false)
                        .on_click(cx.listener(move |s, _, _, cx| s.go_to_branch(i, cx))),
                )
        });
        let h = doc.sprite.history();
        let memory = fill(
            tr("{0} steps, {1} of {2} MB"),
            &[
                &h.done().count(),
                &format!("{:.1}", h.bytes() as f64 / f64::from(1 << 20)),
                &self.prefs.settings.undo_mib,
            ],
        );
        div()
            .id("steps")
            .size_full()
            .overflow_y_scroll()
            .text_size(theme::size::small())
            .child(div().px_2().pb_1().text_color(t.muted).child(memory))
            .children(rows)
            .when(!branches.is_empty(), |d| {
                d.child(
                    div()
                        .mt_2()
                        .px_2()
                        .text_color(t.muted)
                        .child(tr("branches").to_owned()),
                )
                .children(branch_rows)
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    #[test]
    fn lines_show_done_and_redoable_steps() {
        let mut d = Session::blank(4, 4, ColorMode::Rgba, 1).unwrap();
        assert_eq!(lines(&d).len(), 1);
        assert!(lines(&d)[0].current);
        d.sprite.add_frame(1);
        d.sprite.add_frame(1);
        d.sprite.add_frame(1);
        d.sprite.undo_to(1);
        let l = lines(&d);
        assert_eq!(l.len(), 4);
        assert!(l[1].current);
        assert!(!l[1].ahead && l[2].ahead && l[3].ahead);
        assert_eq!(l.iter().map(|l| l.done).collect::<Vec<_>>(), [0, 1, 2, 3]);
        // Going to the last line redoes everything.
        d.sprite.undo_to(l[3].done);
        assert!(lines(&d)[3].current);
        assert!(lines(&d).iter().all(|l| !l.ahead));
    }

    #[test]
    fn every_step_gets_a_picture_once() {
        let mut d = Session::blank(4, 4, ColorMode::Rgba, 1).unwrap();
        note_newest(&mut d, 1.0);
        assert_eq!(pictures(&d), vec![None], "no step yet");
        d.sprite.add_frame(1);
        note_newest(&mut d, 1.0);
        let first = pictures(&d)[1].clone().unwrap();
        note_newest(&mut d, 1.0);
        assert!(
            Arc::ptr_eq(&first, pictures(&d)[1].as_ref().unwrap()),
            "made once"
        );
        d.sprite.add_frame(1);
        note_newest(&mut d, 1.0);
        d.sprite.undo();
        let p = pictures(&d);
        assert_eq!(p.len(), 3);
        assert!(
            p[1].is_some() && p[2].is_some(),
            "the undone step keeps its picture"
        );
    }
}
