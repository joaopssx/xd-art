//! The gradient map dialog: maps the active layer through the gradient editor's
//! gradient by a chosen channel, in the frame on screen or every frame.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_paint::filter::Target;
use xd_art_paint::gradmap::{Channel, Map, map_in};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug, Default)]
pub struct MapDialog {
    /// The channel read.
    pub channel: Channel,
    /// Read it inverted.
    pub invert: bool,
    /// Keep each pixel's alpha.
    pub keep_alpha: bool,
    /// Keep each pixel's lightness.
    pub keep_lightness: bool,
    /// Bring results to the sprite's palette.
    pub snap: bool,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
}

/// The channel names, in [`Channel::ALL`] order.
const CHANNELS: [&str; 6] = [
    mark("lightness"),
    mark("average"),
    mark("red"),
    mark("green"),
    mark("blue"),
    mark("alpha"),
];

/// A chip: its label, whether it is on, and what a click flips.
type Toggle = (&'static str, bool, fn(&mut MapDialog));

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_map_dialog(&mut self, cx: &mut Context<Self>) {
        if self.map_dlg.take().is_none() && self.doc().is_some() {
            self.map_dlg = Some(MapDialog {
                keep_alpha: true,
                ..MapDialog::default()
            });
        }
        cx.notify();
    }

    fn run_map(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.map_dlg.clone() else {
            return;
        };
        let g = self.gradient.gradient.clone();
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let snap = d.snap.then(|| {
            doc.sprite
                .palette()
                .colors()
                .map(|c| [c[0], c[1], c[2]])
                .collect::<Vec<_>>()
        });
        let m = Map {
            channel: d.channel,
            invert: d.invert,
            keep_alpha: d.keep_alpha,
            keep_lightness: d.keep_lightness,
            snap,
        };
        let frames = if d.all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        let target = Target {
            layers: vec![layer],
            frames,
            ..Target::default()
        };
        if let Err(e) = map_in(&mut doc.sprite, &target, &g, &m) {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn tweak_map(&mut self, f: impl FnOnce(&mut MapDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.map_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn map_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.map_dlg.as_ref()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let channels = row().children(Channel::ALL.into_iter().zip(CHANNELS).enumerate().map(
            |(i, (c, label))| {
                form::chip(("map-channel", i), tr(label).to_owned(), d.channel == c, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_map(|d| d.channel = c, cx)))
            },
        ));
        let toggles: [Toggle; 5] = [
            (mark("invert"), d.invert, |d| d.invert = !d.invert),
            (mark("keep alpha"), d.keep_alpha, |d| {
                d.keep_alpha = !d.keep_alpha
            }),
            (mark("keep lightness"), d.keep_lightness, |d| {
                d.keep_lightness = !d.keep_lightness;
            }),
            (mark("snap to the palette"), d.snap, |d| d.snap = !d.snap),
            (mark("every frame"), d.all_frames, |d| {
                d.all_frames = !d.all_frames
            }),
        ];
        let toggles = row().children(toggles.into_iter().enumerate().map(
            |(i, (label, on, set))| {
                form::chip(("map-toggle", i), tr(label).to_owned(), on, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_map(set, cx)))
            },
        ));
        Some(
            panel("map-dialog", tr("gradient map").to_owned(), 300.0, t)
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("the gradient from the gradient editor, read by").to_owned()),
                )
                .child(channels)
                .child(toggles)
                .child(
                    row()
                        .child(
                            form::button("map-apply", tr("apply").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.run_map(cx))),
                        )
                        .child(
                            form::button("map-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_map_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
