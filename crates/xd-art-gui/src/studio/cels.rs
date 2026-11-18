//! Cel operations from the timeline, on the active layer and the marked frames: link
//! them to the first one, give each its own image again, clear them, copy and paste
//! them, change a cel's opacity, and move a cel by dragging it to another cell.

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use xd_art_doc::layer::LayerId;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;
use super::timeline::marked;

/// A change to cels made from the timeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CelOp {
    /// The marked frames show the first marked frame's image.
    Link,
    /// Each marked cel gets its own image.
    Unlink,
    /// The marked cels are removed.
    Clear,
    /// The marked cels go to the cel clipboard.
    Copy,
    /// The cel clipboard goes to the shown frame and the ones after it.
    Paste,
    /// The shown cel's opacity.
    Opacity(u8),
    /// A cel moves to another layer and frame.
    Move((LayerId, usize), (LayerId, usize)),
    /// A copy of a cel goes to another layer and frame.
    CopyTo((LayerId, usize), (LayerId, usize)),
}

/// Cels copied from the timeline: the layer and the frames they came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    layer: LayerId,
    frames: Vec<usize>,
}

/// Applies `op` to `doc` as one undo step. `clip` is the cel clipboard.
///
/// # Errors
///
/// No active layer, nothing to paste, or the sprite refused the change.
pub fn apply(doc: &mut Session, clip: &mut Option<Copied>, op: CelOp) -> Result<(), String> {
    let layer = doc.layer.ok_or("no layer")?;
    let (a, b) = marked(doc);
    let s = &mut doc.sprite;
    let err = |e: xd_art_doc::Error| e.to_string();
    let run = |s: &mut xd_art_doc::sprite::Sprite,
               label: &str,
               f: &mut dyn FnMut(&mut xd_art_doc::sprite::Sprite) -> xd_art_doc::Result<()>|
     -> Result<(), String> {
        s.begin(label);
        match f(s) {
            Ok(()) => {
                s.commit();
                Ok(())
            }
            Err(e) => {
                s.rollback();
                Err(err(e))
            }
        }
    };
    match op {
        CelOp::Link => {
            if s.cel(layer, a).is_none() {
                return Err("the first marked frame has no cel".into());
            }
            run(s, "link cel", &mut |s| {
                for f in a + 1..=b {
                    s.link_cel(layer, a, f)?;
                }
                Ok(())
            })?;
        }
        CelOp::Unlink => run(s, "unlink cel", &mut |s| {
            for f in a..=b {
                if s.cel(layer, f).is_some() {
                    s.unlink_cel(layer, f)?;
                }
            }
            Ok(())
        })?,
        CelOp::Clear => run(s, "clear cel", &mut |s| {
            for f in a..=b {
                s.clear_cel(layer, f);
            }
            Ok(())
        })?,
        CelOp::Copy => {
            *clip = Some(Copied {
                layer,
                frames: (a..=b).collect(),
            });
            return Ok(());
        }
        CelOp::Paste => {
            let c = clip.as_ref().ok_or("no cels copied")?;
            if s.layer(c.layer).is_none() {
                return Err("the copied cels are gone".into());
            }
            let at = doc.frame;
            let need = at + c.frames.len();
            let from = c.clone();
            run(s, "paste cel", &mut |s| {
                while s.frame_count() < need {
                    s.add_frame(s.frame_count());
                }
                // Copied cels that were linked to each other stay linked to each other
                // (not to the originals): the first gets a copy, the rest link to it.
                let sources: Vec<Option<xd_art_doc::sprite::ImageId>> = from
                    .frames
                    .iter()
                    .map(|&f| s.cel(from.layer, f).map(|c| c.image))
                    .collect();
                let mut first: std::collections::HashMap<xd_art_doc::sprite::ImageId, usize> =
                    std::collections::HashMap::new();
                for (i, img) in sources.into_iter().enumerate() {
                    let to = at + i;
                    match img {
                        None => s.clear_cel(layer, to),
                        Some(id) => match first.get(&id) {
                            Some(&done) => s.link_cel(layer, done, to)?,
                            None => {
                                s.copy_cel((from.layer, from.frames[i]), (layer, to))?;
                                first.insert(id, to);
                            }
                        },
                    }
                }
                Ok(())
            })?;
        }
        CelOp::Opacity(v) => {
            if s.cel(layer, doc.frame).is_none() {
                return Err("no cel here".into());
            }
            s.set_cel_opacity(layer, doc.frame, v);
        }
        CelOp::Move(from, to) => {
            if from == to {
                return Ok(());
            }
            s.move_cel(from, to).map_err(err)?;
            doc.frame = to.1;
            doc.layer = Some(to.0);
        }
        CelOp::CopyTo(from, to) => {
            if from == to {
                return Ok(());
            }
            s.copy_cel(from, to).map_err(err)?;
            doc.frame = to.1;
            doc.layer = Some(to.0);
        }
    }
    doc.refresh();
    Ok(())
}

/// A cel being dragged in the timeline.
#[derive(Clone, Debug)]
pub struct CelDrag(pub LayerId, pub usize);

impl Render for CelDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = crate::shell::colors(cx);
        div().size(px(10.0)).rounded_full().bg(t.accent)
    }
}

impl Studio {
    /// Applies a cel change to the active document and shows any error.
    pub(crate) fn cel_op(&mut self, op: CelOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            if let Err(e) = apply(doc, &mut self.cel_clip, op) {
                self.notice = Some(tr(&e).to_owned().into());
            }
        }
        cx.notify();
    }

    /// The cel buttons under the frame buttons.
    pub(crate) fn cel_buttons(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let opacity = doc
            .layer
            .and_then(|l| doc.sprite.cel(l, doc.frame))
            .map(|c| c.opacity);
        let button = |id: &'static str, label: &'static str, op: CelOp| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| s.cel_op(op, cx)))
                .child(tr(label).to_owned())
        };
        let step = |id: &'static str, by: i32, v: u8| {
            let next = (i32::from(v) + by).clamp(0, 255) as u8;
            button(id, if by < 0 { "-" } else { "+" }, CelOp::Opacity(next))
        };
        div()
            .h(px(20.0))
            .flex()
            .items_center()
            .gap_1()
            .px_1()
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(div().text_color(t.muted).child(tr("cels").to_owned()))
            .child(button("cel-link", mark("link"), CelOp::Link))
            .child(button("cel-unlink", mark("unlink"), CelOp::Unlink))
            .child(button("cel-clear", mark("clear"), CelOp::Clear))
            .child(button("cel-copy", mark("copy"), CelOp::Copy))
            .child(button("cel-paste", mark("paste"), CelOp::Paste))
            .child(div().flex_1())
            .children(opacity.map(|v| {
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(tr("cel opacity").to_owned()),
                    )
                    .child(step("cel-less", -13, v))
                    .child(
                        div()
                            .font(theme::number_font())
                            .child(fill(tr("{0}%"), &[&((u32::from(v) * 100 + 127) / 255)])),
                    )
                    .child(step("cel-more", 13, v))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;
    use xd_art_doc::image::Rect;

    fn doc() -> Session {
        let mut d = Session::blank(4, 4, ColorMode::Rgba, 1).unwrap();
        for _ in 0..3 {
            d.sprite.add_frame(1);
        }
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        d.sprite.ensure_cel(l, 0, Rect::new(0, 0, 2, 2)).unwrap();
        d.sprite.commit();
        d
    }

    #[test]
    fn link_unlink_and_clear_the_marked_frames() {
        let mut d = doc();
        let l = d.layer.unwrap();
        let mut clip = None;
        d.frames = Some((0, 2));
        apply(&mut d, &mut clip, CelOp::Link).unwrap();
        let img = d.sprite.cel(l, 0).unwrap().image;
        assert_eq!(d.sprite.cel(l, 2).unwrap().image, img);
        apply(&mut d, &mut clip, CelOp::Unlink).unwrap();
        assert!(!d.sprite.is_linked(d.sprite.cel(l, 1).unwrap().image));
        d.frames = Some((1, 2));
        apply(&mut d, &mut clip, CelOp::Clear).unwrap();
        assert!(d.sprite.cel(l, 1).is_none() && d.sprite.cel(l, 2).is_none());
        d.frames = Some((2, 3));
        assert!(
            apply(&mut d, &mut clip, CelOp::Link).is_err(),
            "no cel to link from"
        );
    }

    #[test]
    fn unlinking_undoes_and_separates_the_pixels() {
        use xd_art_doc::image::Rect;
        let mut d = doc();
        let l = d.layer.unwrap();
        let mut clip = None;
        d.frames = Some((0, 1));
        apply(&mut d, &mut clip, CelOp::Link).unwrap();
        let shared = d.sprite.cel(l, 0).unwrap().image;
        apply(&mut d, &mut clip, CelOp::Unlink).unwrap();
        d.sprite.undo();
        assert_eq!(
            d.sprite.cel(l, 1).unwrap().image,
            shared,
            "undo links them again"
        );
        d.sprite.redo();
        // Drawing on frame 1 now leaves frame 0 alone.
        let c1 = *d.sprite.cel(l, 1).unwrap();
        let before = d.sprite.cel_image(l, 0).unwrap().clone();
        d.sprite.begin("x");
        d.sprite.edit(c1.image, Rect::new(0, 0, 1, 1)).unwrap().set(
            0,
            0,
            xd_art_doc::color::pack([1, 2, 3, 255]),
        );
        d.sprite.commit();
        assert_eq!(d.sprite.cel_image(l, 0).unwrap(), &before);
    }

    #[test]
    fn pasted_cels_keep_their_links_among_themselves() {
        let mut d = doc();
        let l = d.layer.unwrap();
        let mut clip = None;
        d.frames = Some((0, 1));
        apply(&mut d, &mut clip, CelOp::Link).unwrap();
        apply(&mut d, &mut clip, CelOp::Copy).unwrap();
        d.frames = None;
        d.frame = 2;
        apply(&mut d, &mut clip, CelOp::Paste).unwrap();
        let img = |d: &Session, f| d.sprite.cel(l, f).unwrap().image;
        assert_eq!(img(&d, 2), img(&d, 3), "the pasted pair is linked");
        assert_ne!(img(&d, 2), img(&d, 0), "but not to the originals");
        // Copying one cel by dragging with Alt leaves the source in place.
        apply(&mut d, &mut clip, CelOp::CopyTo((l, 0), (l, 1))).unwrap();
        assert!(d.sprite.cel(l, 0).is_some() && d.sprite.cel(l, 1).is_some());
        assert_ne!(img(&d, 1), img(&d, 0));
    }

    #[test]
    fn copy_and_paste_add_frames_when_needed() {
        let mut d = doc();
        let l = d.layer.unwrap();
        let mut clip = None;
        assert!(apply(&mut d, &mut clip, CelOp::Paste).is_err());
        d.frames = Some((0, 1));
        apply(&mut d, &mut clip, CelOp::Copy).unwrap();
        d.frame = 3;
        apply(&mut d, &mut clip, CelOp::Paste).unwrap();
        assert_eq!(d.sprite.frame_count(), 5);
        assert!(d.sprite.cel(l, 3).is_some());
        assert!(d.sprite.cel(l, 4).is_none(), "frame 1 had no cel");
        assert_ne!(
            d.sprite.cel(l, 3).unwrap().image,
            d.sprite.cel(l, 0).unwrap().image,
            "pasted cels have their own image"
        );
        d.sprite.undo();
        assert_eq!(d.sprite.frame_count(), 4, "one undo step");
    }

    #[test]
    fn opacity_and_moving() {
        let mut d = doc();
        let l = d.layer.unwrap();
        let mut clip = None;
        d.frame = 0;
        apply(&mut d, &mut clip, CelOp::Opacity(100)).unwrap();
        assert_eq!(d.sprite.cel(l, 0).unwrap().opacity, 100);
        d.frame = 1;
        assert!(apply(&mut d, &mut clip, CelOp::Opacity(5)).is_err());
        apply(&mut d, &mut clip, CelOp::Move((l, 0), (l, 2))).unwrap();
        assert!(d.sprite.cel(l, 0).is_none());
        assert_eq!(d.sprite.cel(l, 2).unwrap().opacity, 100);
        assert_eq!(d.frame, 2);
    }
}
