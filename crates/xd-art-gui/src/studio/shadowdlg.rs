//! The cast shadow dialog: a shadow of the active layer's silhouette on a new layer
//! called "shadow" under it, in the frame on screen or every frame, as one undo step.
//! The colors are the background color, and the foreground color for the far half when
//! two are wanted; they can be brought to the palette.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_doc::image::Rect;
use xd_art_paint::shadow::{Fall, Shadow, shadow, snap};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShadowDialog {
    /// The direction.
    pub dir: (i32, i32),
    /// How far.
    pub length: u32,
    /// Cast or on the ground.
    pub ground: bool,
    /// Two colors.
    pub two: bool,
    /// Bring the colors to the palette.
    pub snap: bool,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
}

impl Default for ShadowDialog {
    fn default() -> Self {
        Self {
            dir: (1, 1),
            length: 3,
            ground: false,
            two: false,
            snap: true,
            all_frames: false,
        }
    }
}

/// The eight directions with their arrows, in reading order round the middle.
const DIRS: [((i32, i32), &str); 8] = [
    ((-1, -1), "\u{2196}"),
    ((0, -1), "\u{2191}"),
    ((1, -1), "\u{2197}"),
    ((-1, 0), "\u{2190}"),
    ((1, 0), "\u{2192}"),
    ((-1, 1), "\u{2199}"),
    ((0, 1), "\u{2193}"),
    ((1, 1), "\u{2198}"),
];

/// A chip: its label, whether it is on, and what a click flips.
type Toggle = (&'static str, bool, fn(&mut ShadowDialog));

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_shadow_dialog(&mut self, cx: &mut Context<Self>) {
        if self.shadow_dlg.take().is_none() && self.doc().is_some() {
            self.shadow_dlg = Some(ShadowDialog::default());
        }
        cx.notify();
    }

    fn run_shadow(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.shadow_dlg else {
            return;
        };
        let (fg, bg) = (self.tools.fg, self.tools.bg);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(source) = doc.layer else {
            return;
        };
        let o = Shadow {
            dir: d.dir,
            length: d.length,
            fall: if d.ground { Fall::Ground } else { Fall::Cast },
            colors: (bg, d.two.then_some(fg)),
        };
        let pal: Vec<[u8; 3]> = doc
            .sprite
            .palette()
            .colors()
            .map(|c| [c[0], c[1], c[2]])
            .collect();
        let frames: Vec<usize> = if d.all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        let s = &mut doc.sprite;
        let (w, h) = s.size();
        let pictures: Vec<(usize, xd_art_doc::image::Image)> = frames
            .iter()
            .filter_map(|&f| {
                let img = shadow(&xd_art_paint::filter::cel_canvas(s, source, f), &o).ok()?;
                Some((f, if d.snap { snap(&img, &pal) } else { img }))
            })
            .collect();
        let parent = s.layer(source).and_then(|l| l.parent);
        let at = s
            .children(parent)
            .iter()
            .position(|&c| c == source)
            .unwrap_or(0);
        s.begin("cast shadow");
        let made = (|| {
            let layer = s.add_layer("shadow", parent, at)?;
            for (f, img) in &pictures {
                let id = s.ensure_cel(layer, *f, Rect::new(0, 0, w, h))?;
                let values: Vec<(i32, i32, u32)> = (0..h as i32)
                    .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                    .map(|(x, y)| {
                        (
                            x,
                            y,
                            s.value(xd_art_doc::color::unpack(img.at(x as u32, y as u32))),
                        )
                    })
                    .collect();
                if let Some(cel) = s.edit(id, Rect::new(0, 0, w, h)) {
                    for (x, y, v) in values {
                        cel.set(x, y, v);
                    }
                }
            }
            Ok::<_, xd_art_doc::Error>(layer)
        })();
        match made {
            Ok(_) => s.commit(),
            Err(e) => {
                s.rollback();
                self.notice = Some(e.to_string().into());
            }
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn tweak_shadow(&mut self, f: impl FnOnce(&mut ShadowDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.shadow_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn shadow_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.shadow_dlg?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let dirs = div().flex().flex_wrap().w(gpui::px(90.0)).gap_1().children(
            DIRS.iter().enumerate().map(|(i, &(dir, arrow))| {
                form::chip(("shadow-dir", i), arrow.to_owned(), d.dir == dir, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_shadow(|d| d.dir = dir, cx)))
            }),
        );
        let (lm, lv, lp) = form::stepper("shadow-length", d.length.to_string(), t);
        let length = row()
            .child(div().text_color(t.muted).child(tr("length").to_owned()))
            .child(lm.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_shadow(|d| d.length = d.length.saturating_sub(1).max(1), cx)
            })))
            .child(lv)
            .child(lp.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_shadow(|d| d.length = (d.length + 1).min(64), cx)
            })));
        let toggles: [Toggle; 4] = [
            (mark("on the ground"), d.ground, |d| d.ground = !d.ground),
            (
                mark("two colors, far half in the foreground color"),
                d.two,
                |d| d.two = !d.two,
            ),
            (mark("snap to the palette"), d.snap, |d| d.snap = !d.snap),
            (mark("every frame"), d.all_frames, |d| {
                d.all_frames = !d.all_frames
            }),
        ];
        let toggles =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(
                    toggles
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, on, set))| {
                            form::chip(("shadow-toggle", i), tr(label).to_owned(), on, t)
                                .on_click(cx.listener(move |s, _, _, cx| s.tweak_shadow(set, cx)))
                        }),
                );
        Some(
            panel("shadow-dialog", tr("cast shadow").to_owned(), 300.0, t)
                .child(div().text_color(t.muted).child(tr("a shadow of the active layer, in the background color, on a new layer under it").to_owned()))
                .child(row().child(dirs).child(length))
                .child(toggles)
                .child(
                    row()
                        .child(form::button("shadow-apply", tr("apply").to_owned(), t).on_click(cx.listener(|s, _, _, cx| s.run_shadow(cx))))
                        .child(form::button("shadow-close", tr("close").to_owned(), t).on_click(cx.listener(|s, _, _, cx| s.toggle_shadow_dialog(cx)))),
                )
                .into_any_element(),
        )
    }
}
