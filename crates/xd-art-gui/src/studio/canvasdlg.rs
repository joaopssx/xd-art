//! The canvas dialog (Ctrl+Alt+C): the canvas size with an anchor, crop to the
//! selection, trim, flips and quarter turns of the whole sprite, and scaling it with
//! nearest neighbour, Scale2x or EPX. Every change is one undo step.

use gpui::{AnyElement, Context, Entity, div, prelude::*, px};
use xd_art_doc::canvas::Anchor;
use xd_art_paint::scale::Method;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::slider::{Slider, SliderSpec};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// A change to the whole canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanvasOp {
    /// New size, keeping the anchored part in place.
    Resize(u32, u32, Anchor),
    /// Only the selection's bounds stay.
    Crop,
    /// Cut away the empty border.
    Trim,
    /// Trim keeping this many empty pixels around.
    TrimMargin(u32),
    /// Shrink each cel to what it draws.
    TrimCels,
    /// Mirror, left to right when `true`.
    Flip(bool),
    /// Clockwise quarter turns.
    Rotate(u8),
    /// Scale up by a factor with a method.
    Scale(u32, Method),
}

/// Anchors in a 3 by 3 grid, row by row.
pub const ANCHORS: [Anchor; 9] = [
    Anchor::TopLeft,
    Anchor::Top,
    Anchor::TopRight,
    Anchor::Left,
    Anchor::Center,
    Anchor::Right,
    Anchor::BottomLeft,
    Anchor::Bottom,
    Anchor::BottomRight,
];

/// Scale factors offered.
pub const FACTORS: [u32; 4] = [2, 3, 4, 8];

/// Applies `op` to `doc` and redraws all of it.
///
/// # Errors
///
/// The sprite refused the change, for example Scale2x by 3, or a crop without a
/// selection.
pub fn apply(doc: &mut Session, op: CanvasOp) -> Result<(), String> {
    let s = &mut doc.sprite;
    let err = |e: xd_art_doc::Error| e.to_string();
    match op {
        CanvasOp::Resize(w, h, a) => s.resize_canvas(w, h, a).map_err(err)?,
        CanvasOp::Crop => s.crop_to_selection().map_err(err)?,
        CanvasOp::Trim => {
            if !s.trim().map_err(err)? {
                return Err("nothing to trim".into());
            }
        }
        CanvasOp::TrimMargin(m) => {
            if !s.trim_with_margin(m).map_err(err)? {
                return Err("nothing to trim".into());
            }
        }
        CanvasOp::TrimCels => {
            if s.trim_cels() == 0 {
                return Err("nothing to trim".into());
            }
        }
        CanvasOp::Flip(h) => s.flip(h),
        CanvasOp::Rotate(q) => s.rotate(q),
        CanvasOp::Scale(k, m) => {
            xd_art_paint::scale::scale_sprite(s, k, m).map_err(|e| e.to_string())?;
        }
    }
    doc.fitted = true;
    doc.view.invalidate_all(&doc.sprite);
    doc.refresh();
    Ok(())
}

/// The dialog while it is open.
pub struct CanvasDialog {
    width: Entity<Slider>,
    height: Entity<Slider>,
    /// Where the old canvas stays.
    pub anchor: Anchor,
    /// Scale factor.
    pub factor: u32,
    /// Scale method.
    pub method: Method,
}

fn side(label: &'static str, v: u32, cx: &mut Context<Studio>) -> Entity<Slider> {
    let spec = SliderSpec {
        label: tr(label).into(),
        min: 1.0,
        max: 4096.0,
        step: 1.0,
        default: v as f32,
        unit: "px",
        decimals: 0,
    };
    cx.new(|cx| Slider::new(spec, v as f32, cx))
}

/// The resize preview: the new canvas and where the old one lands in it, both scaled
/// to fit `side` pixels, as (x, y, w, h) in that space.
#[must_use]
pub fn diagram(
    old: (u32, u32),
    new: (u32, u32),
    a: Anchor,
    side: f32,
) -> [(f32, f32, f32, f32); 2] {
    let (dx, dy) = a.offset(old, new);
    let (x0, y0) = (dx.min(0), dy.min(0));
    let x1 = (new.0 as i32).max(dx + old.0 as i32);
    let y1 = (new.1 as i32).max(dy + old.1 as i32);
    let k = side / (x1 - x0).max(y1 - y0).max(1) as f32;
    let place = |x: i32, y: i32, w: u32, h: u32| {
        (
            (x - x0) as f32 * k,
            (y - y0) as f32 * k,
            w as f32 * k,
            h as f32 * k,
        )
    };
    [place(0, 0, new.0, new.1), place(dx, dy, old.0, old.1)]
}

fn method_name(m: Method) -> &'static str {
    match m {
        Method::Nearest => mark("nearest"),
        Method::Scale2x => mark("Scale2x"),
        Method::Epx => mark("EPX"),
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_canvas_dialog(&mut self, cx: &mut Context<Self>) {
        if self.canvas_dlg.take().is_some() {
            cx.notify();
            return;
        }
        let Some((w, h)) = self.doc().map(|d| d.sprite.size()) else {
            return;
        };
        self.canvas_dlg = Some(CanvasDialog {
            width: side(mark("width"), w, cx),
            height: side(mark("height"), h, cx),
            anchor: Anchor::Center,
            factor: 2,
            method: Method::Nearest,
        });
        cx.notify();
    }

    /// Applies a canvas change and shows any error.
    pub(crate) fn canvas_op(&mut self, op: CanvasOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            self.input.cancel(doc);
            match apply(doc, op) {
                Ok(()) => {
                    let (w, h) = doc.sprite.size();
                    self.notice = Some(fill(tr("size: {0} x {1}"), &[&w, &h]).into());
                }
                Err(e) => self.notice = Some(tr(&e).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn canvas_dialog_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.canvas_dlg.as_ref()?;
        let button = |id: (&'static str, usize), text: String, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text)
        };
        // Three rows of three: the width fits three cells and the gaps between them.
        let anchors = div().w(px(52.0)).flex().flex_wrap().gap(px(2.0)).children(
            ANCHORS.iter().enumerate().map(|(i, &a)| {
                let on = a == d.anchor;
                div()
                    .id(("anchor", i))
                    .size(px(16.0))
                    .rounded(px(2.0))
                    .border_1()
                    .border_color(t.border)
                    .when(on, |d| d.bg(t.accent))
                    .hover(|d| d.bg(t.elevated))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(d) = s.canvas_dlg.as_mut() {
                            d.anchor = a;
                        }
                        cx.notify();
                    }))
            }),
        );
        let (width, height) = (d.width.clone(), d.height.clone());
        // What the resize would do, drawn small: the new canvas filled, the old one
        // outlined where it would land.
        let new = (
            width.read(cx).value() as u32,
            height.read(cx).value() as u32,
        );
        let old = self.doc().map_or(new, |d| d.sprite.size());
        let [n, o] = diagram(old, new, d.anchor, 56.0);
        let shape = |r: (f32, f32, f32, f32)| {
            div()
                .absolute()
                .left(px(r.0))
                .top(px(r.1))
                .w(px(r.2.max(1.0)))
                .h(px(r.3.max(1.0)))
        };
        let preview = div()
            .relative()
            .size(px(56.0))
            .flex_none()
            .child(shape(n).bg(t.canvas).border_1().border_color(t.accent))
            .child(shape(o).border_1().border_color(t.muted));
        let resize = button(("canvas-resize", 0), tr("resize canvas").to_owned(), false).on_click(
            cx.listener(move |s, _, _, cx| {
                let w = width.read(cx).value() as u32;
                let h = height.read(cx).value() as u32;
                let a = s.canvas_dlg.as_ref().map_or(Anchor::Center, |d| d.anchor);
                s.canvas_op(CanvasOp::Resize(w, h, a), cx);
            }),
        );
        let op = |id: (&'static str, usize), label: &'static str, op: CanvasOp| {
            button(id, tr(label).to_owned(), false)
                .on_click(cx.listener(move |s, _, _, cx| s.canvas_op(op, cx)))
        };
        let factors = FACTORS.map(|k| {
            button(("factor", k as usize), format!("{k}x"), k == d.factor).on_click(cx.listener(
                move |s, _, _, cx| {
                    if let Some(d) = s.canvas_dlg.as_mut() {
                        d.factor = k;
                    }
                    cx.notify();
                },
            ))
        });
        let methods = [Method::Nearest, Method::Scale2x, Method::Epx].map(|m| {
            button(
                ("method", m as usize),
                tr(method_name(m)).to_owned(),
                m == d.method,
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                if let Some(d) = s.canvas_dlg.as_mut() {
                    d.method = m;
                }
                cx.notify();
            }))
        });
        let (factor, method) = (d.factor, d.method);
        let title = |text: &'static str| div().mt_2().text_color(t.text).child(tr(text).to_owned());
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-210.0))
                .w(px(420.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::size::title())
                                .child(tr("Canvas").to_owned()),
                        )
                        .child(
                            button(("canvas-close", 0), tr("close").to_owned(), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_canvas_dialog(cx))),
                        ),
                )
                .child(title(mark("size")))
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(d.width.clone())
                                .child(d.height.clone()),
                        )
                        .child(anchors)
                        .child(preview),
                )
                .child(div().flex().gap_1().child(resize))
                .child(title(mark("cut")))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(op(
                            ("canvas-crop", 0),
                            mark("crop to the selection"),
                            CanvasOp::Crop,
                        ))
                        .child(op(
                            ("canvas-trim", 0),
                            mark("trim empty borders"),
                            CanvasOp::Trim,
                        ))
                        .child(op(
                            ("canvas-trim", 1),
                            mark("trim, keep 1 pixel"),
                            CanvasOp::TrimMargin(1),
                        ))
                        .child(op(
                            ("canvas-trim", 2),
                            mark("trim cels"),
                            CanvasOp::TrimCels,
                        )),
                )
                .child(title(mark("turn")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(op(
                            ("canvas-fliph", 0),
                            mark("flip left to right"),
                            CanvasOp::Flip(true),
                        ))
                        .child(op(
                            ("canvas-flipv", 0),
                            mark("flip top to bottom"),
                            CanvasOp::Flip(false),
                        ))
                        .child(op(
                            ("canvas-rot", 1),
                            mark("turn right"),
                            CanvasOp::Rotate(1),
                        ))
                        .child(op(
                            ("canvas-rot", 2),
                            mark("half turn"),
                            CanvasOp::Rotate(2),
                        ))
                        .child(op(
                            ("canvas-rot", 3),
                            mark("turn left"),
                            CanvasOp::Rotate(3),
                        )),
                )
                .child(title(mark("scale")))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .children(factors)
                        .child(div().w(px(8.0)))
                        .children(methods),
                )
                .child(
                    div().flex().child(
                        button(
                            ("canvas-scale", 0),
                            tr("scale the sprite").to_owned(),
                            false,
                        )
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.canvas_op(CanvasOp::Scale(factor, method), cx);
                        })),
                    ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        Session::blank(8, 4, ColorMode::Rgba, 1).unwrap()
    }

    #[test]
    fn the_diagram_puts_the_old_canvas_at_the_anchor() {
        // Growing 4x4 to 8x4 at the right edge: the old canvas fills the right half.
        let [n, o] = diagram((4, 4), (8, 4), Anchor::Right, 80.0);
        assert_eq!(n, (0.0, 0.0, 80.0, 40.0));
        assert_eq!(o, (40.0, 0.0, 40.0, 40.0));
        // Shrinking: the old canvas reaches outside the new one, both fit the box.
        let [n, o] = diagram((8, 8), (4, 4), Anchor::Center, 80.0);
        assert_eq!((n.0, n.2), (20.0, 40.0));
        assert_eq!((o.0, o.2), (0.0, 80.0));
    }

    #[test]
    fn canvas_operations_change_the_size() {
        let mut d = doc();
        apply(&mut d, CanvasOp::Resize(10, 6, Anchor::TopLeft)).unwrap();
        assert_eq!(d.sprite.size(), (10, 6));
        apply(&mut d, CanvasOp::Rotate(1)).unwrap();
        assert_eq!(d.sprite.size(), (6, 10));
        apply(&mut d, CanvasOp::Scale(2, Method::Nearest)).unwrap();
        assert_eq!(d.sprite.size(), (12, 20));
        assert!(apply(&mut d, CanvasOp::Scale(3, Method::Scale2x)).is_err());
        assert!(apply(&mut d, CanvasOp::Crop).is_err(), "no selection");
        assert!(apply(&mut d, CanvasOp::Trim).is_err(), "nothing drawn");
        assert!(
            apply(&mut d, CanvasOp::TrimCels).is_err(),
            "no cels to trim"
        );
        // The view follows the new size.
        d.view.update(&d.sprite);
        assert_eq!(d.view.image().width(), 12);
        d.sprite.undo();
        assert_eq!(d.sprite.size(), (6, 10));
    }
}
