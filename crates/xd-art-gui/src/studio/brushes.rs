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

/// A colored brush (see `Mask::from_colors`) from the selected pixels of the active
/// layer as they look, or without a selection from the whole cel. `None` when there is
/// nothing drawn there or it is too large.
#[must_use]
pub fn custom_colored(doc: &super::session::Session, tinted: bool) -> Option<Mask> {
    let l = doc.layer?;
    let cel = doc.sprite.cel(l, doc.frame)?;
    let img = doc.sprite.cel_image(l, doc.frame)?;
    let mut rgba = xd_art_doc::image::Image::new(
        img.width(),
        img.height(),
        xd_art_doc::color::ColorMode::Rgba,
    )
    .ok()?;
    let sel = doc.sprite.selection();
    for y in 0..img.height() {
        for x in 0..img.width() {
            let (sx, sy) = (x as i32 + cel.x, y as i32 + cel.y);
            if sel.is_none_or(|m| m.contains(sx, sy)) {
                let c = doc.sprite.rgba(img.at(x, y));
                rgba.put(x, y, xd_art_doc::color::pack(c));
            }
        }
    }
    Mask::from_colors(&rgba, tinted)
}

/// A small picture of a brush mask, fitted in its cell: in its own colors for a colored
/// brush (shaded in `color` when tinted), else all in `color`.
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
            let current = [
                (color.r * 255.0) as u8,
                (color.g * 255.0) as u8,
                (color.b * 255.0) as u8,
                255,
            ];
            for (i, on) in mask.on.iter().enumerate() {
                if *on {
                    let (x, y) = ((i as u32 % mask.w) as f32, (i as u32 / mask.w) as f32);
                    let at = b.origin + gpui::point(px(ox + x * cell), px(oy + y * cell));
                    let fill = mask.colors.get(i).map_or(color, |&own| {
                        let c = mask.paint(own, current);
                        gpui::Rgba {
                            r: f32::from(c[0]) / 255.0,
                            g: f32::from(c[1]) / 255.0,
                            b: f32::from(c[2]) / 255.0,
                            a: f32::from(c[3]) / 255.0,
                        }
                    });
                    window.paint_quad(gpui::fill(
                        Bounds::new(at, gpui::size(px(cell), px(cell))),
                        fill,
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
                .child(div().flex().gap_2().children([false, true].map(|tinted| {
                    div()
                        .id(("brush-colored", usize::from(tinted)))
                        .text_size(theme::size::small())
                        .text_color(t.muted)
                        .hover(|d| d.text_color(t.accent))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            match s.doc().and_then(|d| custom_colored(d, tinted)) {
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
                        .child(
                            tr(if tinted {
                                mark("colored brush, tinted")
                            } else {
                                mark("colored brush, original colors")
                            })
                            .to_owned(),
                        )
                })))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .id("brush-open")
                                .text_size(theme::size::small())
                                .text_color(t.muted)
                                .hover(|d| d.text_color(t.accent))
                                .on_click(cx.listener(|s, _, _, cx| s.open_brush_file(cx)))
                                .child(tr(mark("open a brush file")).to_owned()),
                        )
                        .when(matches!(self.tools.brush.shape, Shape::Custom(_)), |d| {
                            d.child(
                                div()
                                    .id("brush-save")
                                    .text_size(theme::size::small())
                                    .text_color(t.muted)
                                    .hover(|d| d.text_color(t.accent))
                                    .on_click(cx.listener(|s, _, _, cx| s.save_brush_file(cx)))
                                    .child(tr(mark("save this brush")).to_owned()),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

impl Studio {
    /// Asks for a brush PNG and makes it the brush.
    pub(crate) fn open_brush_file(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Open").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move {
                    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                    xd_art_fmt::brushfile::read(&bytes, &xd_art_fmt::container::Limits::default())
                        .map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |s, cx| {
                match read {
                    Ok(b) => {
                        s.tools.brush = Brush {
                            shape: Shape::Custom(b.mask.clone()),
                            size: 1,
                        };
                        s.custom_brushes.push(b.mask);
                    }
                    Err(e) => s.notice = Some(e.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks where to save the custom brush in hand, and saves it there as a PNG.
    pub(crate) fn save_brush_file(&mut self, cx: &mut Context<Self>) {
        let Shape::Custom(m) = self.tools.brush.shape.clone() else {
            return;
        };
        let dir = self
            .doc()
            .and_then(|d| {
                d.path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(std::path::Path::to_path_buf)
            })
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let pick = cx.prompt_for_new_path(&dir, Some("brush.png"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("png");
            }
            let name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let saved = cx
                .background_executor()
                .spawn(async move {
                    let bytes =
                        xd_art_fmt::brushfile::write(&m, &name).map_err(|e| e.to_string())?;
                    std::fs::write(&path, bytes).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |s, cx| {
                s.notice = Some(match saved {
                    Ok(()) => tr("brush saved").to_owned().into(),
                    Err(e) => e.into(),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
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
    fn colored_brushes_keep_the_layer_colors() {
        use xd_art_doc::color::{ColorMode, pack};
        let mut d = super::super::session::Session::blank(8, 8, ColorMode::Rgba, 1).unwrap();
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(2, 2, 2, 1)).unwrap();
        let img = d.sprite.edit(id, Rect::new(0, 0, 2, 1)).unwrap();
        img.set(0, 0, pack([9, 8, 7, 255]));
        img.set(1, 0, pack([1, 2, 3, 255]));
        d.sprite.commit();
        let m = custom_colored(&d, true).unwrap();
        assert_eq!((m.w, m.h, m.tinted), (2, 1, true));
        assert_eq!(m.colors, vec![[9, 8, 7, 255], [1, 2, 3, 255]]);
        let empty = super::super::session::Session::blank(8, 8, ColorMode::Rgba, 1).unwrap();
        assert!(custom_colored(&empty, false).is_none());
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
