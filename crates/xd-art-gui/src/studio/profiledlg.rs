//! The color profile dialog: the sprite's profile, and assigning another one (the
//! numbers stay) or converting to it (the look stays).

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_core::profile::Profile;
use xd_art_paint::profile::{assign, convert_to, profile};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProfileDialog {
    /// The profile chosen to assign or convert to.
    pub chosen: Profile,
}

/// A profile's name in the dialog.
fn label(p: Profile) -> &'static str {
    match p {
        Profile::Srgb => mark("sRGB"),
        Profile::LinearSrgb => mark("linear sRGB"),
        Profile::DisplayP3 => mark("Display P3"),
        Profile::None => mark("no profile"),
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_profile_dialog(&mut self, cx: &mut Context<Self>) {
        if self.profile_dlg.take().is_none() {
            let Some(doc) = self.doc() else {
                return;
            };
            self.profile_dlg = Some(ProfileDialog {
                chosen: profile(&doc.sprite),
            });
        }
        cx.notify();
    }

    /// Assigns the chosen profile, or converts to it with `convert`, and closes.
    fn finish_profile(&mut self, convert: bool, cx: &mut Context<Self>) {
        let Some(d) = self.profile_dlg.take() else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if convert {
            match convert_to(&mut doc.sprite, d.chosen) {
                Ok(n) => self.notice = Some(fill(tr("{0} colors changed"), &[&n]).into()),
                Err(e) => self.notice = Some(e.to_string().into()),
            }
        } else {
            assign(&mut doc.sprite, d.chosen);
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn profile_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.profile_dlg?;
        let now = profile(&self.doc()?.sprite);
        let choices =
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(Profile::ALL.into_iter().enumerate().map(|(i, p)| {
                    form::chip(("profile", i), tr(label(p)).to_owned(), d.chosen == p, t).on_click(
                        cx.listener(move |s, _, _, cx| {
                            if let Some(d) = s.profile_dlg.as_mut() {
                                d.chosen = p;
                            }
                            cx.notify();
                        }),
                    )
                }));
        Some(
            panel("profile-dialog", tr("color profile").to_owned(), 300.0, t)
                .child(div().text_color(t.text).child(fill(tr("this sprite: {0}"), &[&tr(label(now))])))
                .children(self.doc().is_some_and(|doc| {
                    now == Profile::None && doc.sprite.kept().iter().any(|(k, _)| *k == xd_art_fmt::png::ICC)
                }).then(|| {
                    div().text_color(t.danger).child(tr(
                        "the file's own color profile is kept with the sprite, but xd-art does not know it",
                    ).to_owned())
                }))
                .child(choices)
                .child(div().text_color(t.muted).child(tr(
                    "assign keeps the numbers and changes how they are read; convert changes the numbers so the colors look the same",
                ).to_owned()))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            form::button("profile-assign", tr("assign").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.finish_profile(false, cx))),
                        )
                        .child(
                            form::button("profile-convert", tr("convert").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.finish_profile(true, cx))),
                        )
                        .child(
                            form::button("profile-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_profile_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
