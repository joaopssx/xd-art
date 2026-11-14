//! The brush picker: the built-in shapes at common sizes, drawn as small previews, and
//! custom brushes made from the selection or from what is on the layer.

use gpui::{AnyElement, Bounds, Context, Pixels, Window, canvas, div, prelude::*, px};
use xd_art_doc::image::Rect;
use xd_art_paint::brush::{Brush, Mask, Shape};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// Sizes offered for each built-in shape.
pub const SIZES: [u32; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// The built-in brushes, shape by shape.
#[must_use]
pub fn presets() -> Vec<Brush> {
    [Shape::Circle, Shape::Square, Shape::Line { angle: 45 }]
        .into_iter()
        .flat_map(|shape| {
            SIZES.iter().map(move |&size| Brush {
                shape: shape.clone(),
                size,
            })
        })
        .collect()
}

/// A brush from the current selection or, without one, from what is drawn in the
/// active cel. `None` when there is nothing to take or it is too large.
#[must_use]
pub fn custom(doc: &super::session::Session) -> Option<Mask> {
    if doc.sprite.selection().is_some() {
        return Mask::from_selection(&doc.sprite);
    }
    let l = doc.layer?;
    let img = doc.sprite.cel_image(l, doc.frame)?;
    Mask::from_image(img, doc.sprite.clear())
}

/// A small picture of a brush mask, fitted in its cell.
fn preview(mask: Mask, color: gpui::Rgba) -> impl IntoElement {
    canvas(
        |_: Bounds<Pixels>, _: &mut Window, _: &mut gpui::App| {},
        move |b: Bounds<Pixels>, (), window: &mut Window, _| {
            let side = f32::from(b.size.width).min(f32::from(b.size.height));
            let cell = (side / mask.w.max(mask.h) as f32).min(4.0);
            let (ox, oy) = (
                (f32::from(b.size.width) - cell * mask.w as f32) / 2.0,
                (f32::from(b.size.height) - cell * mask.h as f32) / 2.0,
            );
            for (i, on) in mask.on.iter().enumerate() {
                if *on {
                    let (x, y) = ((i as u32 % mask.w) as f32, (i as u32 / mask.w) as f32);
                    let at = b.origin + gpui::point(px(ox + x * cell), px(oy + y * cell));
                    window.paint_quad(gpui::fill(
                        Bounds::new(at, gpui::size(px(cell), px(cell))),
                        color,
                    ));
                }
            }
        },
    )
    .size_full()
}

impl Studio {
    pub(crate) fn brush_picker(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.brush_picker {
            return None;
        }
        let current = self.tools.brush.clone();
        let cell = |id: usize, b: Brush, cx: &mut Context<Self>| {
            let on = b == current;
            let mask = Brush {
                size: b.size.min(16),
                ..b.clone()
            }
            .mask();
            div()
                .id(("brush", id))
                .size(px(34.0))
                .p(px(3.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.tools.brush = b.clone();
                    s.brush_picker = false;
                    cx.notify();
                }))
                .child(preview(mask, t.text))
        };
        let mut grid = div().flex().flex_wrap().gap_1().w(px(8.0 * 38.0));
        for (i, b) in presets().into_iter().enumerate() {
            grid = grid.child(cell(i, b, cx));
        }
        for (i, m) in self.custom_brushes.iter().enumerate() {
            let b = Brush {
                shape: Shape::Custom(m.clone()),
                size: 1,
            };
            grid = grid.child(cell(1000 + i, b, cx));
        }
        Some(
            div()
                .id("brush-picker")
                .absolute()
                .top(px(30.0))
                .left(px(40.0))
                .p_2()
                .flex()
                .flex_col()
                .gap_2()
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .rounded(px(6.0))
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(xd_art_ui::widgets::title(tr("Brushes"), t))
                .child(grid)
                .child(
                    div()
                        .id("brush-new")
                        .text_size(theme::size::small())
                        .text_color(t.muted)
                        .hover(|d| d.text_color(t.accent))
                        .on_click(cx.listener(|s, _, _, cx| {
                            let made = s.doc().and_then(custom);
                            match made {
                                Some(m) => {
                                    s.tools.brush = Brush {
                                        shape: Shape::Custom(m.clone()),
                                        size: 1,
                                    };
                                    s.custom_brushes.push(m);
                                }
                                None => s.notice = Some(tr("nothing to make a brush from").into()),
                            }
                            cx.notify();
                        }))
                        .child(tr(mark("new brush from the selection or the layer")).to_owned()),
                )
                .into_any_element(),
        )
    }
}

/// The part of the canvas a brush outline covers around sprite pixel `at`, for tests and
/// the cursor.
#[must_use]
pub fn footprint(b: &Brush, at: (i32, i32)) -> Rect {
    b.mask().rect(at.0, at.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::studio::input::tests::doc;

    #[test]
    fn presets_cover_every_shape_and_size() {
        let p = presets();
        assert_eq!(p.len(), 24);
        assert!(p.iter().all(|b| b.mask().count() > 0));
        assert_eq!(footprint(&p[3], (10, 10)), Rect::new(9, 9, 4, 4));
    }

    #[test]
    fn custom_brushes_come_from_the_selection_or_the_layer() {
        let mut d = doc();
        assert!(custom(&d).is_none(), "empty layer");
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(2, 2, 3, 1)).unwrap();
        let v = d.sprite.value([1, 1, 1, 255]);
        d.sprite.edit(id, Rect::new(0, 0, 3, 1)).unwrap().fill(v);
        d.sprite.commit();
        assert_eq!(custom(&d).map(|m| (m.w, m.h)), Some((3, 1)));
        let sel = xd_art_doc::selection::Mask::rect(16, 16, Rect::new(0, 0, 2, 5));
        d.sprite
            .select(&sel, xd_art_doc::selection::Op::Replace)
            .unwrap();
        assert_eq!(custom(&d).map(|m| (m.w, m.h)), Some((2, 5)));
    }
}
