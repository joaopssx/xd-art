//! Reference images in Studio: the list under the layers, and what the canvas needs to
//! draw them.
//!
//! A new reference is linked to its file. "Embed" copies its pixels into the document,
//! so it travels with the `.xda`; linked files are read in the background the first
//! time they are shown and kept in memory while Studio runs. A locked reference cannot
//! be moved or scaled.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use xd_art_doc::image::Image;
use xd_art_doc::reference::{Reference, Source};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::{Tooltip, icon_button};

use super::Studio;
use super::canvas::RefDraw;
use super::session::Session;

/// A change to a reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefOp {
    /// Show or hide.
    Visible(usize),
    /// Lock or unlock.
    Lock(usize),
    /// Opacity up or down a step.
    Opacity(usize, bool),
    /// Size up or down a step.
    Scale(usize, bool),
    /// Move by sprite pixels.
    Nudge(usize, i32, i32),
    /// Keep these pixels in the document instead of the file.
    Embed(usize, Arc<Image>),
    /// Take it away.
    Remove(usize),
}

/// Applies `op`; locked references keep their place and size.
///
/// # Errors
///
/// No such reference, or the sprite refused the change.
pub fn apply(doc: &mut Session, op: RefOp) -> Result<(), String> {
    let s = &mut doc.sprite;
    let i = match &op {
        RefOp::Visible(i)
        | RefOp::Lock(i)
        | RefOp::Opacity(i, _)
        | RefOp::Scale(i, _)
        | RefOp::Nudge(i, _, _)
        | RefOp::Embed(i, _)
        | RefOp::Remove(i) => *i,
    };
    let mut r = s.references().get(i).cloned().ok_or("no reference")?;
    let moves = matches!(op, RefOp::Scale(..) | RefOp::Nudge(..));
    if moves && r.locked {
        return Err("the reference is locked".into());
    }
    match op {
        RefOp::Visible(_) => r.visible = !r.visible,
        RefOp::Lock(_) => r.locked = !r.locked,
        RefOp::Opacity(_, up) => {
            r.opacity = (i32::from(r.opacity) + if up { 32 } else { -32 }).clamp(16, 255) as u8;
        }
        RefOp::Scale(_, up) => {
            let next = if up {
                u32::from(r.scale) * 5 / 4
            } else {
                u32::from(r.scale) * 4 / 5
            };
            r.scale = next.clamp(5, 10_000) as u16;
        }
        RefOp::Nudge(_, dx, dy) => {
            r.x = r.x.saturating_add(dx);
            r.y = r.y.saturating_add(dy);
        }
        RefOp::Embed(_, img) => r.source = Source::Embedded(img),
        RefOp::Remove(_) => {
            s.remove_reference(i);
            return Ok(());
        }
    }
    s.set_reference(i, r).map_err(|e| e.to_string())
}

/// Linked reference files read so far, by path; `None` while reading or when the file
/// could not be read.
pub type Loaded = HashMap<String, Option<Arc<Image>>>;

/// What the canvas draws for `doc`'s visible references, bottom first, and the linked
/// files it still needs.
#[must_use]
pub fn draws(doc: &Session, loaded: &Loaded) -> (Vec<RefDraw>, Vec<String>) {
    let mut out = Vec::new();
    let mut want = Vec::new();
    for r in doc.sprite.references().iter().filter(|r| r.visible) {
        let image = match &r.source {
            Source::Embedded(img) => Some(img.clone()),
            Source::Linked(p) => match loaded.get(p) {
                Some(img) => img.clone(),
                None => {
                    want.push(p.clone());
                    None
                }
            },
        };
        if let Some(image) = image {
            out.push(RefDraw {
                image,
                at: (r.x, r.y),
                zoom: f32::from(r.scale) / 100.0,
                opacity: r.opacity,
            });
        }
    }
    (out, want)
}

/// Reads an image file as an RGBA Studio image.
fn read(path: &str) -> Option<Arc<Image>> {
    let img = xd_art_core::io::load(std::path::Path::new(path)).ok()?;
    xd_art_gen::convert::from_engine(&img).ok().map(Arc::new)
}

impl Studio {
    /// The references the canvas draws for the active document; starts reading linked
    /// files it has not seen.
    pub(crate) fn ref_draws(&mut self, cx: &mut Context<Self>) -> Vec<RefDraw> {
        let Some(doc) = self.docs.get(self.active) else {
            return Vec::new();
        };
        let (out, want) = draws(doc, &self.ref_images);
        for p in want {
            self.ref_images.insert(p.clone(), None);
            cx.spawn(async move |this, cx| {
                let q = p.clone();
                let img = cx
                    .background_executor()
                    .spawn(async move { read(&q) })
                    .await;
                this.update(cx, |s, cx| {
                    if img.is_none() {
                        s.notice = Some(fill(tr("could not read reference {0}"), &[&p]).into());
                    }
                    s.ref_images.insert(p, img);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        out
    }

    /// Applies a reference change and shows any error.
    pub(crate) fn ref_op(&mut self, op: RefOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active)
            && let Err(e) = apply(doc, op)
        {
            self.notice = Some(tr(&e).to_owned().into());
        }
        cx.notify();
    }

    fn add_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path): Option<PathBuf> = paths.into_iter().next() else {
                return;
            };
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| {
                        let name = path
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        let r = Reference::new(
                            &name,
                            Source::Linked(path.to_string_lossy().into_owned()),
                        );
                        if let Some(doc) = s.docs.get_mut(s.active)
                            && let Err(e) = doc.sprite.add_reference(r)
                        {
                            s.notice = Some(tr(&e.to_string()).to_owned().into());
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    /// The references list, under the layers.
    pub(crate) fn references_view(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let small = |id: (&'static str, usize), text: String| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text)
        };
        let rows =
            doc.sprite
                .references()
                .iter()
                .enumerate()
                .rev()
                .map(|(i, r)| {
                    let linked = match &r.source {
                        Source::Linked(p) => Some(p.clone()),
                        Source::Embedded(_) => None,
                    };
                    let loaded = linked
                        .as_ref()
                        .and_then(|p| self.ref_images.get(p).cloned().flatten());
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .py_1()
                        .border_b_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    icon_button(
                                        ("ref-eye", i),
                                        if r.visible { "eye" } else { "eye-off" },
                                        false,
                                        t,
                                    )
                                    .size(px(20.0))
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| s.ref_op(RefOp::Visible(i), cx),
                                    )),
                                )
                                .child(
                                    icon_button(("ref-lock", i), "lock", r.locked, t)
                                        .size(px(20.0))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.ref_op(RefOp::Lock(i), cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .text_color(t.text)
                                        .child(r.name.clone()),
                                )
                                .children(loaded.map(|img| {
                                    small(("ref-embed", i), tr("embed").to_owned())
                                        .tooltip(Tooltip::text(
                                            tr("keep the pixels in the document"),
                                            None,
                                            t,
                                        ))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.ref_op(RefOp::Embed(i, img.clone()), cx)
                                        }))
                                }))
                                .child(small(("ref-remove", i), "x".into()).on_click(
                                    cx.listener(move |s, _, _, cx| s.ref_op(RefOp::Remove(i), cx)),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .font(theme::number_font())
                                .child(small(("ref-o-", i), "-".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Opacity(i, false), cx),
                                )))
                                .child(
                                    div()
                                        .text_color(t.muted)
                                        .child(format!("{}%", u32::from(r.opacity) * 100 / 255)),
                                )
                                .child(small(("ref-o+", i), "+".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Opacity(i, true), cx),
                                )))
                                .child(div().w(px(6.0)))
                                .child(small(("ref-s-", i), "-".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Scale(i, false), cx),
                                )))
                                .child(
                                    div()
                                        .text_color(t.muted)
                                        .child(fill(tr("size {0}%"), &[&r.scale])),
                                )
                                .child(small(("ref-s+", i), "+".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Scale(i, true), cx),
                                )))
                                .child(div().w(px(6.0)))
                                .child(small(("ref-l", i), "<".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, -1, 0), cx),
                                )))
                                .child(small(("ref-r", i), ">".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, 1, 0), cx),
                                )))
                                .child(small(("ref-u", i), "^".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, 0, -1), cx),
                                )))
                                .child(small(("ref-d", i), "v".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, 0, 1), cx),
                                ))),
                        )
                });
        div()
            .flex()
            .flex_col()
            .p_1()
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_color(t.muted)
                            .child(tr("References").to_owned()),
                    )
                    .child(
                        small(("ref-add", 0), tr("add").to_owned())
                            .on_click(cx.listener(|s, _, window, cx| s.add_reference(window, cx))),
                    ),
            )
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        let mut d = Session::blank(8, 8, ColorMode::Rgba, 1).unwrap();
        d.sprite
            .add_reference(Reference::new("a", Source::Linked("a.png".into())))
            .unwrap();
        d
    }

    #[test]
    fn locked_references_stay_put() {
        let mut d = doc();
        apply(&mut d, RefOp::Nudge(0, 3, -2)).unwrap();
        apply(&mut d, RefOp::Scale(0, true)).unwrap();
        let r = &d.sprite.references()[0];
        assert_eq!((r.x, r.y, r.scale), (3, -2, 125));
        apply(&mut d, RefOp::Lock(0)).unwrap();
        assert!(apply(&mut d, RefOp::Nudge(0, 1, 1)).is_err());
        assert!(apply(&mut d, RefOp::Scale(0, false)).is_err());
        apply(&mut d, RefOp::Opacity(0, true)).unwrap();
        assert_eq!(d.sprite.references()[0].opacity, 160);
    }

    #[test]
    fn linked_files_are_asked_for_once_loaded_they_draw() {
        let d = doc();
        let mut loaded = Loaded::new();
        let (draw, want) = draws(&d, &loaded);
        assert!(draw.is_empty());
        assert_eq!(want, ["a.png"]);
        loaded.insert("a.png".into(), None);
        assert!(draws(&d, &loaded).1.is_empty(), "not asked twice");
        let img = Arc::new(Image::new(2, 2, ColorMode::Rgba).unwrap());
        loaded.insert("a.png".into(), Some(img.clone()));
        let (draw, _) = draws(&d, &loaded);
        assert_eq!(draw.len(), 1);
        assert!((draw[0].zoom - 1.0).abs() < f32::EPSILON);
        let mut d = d;
        apply(&mut d, RefOp::Embed(0, img)).unwrap();
        assert!(matches!(
            d.sprite.references()[0].source,
            Source::Embedded(_)
        ));
        apply(&mut d, RefOp::Visible(0)).unwrap();
        assert!(draws(&d, &Loaded::new()).0.is_empty(), "hidden");
        apply(&mut d, RefOp::Remove(0)).unwrap();
        assert!(d.sprite.references().is_empty());
    }
}
