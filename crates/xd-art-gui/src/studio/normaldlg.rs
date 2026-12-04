//! The normal map dialog: a preview of the active layer's normal map in the frame on
//! screen, its settings, and making it for this frame or every frame on a new layer.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, Task, div, prelude::*, px};
use image::{Frame, RgbaImage};
use xd_art_doc::color::unpack;
use xd_art_doc::image::Image;
use xd_art_paint::normal::{Edges, Height, Normals, normal_map, normals_in};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::{Latest, SETTLE, panel};
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
pub struct NormalDialog {
    /// The settings.
    pub normals: Normals,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
    preview: Option<Arc<RenderImage>>,
    retired: Vec<Arc<RenderImage>>,
    latest: Latest,
    task: Option<Task<()>>,
    /// The hemisphere picker's picture, made once.
    sphere: Option<Arc<RenderImage>>,
    /// Where the picker was laid out last frame.
    sphere_at: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

/// The hemisphere picker's side, in pixels.
const SPHERE: u32 = 120;

/// `img` as BGRA, every pixel `cell` pixels square.
fn painted(img: &Image, cell: u32) -> RgbaImage {
    let cell = cell.max(1);
    let mut out = RgbaImage::new(img.width() * cell, img.height() * cell);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let [r, g, b, _] = unpack(img.at(x / cell, y / cell));
        *p = image::Rgba([b, g, r, 255]);
    }
    out
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_normal_dialog(&mut self, cx: &mut Context<Self>) {
        if self.normal_dlg.take().is_some() {
            cx.notify();
            return;
        }
        if self.doc().and_then(|d| d.layer).is_none() {
            self.notice = Some(tr("no layer is active").to_owned().into());
            cx.notify();
            return;
        }
        self.normal_dlg = Some(NormalDialog {
            normals: Normals::default(),
            all_frames: false,
            preview: None,
            retired: Vec::new(),
            latest: Latest::default(),
            task: None,
            sphere: xd_art_paint::normal::hemisphere(SPHERE)
                .ok()
                .map(|img| Arc::new(RenderImage::new(vec![Frame::new(painted(&img, 1))]))),
            sphere_at: std::rc::Rc::default(),
        });
        self.preview_normals(cx);
    }

    /// Changes the settings with `f` and asks for a new preview.
    fn tweak_normals(&mut self, f: impl FnOnce(&mut NormalDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.normal_dlg.as_mut() {
            f(d);
            self.preview_normals(cx);
        }
    }

    /// Makes the preview once the settings have settled.
    fn preview_normals(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let picture = xd_art_paint::filter::cel_canvas(&doc.sprite, layer, doc.frame);
        let dpr = self.dpr;
        let Some(d) = self.normal_dlg.as_mut() else {
            return;
        };
        let n = d.latest.ask();
        let o = d.normals;
        d.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let made = cx
                .background_executor()
                .spawn(async move {
                    let map = normal_map(&picture, &o).ok()?;
                    let long = map.width().max(map.height()).max(1) as f32;
                    let cell = ((160.0 * dpr) / long).floor().max(1.0) as u32;
                    Some(Arc::new(RenderImage::new(vec![Frame::new(painted(
                        &map, cell,
                    ))])))
                })
                .await;
            this.update(cx, |st, cx| {
                if let (Some(d), Some(img)) = (st.normal_dlg.as_mut(), made)
                    && d.latest.current(n)
                {
                    if let Some(old) = d.preview.replace(img) {
                        d.retired.push(old);
                    }
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Makes the normal under window point `p` on the hemisphere the foreground color.
    fn pick_normal(&mut self, p: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        let Some(d) = self.normal_dlg.as_ref() else {
            return;
        };
        let b = d.sphere_at.get();
        let half = f32::from(b.size.width) / 2.0;
        if half <= 0.0 {
            return;
        }
        let x = f64::from((f32::from(p.x - b.origin.x) - half) / half);
        let y = f64::from((half - f32::from(p.y - b.origin.y)) / half);
        if let Some(n) = xd_art_paint::normal::from_disc(x, y) {
            let n = if d.normals.flip_y {
                [n[0], -n[1], n[2]]
            } else {
                n
            };
            self.tools.fg = xd_art_paint::normal::encode(n);
            cx.notify();
        }
    }

    /// Turns the active layer's normal map as `t` says.
    fn turn_normals(&mut self, t: xd_art_paint::normal::Turn, cx: &mut Context<Self>) {
        let all = self.normal_dlg.as_ref().is_some_and(|d| d.all_frames);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let frames = if all {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        let target = xd_art_paint::filter::Target {
            layers: vec![layer],
            frames,
            ..xd_art_paint::filter::Target::default()
        };
        if let Err(e) = xd_art_paint::normal::turn_in(&mut doc.sprite, &target, t) {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// Makes the normal map on a new layer and closes the dialog.
    fn make_normals(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.normal_dlg.take() else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let frames: Vec<usize> = if d.all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        match normals_in(&mut doc.sprite, layer, &frames, &d.normals) {
            Ok(l) => {
                doc.layer = Some(l);
                doc.refresh();
                doc.view.invalidate_all(&doc.sprite);
            }
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn normal_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.normal_dlg.as_ref()?;
        let o = d.normals;
        let chip =
            |id: (&'static str, usize), label: &'static str, on: bool, f: fn(&mut NormalDialog)| {
                form::chip(id, tr(label).to_owned(), on, t)
                    .on_click(cx.listener(move |st, _, _, cx| st.tweak_normals(f, cx)))
            };
        let row = |label: &'static str| {
            div().flex().flex_wrap().items_center().gap_1().child(
                div()
                    .w(px(70.0))
                    .text_color(t.muted)
                    .child(tr(label).to_owned()),
            )
        };
        let (minus, value, plus) =
            form::stepper("normal-strength", format!("{:.1}", o.strength), t);
        let strength = row(mark("strength"))
            .child(minus.on_click(cx.listener(|st, _, _, cx| {
                st.tweak_normals(
                    |d| d.normals.strength = (d.normals.strength - 0.5).max(0.0),
                    cx,
                );
            })))
            .child(value)
            .child(plus.on_click(cx.listener(|st, _, _, cx| {
                st.tweak_normals(
                    |d| d.normals.strength = (d.normals.strength + 0.5).min(16.0),
                    cx,
                );
            })));
        let (sm, sv, sp) = form::stepper("normal-smooth", o.smooth.to_string(), t);
        let smooth = row(mark("smoothing"))
            .child(sm.on_click(cx.listener(|st, _, _, cx| {
                st.tweak_normals(
                    |d| d.normals.smooth = d.normals.smooth.saturating_sub(1),
                    cx,
                );
            })))
            .child(sv)
            .child(sp.on_click(cx.listener(|st, _, _, cx| {
                st.tweak_normals(|d| d.normals.smooth = (d.normals.smooth + 1).min(4), cx);
            })));
        let edges = row(mark("past the edge"))
            .child(chip(
                ("normal-edge", 0),
                mark("nearest pixel"),
                o.edges == Edges::Clamp,
                |d| {
                    d.normals.edges = Edges::Clamp;
                },
            ))
            .child(chip(
                ("normal-edge", 1),
                mark("wrap around"),
                o.edges == Edges::Wrap,
                |d| {
                    d.normals.edges = Edges::Wrap;
                },
            ))
            .child(chip(
                ("normal-edge", 2),
                mark("mirror"),
                o.edges == Edges::Mirror,
                |d| {
                    d.normals.edges = Edges::Mirror;
                },
            ));
        let height = row(mark("height from"))
            .child(chip(
                ("normal-height", 0),
                mark("lightness"),
                o.height == Height::Luma,
                |d| {
                    d.normals.height = Height::Luma;
                },
            ))
            .child(chip(
                ("normal-height", 1),
                mark("red"),
                o.height == Height::Red,
                |d| {
                    d.normals.height = Height::Red;
                },
            ))
            .child(chip(
                ("normal-height", 2),
                mark("alpha"),
                o.height == Height::Alpha,
                |d| {
                    d.normals.height = Height::Alpha;
                },
            ));
        let more = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(chip(
                ("normal-flip", 0),
                mark("green points down"),
                o.flip_y,
                |d| {
                    d.normals.flip_y = !d.normals.flip_y;
                },
            ))
            .child(chip(
                ("normal-frames", 0),
                mark("every frame"),
                d.all_frames,
                |d| {
                    d.all_frames = !d.all_frames;
                },
            ));
        let picture = d.preview.as_ref().map(|img| {
            div()
                .size(px(160.0))
                .child(super::anim::picture(img.clone(), d.retired.clone()))
        });
        let seen = d.sphere_at.clone();
        let sphere = d.sphere.clone().map(|img| {
            div()
                .id("normal-sphere")
                .size(px(SPHERE as f32))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|st, e: &gpui::MouseDownEvent, _, cx| {
                        st.pick_normal(e.position, cx)
                    }),
                )
                .child(
                    gpui::canvas(
                        move |b, _, _| seen.set(b),
                        move |b, (), window, _| {
                            window
                                .paint_image(b, gpui::Corners::default(), img, 0, false)
                                .ok();
                        },
                    )
                    .size_full(),
                )
        });
        Some(
            panel("normal-dialog", tr("normal map").to_owned(), 300.0, t)
                .children(picture)
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("pick a direction: its color becomes the foreground").to_owned()),
                )
                .children(sphere)
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("turn the active layer's normal map").to_owned()),
                )
                .child({
                    use xd_art_paint::normal::Turn;
                    div().flex().flex_wrap().gap_1().children(
                        [
                            (Turn::Quarter, mark("quarter turn")),
                            (Turn::FlipX, mark("mirror across")),
                            (Turn::FlipY, mark("mirror down")),
                            (Turn::InvertX, mark("invert red")),
                            (Turn::InvertY, mark("invert green")),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, (turn, label))| {
                            form::button(("normal-turn", i), tr(label).to_owned(), t).on_click(
                                cx.listener(move |st, _, _, cx| st.turn_normals(turn, cx)),
                            )
                        }),
                    )
                })
                .child(strength)
                .child(smooth)
                .child(height)
                .child(edges)
                .child(more)
                .child(
                    div().text_color(t.muted).child(fill(
                        tr("the map goes on a new layer above {0}"),
                        &[&self
                            .doc()
                            .and_then(|doc| doc.layer.and_then(|l| doc.sprite.layer(l)))
                            .map_or_else(String::new, |l| l.name.clone())],
                    )),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            form::button("normal-make", tr("make").to_owned(), t)
                                .on_click(cx.listener(|st, _, _, cx| st.make_normals(cx))),
                        )
                        .child(
                            form::button("normal-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|st, _, _, cx| st.toggle_normal_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preview_keeps_whole_cells_and_colors() {
        let mut img = Image::new(2, 1, xd_art_doc::color::ColorMode::Rgba).unwrap();
        img.set(1, 0, xd_art_doc::color::pack([10, 20, 30, 255]));
        let p = painted(&img, 4);
        assert_eq!(p.dimensions(), (8, 4));
        assert_eq!(p.get_pixel(7, 3).0, [30, 20, 10, 255]);
    }
}
