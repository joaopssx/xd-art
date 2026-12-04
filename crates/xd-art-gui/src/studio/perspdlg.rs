//! Perspective guides in Studio: the dialog that sets them up, their drawing over the
//! canvas, and dragging their vanishing points and horizon on it.
//!
//! While the guides are shown, a press within a few screen pixels of a vanishing point
//! (or of the horizon, away from the points) drags it instead of drawing; the guides
//! are saved with the document and every change is an undo step.

use gpui::{AnyElement, Bounds, Context, PathBuilder, Pixels, Window, div, point, prelude::*, px};
use xd_art_doc::perspective::{Mode, Perspective};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;
use super::canvas::Camera;

/// The open dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PerspDialog;

/// What a press on the canvas grabbed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// The first or the second vanishing point.
    Point(u8),
    /// The horizon.
    Horizon,
}

/// Screen pixels within which a press grabs a point or the horizon.
const REACH: f32 = 8.0;

/// What a press at sprite position `at` grabs of `p`, seen at `zoom`.
#[must_use]
pub fn grip(p: &Perspective, at: (f32, f32), zoom: f32) -> Option<Grip> {
    let reach = REACH / zoom.max(0.01);
    let points = p.points();
    for (i, v) in points.iter().enumerate() {
        if (v.0 - at.0).hypot(v.1 - at.1) <= reach {
            return Some(Grip::Point(i as u8));
        }
    }
    ((at.1 - p.horizon).abs() <= reach).then_some(Grip::Horizon)
}

/// `p` with grip `g` moved to sprite position `at`.
#[must_use]
pub fn moved(mut p: Perspective, g: Grip, at: (f32, f32)) -> Perspective {
    match g {
        Grip::Point(0) => {
            p.a.0 = at.0;
            p.set_horizon(at.1);
        }
        Grip::Point(_) => {
            p.b.0 = at.0;
            p.set_horizon(at.1);
        }
        Grip::Horizon => p.set_horizon(at.1),
    }
    p
}

/// Paints the guides of `p` over the canvas at `b` seen through `cam`: the horizon
/// across, and from each vanishing point a fan of lines every 10 degrees.
pub fn paint(
    p: &Perspective,
    cam: Camera,
    b: Bounds<Pixels>,
    window: &mut Window,
    color: gpui::Hsla,
) {
    let at = |x: f32, y: f32| {
        let (sx, sy) = cam.to_canvas((x, y));
        b.origin + point(px(sx), px(sy))
    };
    let far =
        (f32::from(b.size.width) + f32::from(b.size.height)) / cam.zoom.max(0.01) * 2.0 + 4000.0;
    let mut line = |from: (f32, f32), to: (f32, f32)| {
        let mut pb = PathBuilder::stroke(px(1.0));
        pb.move_to(at(from.0, from.1));
        pb.line_to(at(to.0, to.1));
        if let Ok(path) = pb.build() {
            window.paint_path(path, color);
        }
    };
    line((-far, p.horizon), (far, p.horizon));
    for v in p.points() {
        for k in 0..36 {
            let r = (k as f32 * 10.0).to_radians();
            line(v, (v.0 + r.cos() * far, v.1 + r.sin() * far));
        }
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_persp_dialog(&mut self, cx: &mut Context<Self>) {
        if self.persp_dlg.take().is_none() && self.doc().is_some() {
            self.persp_dlg = Some(PerspDialog);
        }
        cx.notify();
    }

    fn set_persp(
        &mut self,
        f: impl FnOnce(Option<Perspective>, (u32, u32)) -> Option<Perspective>,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let next = f(doc.sprite.perspective(), doc.sprite.size());
        doc.sprite.set_perspective(next);
        cx.notify();
    }

    /// Grabs a vanishing point or the horizon under sprite position `at`, when the guides
    /// are shown; true when it did.
    pub(crate) fn grab_persp(&mut self, at: (f32, f32), cx: &mut Context<Self>) -> bool {
        let Some(doc) = self.doc() else {
            return false;
        };
        let Some(p) = doc.sprite.perspective().filter(|p| p.shown) else {
            return false;
        };
        let Some(g) = grip(&p, at, doc.camera.zoom) else {
            return false;
        };
        self.drag = Some(super::panels::Drag::Perspective(g));
        self.persp_dragging = false;
        cx.notify();
        true
    }

    /// Follows a drag of grip `g` to window point `position`.
    pub(crate) fn drag_persp(
        &mut self,
        g: Grip,
        position: gpui::Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self
            .pointer(
                position,
                super::input::Button::Primary,
                gpui::Modifiers::default(),
            )
            .map(|p| p.at)
        else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if let Some(p) = doc.sprite.perspective() {
            // Each move replaces the last one, so a whole drag is one undo step.
            let snapped = (at.0.round(), at.1.round());
            let next = moved(p, g, snapped);
            if next != p {
                if doc.sprite.history().done().last() == Some("perspective guides")
                    && self.persp_dragging
                {
                    doc.sprite.undo();
                }
                doc.sprite.set_perspective(Some(next));
                self.persp_dragging = true;
            }
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn persp_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.persp_dlg?;
        let p = self.doc()?.sprite.perspective();
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let mode = p.map(|p| p.mode);
        let modes = row().children(
            [
                (Mode::One, mark("one point")),
                (Mode::Two, mark("two points")),
                (Mode::Horizon, mark("horizon only")),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (m, label))| {
                form::chip(("persp-mode", i), tr(label).to_owned(), mode == Some(m), t).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.set_persp(
                            move |p, (w, h)| {
                                Some(match p {
                                    Some(p) if p.mode != Mode::Two && m != Mode::Two => {
                                        Perspective { mode: m, ..p }
                                    }
                                    _ => Perspective::for_canvas(w, h, m),
                                })
                            },
                            cx,
                        );
                    }),
                )
            }),
        );
        let flags = p.map(|p| {
            row()
                .child(
                    form::chip("persp-shown", tr("show the guides").to_owned(), p.shown, t)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.set_persp(
                                |p, _| {
                                    p.map(|p| Perspective {
                                        shown: !p.shown,
                                        ..p
                                    })
                                },
                                cx,
                            );
                        })),
                )
                .child(
                    form::chip("persp-snap", tr("lines snap to them").to_owned(), p.snap, t)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.set_persp(|p, _| p.map(|p| Perspective { snap: !p.snap, ..p }), cx);
                        })),
                )
                .child(
                    form::button("persp-remove", tr("remove").to_owned(), t).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.set_persp(|_, _| None, cx);
                        },
                    )),
                )
        });
        Some(
            panel("persp-dialog", tr("perspective guides").to_owned(), 300.0, t)
                .child(div().text_color(t.muted).child(
                    tr("drag a vanishing point or the horizon on the canvas; the line tool follows the guides (Shift locks angles instead)").to_owned(),
                ))
                .child(modes)
                .children(flags)
                .child(form::button("persp-close", tr("close").to_owned(), t).on_click(cx.listener(|s, _, _, cx| s.toggle_persp_dialog(cx))))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_grab_points_before_the_horizon_and_moves_keep_them_level() {
        let p = Perspective::for_canvas(60, 30, Mode::Two);
        assert_eq!(grip(&p, (p.a.0 + 0.3, p.a.1), 8.0), Some(Grip::Point(0)));
        assert_eq!(grip(&p, (p.b.0, p.b.1 - 0.5), 8.0), Some(Grip::Point(1)));
        assert_eq!(grip(&p, (20.0, p.horizon + 0.4), 8.0), Some(Grip::Horizon));
        assert_eq!(grip(&p, (20.0, p.horizon + 5.0), 8.0), None);
        let m = moved(p, Grip::Point(1), (70.0, 4.0));
        assert_eq!((m.b, m.a.1, m.horizon), ((70.0, 4.0), 4.0, 4.0));
        let h = moved(p, Grip::Horizon, (3.0, 12.0));
        assert_eq!((h.a.0, h.a.1, h.b.1), (p.a.0, 12.0, 12.0));
    }
}
