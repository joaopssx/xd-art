//! The time gradient dialog: runs the gradient editor's gradient over a range of frames
//! of the active layer, as a fill, a tint with a blend mode, or a color replacement,
//! optionally looping back.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_doc::layer::Blend;
use xd_art_paint::timegrad::{Use, time_gradient};
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// Which frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Range {
    /// Every frame.
    #[default]
    All,
    /// The frames marked in the timeline.
    Marked,
    /// The frames of tag `i`.
    Tag(usize),
}

/// What the color does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// Fills.
    #[default]
    Fill,
    /// Tints with the blend.
    Tint,
    /// Replaces the background color.
    Replace,
}

/// The open dialog.
#[derive(Clone, Debug)]
pub struct TimeDialog {
    /// The frames.
    pub range: Range,
    /// What the color does.
    pub how: How,
    /// The blend of a tint.
    pub blend: Blend,
    /// A tint's opacity in quarters.
    pub opacity: u8,
    /// There and back.
    pub looped: bool,
}

impl Default for TimeDialog {
    fn default() -> Self {
        Self {
            range: Range::All,
            how: How::Tint,
            blend: Blend::Multiply,
            opacity: 4,
            looped: false,
        }
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_time_dialog(&mut self, cx: &mut Context<Self>) {
        if self.time_dlg.take().is_none() && self.doc().is_some() {
            self.time_dlg = Some(TimeDialog::default());
        }
        cx.notify();
    }

    /// The frames `d` picks in the active document.
    fn time_frames(&self, d: &TimeDialog) -> Vec<usize> {
        let Some(doc) = self.doc() else {
            return Vec::new();
        };
        let n = doc.sprite.frame_count();
        let span = match d.range {
            Range::All => Some((0, n.saturating_sub(1))),
            Range::Marked => doc.frames,
            Range::Tag(i) => doc.sprite.tags().get(i).map(|t| (t.from, t.to)),
        };
        span.map_or_else(Vec::new, |(a, b)| {
            (a.min(b)..=a.max(b).min(n.saturating_sub(1))).collect()
        })
    }

    fn run_time(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.time_dlg.clone() else {
            return;
        };
        let frames = self.time_frames(&d);
        let g = self.gradient.gradient.clone();
        let bg = self.tools.bg;
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let how = match d.how {
            How::Fill => Use::Fill,
            How::Tint => Use::Tint(d.blend, (u16::from(d.opacity) * 255 / 4) as u8),
            How::Replace => Use::Replace(bg),
        };
        if let Err(e) = time_gradient(&mut doc.sprite, layer, &frames, &g, how, d.looped) {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn tweak_time(&mut self, f: impl FnOnce(&mut TimeDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.time_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn time_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.time_dlg.as_ref()?;
        let doc = self.doc()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let chip = |id: (&'static str, usize),
                    label: String,
                    on: bool,
                    set: Box<dyn Fn(&mut TimeDialog)>| {
            form::chip(id, label, on, t)
                .on_click(cx.listener(move |s, _, _, cx| s.tweak_time(|d| set(d), cx)))
        };
        let mut ranges = row()
            .child(chip(
                ("time-range", 0),
                tr("every frame").to_owned(),
                d.range == Range::All,
                Box::new(|d| d.range = Range::All),
            ))
            .child(chip(
                ("time-range", 1),
                tr("marked frames").to_owned(),
                d.range == Range::Marked,
                Box::new(|d| d.range = Range::Marked),
            ));
        for (i, tag) in doc.sprite.tags().iter().enumerate() {
            ranges = ranges.child(chip(
                ("time-tag", i),
                tag.name.clone(),
                d.range == Range::Tag(i),
                Box::new(move |d| d.range = Range::Tag(i)),
            ));
        }
        let hows = row()
            .child(chip(
                ("time-how", 0),
                tr("fill").to_owned(),
                d.how == How::Fill,
                Box::new(|d| d.how = How::Fill),
            ))
            .child(chip(
                ("time-how", 1),
                tr("tint").to_owned(),
                d.how == How::Tint,
                Box::new(|d| d.how = How::Tint),
            ))
            .child(chip(
                ("time-how", 2),
                tr("replace the background color").to_owned(),
                d.how == How::Replace,
                Box::new(|d| d.how = How::Replace),
            ));
        let blends = (d.how == How::Tint).then(|| {
            let (om, ov, op) =
                form::stepper("time-opacity", format!("{}%", u16::from(d.opacity) * 25), t);
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    row().children(Blend::ALL.into_iter().enumerate().map(|(i, b)| {
                        chip(
                            ("time-blend", i),
                            tr(super::layers::blend_name(b)).to_owned(),
                            d.blend == b,
                            Box::new(move |d| d.blend = b),
                        )
                    })),
                )
                .child(
                    row()
                        .child(div().text_color(t.muted).child(tr("opacity").to_owned()))
                        .child(om.on_click(cx.listener(|s, _, _, cx| {
                            s.tweak_time(|d| d.opacity = d.opacity.saturating_sub(1).max(1), cx)
                        })))
                        .child(ov)
                        .child(op.on_click(cx.listener(|s, _, _, cx| {
                            s.tweak_time(|d| d.opacity = (d.opacity + 1).min(4), cx)
                        }))),
                )
        });
        let count = self.time_frames(d).len();
        Some(
            panel("time-dialog", tr("time gradient").to_owned(), 320.0, t)
                .child(div().text_color(t.muted).child(
                    tr("each frame takes one color of the gradient editor's gradient").to_owned(),
                ))
                .child(ranges)
                .child(
                    div()
                        .text_color(t.muted)
                        .child(fill(tr("{0} frames"), &[&count])),
                )
                .child(hows)
                .children(blends)
                .child(row().child(chip(
                    ("time-loop", 0),
                    tr("loop back to the start").to_owned(),
                    d.looped,
                    Box::new(|d| d.looped = !d.looped),
                )))
                .child(
                    row()
                        .child(
                            form::button("time-apply", tr("apply").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.run_time(cx))),
                        )
                        .child(
                            form::button("time-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_time_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
