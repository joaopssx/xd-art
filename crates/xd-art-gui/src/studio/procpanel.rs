//! The patterns part of the Generate panel: pick a procedural generator, set its
//! numbers and seed, see a preview at the sprite's size, and put the result on a new
//! layer. The two colors are the foreground and background colors.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use image::Frame;
use xd_art_doc::image::Image;
use xd_art_gen::generator::{Cancel, Param};
use xd_art_gen::procedural::registry;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// Side of the preview, in logical pixels.
const PREVIEW: f32 = 120.0;

/// The patterns part's state.
pub struct ProcGen {
    /// The generator's name.
    pub name: String,
    /// Values of the parameters other than the colors, in order.
    pub values: Vec<f64>,
    /// The seed.
    pub seed: u64,
    /// The last result, sprite sized.
    pub image: Option<Arc<Image>>,
    preview: Option<Arc<RenderImage>>,
    retired: std::cell::RefCell<Vec<Arc<RenderImage>>>,
    number: u64,
}

impl Default for ProcGen {
    fn default() -> Self {
        let name = "noise".to_owned();
        let values = own_params(&name).iter().map(|p| p.default).collect();
        Self {
            name,
            values,
            seed: 1,
            image: None,
            preview: None,
            retired: std::cell::RefCell::default(),
            number: 0,
        }
    }
}

/// A generator's parameters without the two colors, which come from the color panel.
#[must_use]
pub fn own_params(name: &str) -> Vec<Param> {
    registry()
        .get(name)
        .map(|g| {
            g.params()
                .into_iter()
                .filter(|p| !p.name.starts_with("color-"))
                .collect()
        })
        .unwrap_or_default()
}

/// How much a parameter moves per step: whole numbers for wide ranges.
#[must_use]
pub fn step_of(p: &Param) -> f64 {
    if p.max - p.min > 4.0 {
        1.0
    } else if p.max - p.min > 1.0 {
        0.5
    } else {
        1.0
    }
}

/// The full value list for a run: the own values, then the two colors.
#[must_use]
pub fn full_values(own: &[f64], a: [u8; 4], b: [u8; 4]) -> Vec<f64> {
    let rgb =
        |c: [u8; 4]| f64::from(u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2]));
    own.iter().copied().chain([rgb(a), rgb(b)]).collect()
}

impl Studio {
    /// Runs the chosen generator at the sprite's size in the background and shows it.
    pub(crate) fn procgen_run(&mut self, cx: &mut Context<Self>) {
        let Some(size) = self.doc().map(|d| d.sprite.size()) else {
            return;
        };
        let v = full_values(&self.procgen.values, self.tools.fg, self.tools.bg);
        let (name, seed) = (self.procgen.name.clone(), self.procgen.seed);
        self.procgen.number += 1;
        let number = self.procgen.number;
        cx.spawn(async move |this, cx| {
            let out = cx
                .background_executor()
                .spawn(async move { registry().run(&name, size, &v, seed, &Cancel::new()) })
                .await;
            this.update(cx, |s, cx| {
                if s.procgen.number != number {
                    return;
                }
                match out {
                    Ok(img) => {
                        let bd = super::backdrop(
                            crate::shell::colors(cx),
                            super::canvas::Background::Checker,
                            xd_art_paint::tiled::Wrap::Off,
                        );
                        let side = PREVIEW * s.dpr;
                        let k = (side / img.width() as f32).min(side / img.height() as f32);
                        let px_size = (
                            ((img.width() as f32 * k) as u32).max(1),
                            ((img.height() as f32 * k) as u32).max(1),
                        );
                        let fresh = Arc::new(RenderImage::new(vec![Frame::new(
                            super::anim::sample(&img, px_size, bd.checker),
                        )]));
                        if let Some(old) = s.procgen.preview.replace(fresh) {
                            s.procgen.retired.borrow_mut().push(old);
                        }
                        s.procgen.image = Some(Arc::new(img));
                    }
                    Err(e) => s.notice = Some(tr(&e.to_string()).to_owned().into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn procgen_layer(&mut self, cx: &mut Context<Self>) {
        let Some(img) = self.procgen.image.clone() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            match super::gendlg::add_layer(doc, &img) {
                Ok(()) => doc.refresh(),
                Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// The patterns part of the Generate panel.
    pub(crate) fn procedural_generator(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let g = &self.procgen;
        let params = own_params(&g.name);
        let button = |id: (&'static str, usize), text: String| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .child(text)
        };
        let rows = params.iter().enumerate().map(|(i, p)| {
            let v = g.values.get(i).copied().unwrap_or(p.default);
            let (lo, hi, step) = (p.min, p.max, step_of(p));
            let change = move |up: bool| {
                move |s: &mut Studio,
                      _: &gpui::ClickEvent,
                      _: &mut gpui::Window,
                      cx: &mut Context<Studio>| {
                    if let Some(x) = s.procgen.values.get_mut(i) {
                        *x = (*x + if up { step } else { -step }).clamp(lo, hi);
                    }
                    s.procgen_run(cx);
                }
            };
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .text_color(t.muted)
                        .child(tr(&p.name).to_owned()),
                )
                .child(button(("proc-less", i), "-".into()).on_click(cx.listener(change(false))))
                .child(
                    div()
                        .min_w(px(36.0))
                        .flex()
                        .justify_center()
                        .font(theme::number_font())
                        .child(format!("{v}")),
                )
                .child(button(("proc-more", i), "+".into()).on_click(cx.listener(change(true))))
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(div().text_color(t.text).child(tr("Patterns").to_owned()))
            .child(
                button(("proc-kind", 0), tr(&g.name).to_owned()).on_click(cx.listener(
                    |s, _, _, cx| {
                        let names: Vec<String> = registry().names().map(str::to_owned).collect();
                        let i = names.iter().position(|n| *n == s.procgen.name).unwrap_or(0);
                        let next = names[(i + 1) % names.len()].clone();
                        s.procgen.values = own_params(&next).iter().map(|p| p.default).collect();
                        s.procgen.name = next;
                        s.procgen_run(cx);
                    },
                )),
            )
            .children(rows)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .flex_1()
                            .text_color(t.muted)
                            .child(fill(tr("seed {0}"), &[&g.seed])),
                    )
                    .child(button(("proc-seed", 0), tr("another").to_owned()).on_click(
                        cx.listener(|s, _, _, cx| {
                            s.procgen.seed = s
                                .procgen
                                .seed
                                .wrapping_mul(6_364_136_223_846_793_005)
                                .wrapping_add(1);
                            s.procgen_run(cx);
                        }),
                    )),
            )
            .child(
                div()
                    .h(px(PREVIEW))
                    .bg(t.canvas)
                    .rounded(px(4.0))
                    .children(
                        g.preview
                            .clone()
                            .map(|img| super::anim::picture(img, g.retired.take())),
                    )
                    .when(g.preview.is_none(), |d| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .text_color(t.muted)
                            .child(tr("preview").to_owned())
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        button(("proc-make", 0), tr("make").to_owned())
                            .on_click(cx.listener(|s, _, _, cx| s.procgen_run(cx))),
                    )
                    .when(g.image.is_some(), |d| {
                        d.child(
                            button(("proc-layer", 0), tr("new layer").to_owned())
                                .on_click(cx.listener(|s, _, _, cx| s.procgen_layer(cx))),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_gen::generator::values;

    #[test]
    fn colors_come_from_the_color_panel() {
        for name in registry().names() {
            let own = own_params(name);
            assert!(own.iter().all(|p| !p.name.starts_with("color-")), "{name}");
            let v = full_values(
                &own.iter().map(|p| p.default).collect::<Vec<_>>(),
                [255, 0, 0, 255],
                [0, 0, 255, 255],
            );
            assert_eq!(*v.last().unwrap(), 255.0);
            assert_eq!(v[v.len() - 2], f64::from(0xff_0000));
            // The values pass the generator's own checks.
            let g = registry();
            assert!(values(&g.get(name).unwrap().params(), &v).is_ok(), "{name}");
        }
    }

    #[test]
    fn steps_fit_the_ranges() {
        assert_eq!(step_of(&Param::new("x", 0.0, 1.0, 0.0)), 1.0);
        assert_eq!(step_of(&Param::new("x", 0.5, 128.0, 1.0)), 1.0);
        assert_eq!(step_of(&Param::new("x", 0.0, 3.0, 1.0)), 0.5);
    }
}
