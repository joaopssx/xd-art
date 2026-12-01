//! The Generate panel. Its palette part makes colors from the sprite's pixels, from
//! the foreground color (harmonies) or as a ramp around it, shows them, and replaces
//! the palette with them or adds them at the end.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::palette::Palette as DocPalette;
use xd_art_gen::palettes::{Harmony, extract, harmony, ramp};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// What the palette generator makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PalKind {
    /// Colors standing for the sprite's pixels.
    FromSprite,
    /// Colors that go with the foreground.
    Harmony(Harmony),
    /// A ramp around the foreground.
    Ramp,
}

/// Where colors are taken from the sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Take {
    /// Every cel of every frame.
    #[default]
    AllCels,
    /// The frame shown, as it is seen.
    Frame,
    /// The selected part of the frame shown, as it is seen.
    Selection,
}

impl Take {
    /// The next one, for its button.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::AllCels => Self::Frame,
            Self::Frame => Self::Selection,
            Self::Selection => Self::AllCels,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::AllCels => mark("from every cel"),
            Self::Frame => mark("from the frame shown"),
            Self::Selection => mark("from the selection"),
        }
    }
}

/// The palette generator's choices.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PalGen {
    /// What it makes.
    pub kind: PalKind,
    /// How many colors (sprite and ramp).
    pub count: usize,
    /// Hue shift of a ramp, in degrees.
    pub shift: f32,
    /// Where colors from the sprite come from.
    pub from: Take,
}

impl Default for PalGen {
    fn default() -> Self {
        Self {
            kind: PalKind::FromSprite,
            count: 16,
            shift: 20.0,
            from: Take::AllCels,
        }
    }
}

impl PalGen {
    /// The next kind, for the kind button.
    #[must_use]
    pub fn next_kind(self) -> PalKind {
        let all: Vec<PalKind> = std::iter::once(PalKind::FromSprite)
            .chain(Harmony::ALL.into_iter().map(PalKind::Harmony))
            .chain(std::iter::once(PalKind::Ramp))
            .collect();
        let i = all.iter().position(|k| *k == self.kind).unwrap_or(0);
        all[(i + 1) % all.len()]
    }
}

fn kind_name(k: PalKind) -> String {
    match k {
        PalKind::FromSprite => tr("from the sprite").to_owned(),
        PalKind::Harmony(h) => fill(tr("harmony: {0}"), &[&tr(h.name())]),
        PalKind::Ramp => tr("ramp").to_owned(),
    }
}

/// The colors `g` makes for `doc` with foreground `fg`.
///
/// # Errors
///
/// The sprite has no opaque pixel to take colors from, or a bad count.
pub fn suggest(doc: &Session, fg: [u8; 3], g: PalGen) -> Result<Vec<[u8; 3]>, String> {
    match g.kind {
        PalKind::FromSprite => {
            let s = &doc.sprite;
            let images: Vec<_> = match g.from {
                Take::AllCels => s
                    .cels()
                    .filter_map(|(l, f, _)| xd_art_gen::convert::cel_source(s, l, f).ok().flatten())
                    .collect(),
                Take::Frame => vec![xd_art_paint::compose::frame_image(s, doc.frame)],
                Take::Selection => {
                    let Some(m) = s.selection() else {
                        return Err(xd_art_text::mark("nothing is selected").into());
                    };
                    let mut img = xd_art_paint::compose::frame_image(s, doc.frame);
                    for y in 0..img.height() as i32 {
                        for x in 0..img.width() as i32 {
                            if !m.contains(x, y) {
                                img.set(x, y, 0);
                            }
                        }
                    }
                    vec![img]
                }
            };
            let refs: Vec<&_> = images.iter().collect();
            extract(&refs, g.count).map_err(|e| e.to_string())
        }
        PalKind::Harmony(h) => Ok(harmony(fg, h)),
        PalKind::Ramp => ramp(fg, g.count, g.shift).map_err(|e| e.to_string()),
    }
}

/// Replaces `doc`'s palette with `colors`, or adds them at its end, as one undo step.
///
/// # Errors
///
/// The palette would pass 256 colors, or the sprite refused it.
pub fn use_colors(doc: &mut Session, colors: &[[u8; 3]], replace: bool) -> Result<(), String> {
    let s = &mut doc.sprite;
    let rgba = colors.iter().map(|c| [c[0], c[1], c[2], 255]);
    if replace {
        return s
            .set_palette(DocPalette::new(rgba))
            .map_err(|e| e.to_string());
    }
    if s.palette().len() + colors.len() > 256 {
        return Err("the palette is full".into());
    }
    s.begin("add colors");
    for c in rgba {
        let at = s.palette().len();
        if let Err(e) = s.palette_insert(at, c) {
            s.rollback();
            return Err(e.to_string());
        }
    }
    s.commit();
    Ok(())
}

impl Studio {
    fn palgen_run(&mut self, cx: &mut Context<Self>) {
        let fg = [self.tools.fg[0], self.tools.fg[1], self.tools.fg[2]];
        if let Some(doc) = self.doc() {
            match suggest(doc, fg, self.palgen) {
                Ok(c) => self.palgen_colors = c,
                Err(e) => self.notice = Some(tr(&e).to_owned().into()),
            }
        }
        cx.notify();
    }

    fn palgen_use(&mut self, replace: bool, cx: &mut Context<Self>) {
        let colors = self.palgen_colors.clone();
        if let Some(doc) = self.docs.get_mut(self.active) {
            match use_colors(doc, &colors, replace) {
                Ok(()) => doc.refresh(),
                Err(e) => self.notice = Some(tr(&e).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// The palette part of the Generate panel.
    pub(crate) fn palette_generator(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let g = self.palgen;
        let button = |id: &'static str, text: String| {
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
        let step = |id: &'static str, label: &'static str, up: bool| {
            button(id, label.to_owned()).on_click(cx.listener(move |s, _, _, cx| {
                let g = &mut s.palgen;
                match g.kind {
                    PalKind::Ramp if id.starts_with("shift") => {
                        g.shift = (g.shift + if up { 5.0 } else { -5.0 }).clamp(0.0, 90.0);
                    }
                    _ => {
                        let max = if g.kind == PalKind::Ramp { 64 } else { 256 };
                        g.count = if up { g.count + 1 } else { g.count - 1 }.clamp(2, max);
                    }
                }
                s.palgen_run(cx);
            }))
        };
        let swatches = self.palgen_colors.iter().map(|c| {
            div().size(px(14.0)).bg(gpui::Rgba {
                r: f32::from(c[0]) / 255.0,
                g: f32::from(c[1]) / 255.0,
                b: f32::from(c[2]) / 255.0,
                a: 1.0,
            })
        });
        let counts = !matches!(g.kind, PalKind::Harmony(_));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .text_size(theme::size::small())
            .child(div().text_color(t.text).child(tr("Palette").to_owned()))
            .child(
                button("palgen-kind", kind_name(g.kind)).on_click(cx.listener(|s, _, _, cx| {
                    s.palgen.kind = s.palgen.next_kind();
                    s.palgen_run(cx);
                })),
            )
            .when(g.kind == PalKind::FromSprite, |d| {
                d.child(
                    button("palgen-from", tr(g.from.name()).to_owned()).on_click(cx.listener(
                        |s, _, _, cx| {
                            s.palgen.from = s.palgen.from.next();
                            s.palgen_run(cx);
                        },
                    )),
                )
            })
            .when(counts, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_color(t.muted).child(tr("colors").to_owned()))
                        .child(step("count-less", "-", false))
                        .child(div().font(theme::number_font()).child(g.count.to_string()))
                        .child(step("count-more", "+", true)),
                )
            })
            .when(g.kind == PalKind::Ramp, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_color(t.muted).child(tr("hue shift").to_owned()))
                        .child(step("shift-less", "-", false))
                        .child(
                            div()
                                .font(theme::number_font())
                                .child(format!("{}", g.shift)),
                        )
                        .child(step("shift-more", "+", true)),
                )
            })
            .child(div().flex().flex_wrap().gap(px(2.0)).children(swatches))
            .child(
                div()
                    .flex()
                    .gap_1()
                    .child(
                        button("palgen-make", tr(mark("make")).to_owned())
                            .on_click(cx.listener(|s, _, _, cx| s.palgen_run(cx))),
                    )
                    .when(!self.palgen_colors.is_empty(), |d| {
                        d.child(
                            button("palgen-replace", tr("replace palette").to_owned())
                                .on_click(cx.listener(|s, _, _, cx| s.palgen_use(true, cx))),
                        )
                        .child(
                            button("palgen-add", tr("add to palette").to_owned())
                                .on_click(cx.listener(|s, _, _, cx| s.palgen_use(false, cx))),
                        )
                    }),
            )
            .into_any_element()
    }

    fn effect(&mut self, e: xd_art_gen::effects::Effect, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active) {
            let Some(layer) = doc.layer else { return };
            let only = doc.sprite.selection().cloned();
            match xd_art_gen::effects::on_cel(&mut doc.sprite, layer, doc.frame, e, only.as_ref()) {
                Ok(Some(r)) => doc.view.invalidate(r),
                Ok(None) => self.notice = Some(tr("no cel here").to_owned().into()),
                Err(err) => self.notice = Some(tr(&err.to_string()).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// The effects part of the Generate panel: on the shown cel of the active layer,
    /// or only the selection when there is one.
    fn effects(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        use xd_art_gen::effects::Effect;
        let fg = [self.tools.fg[0], self.tools.fg[1], self.tools.fg[2]];
        let items: [(&'static str, &'static str, Effect); 5] = [
            ("fx-outline", mark("outline"), Effect::Outline(fg)),
            ("fx-inline", mark("inline"), Effect::Inline(fg)),
            ("fx-clean", mark("remove stray pixels"), Effect::Cleanup(1)),
            ("fx-clean2", mark("remove more"), Effect::Cleanup(2)),
            (
                "fx-edge",
                mark("smooth, keep edges"),
                Effect::EdgePreserve(0.6),
            ),
        ];
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(div().text_color(t.text).child(tr("Effects").to_owned()))
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("on this cel, or the selection").to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(items.into_iter().map(|(id, label, e)| {
                        div()
                            .id(id)
                            .px_1()
                            .rounded(px(3.0))
                            .border_1()
                            .border_color(t.border)
                            .text_color(t.text)
                            .hover(|d| d.bg(t.elevated))
                            .on_click(cx.listener(move |s, _, _, cx| s.effect(e, cx)))
                            .child(tr(label).to_owned())
                    })),
            )
            .into_any_element()
    }

    /// The Generate panel.
    pub(crate) fn generate_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        if self.doc().is_none() {
            return div().into_any_element();
        }
        div()
            .id("generate-panel")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .p_1()
                    .child(
                        xd_art_ui::form::button("gen-noise", tr("noise...").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_noise_dialog(cx))),
                    )
                    .child(
                        xd_art_ui::form::button("gen-normals", tr("normal map...").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_normal_dialog(cx))),
                    ),
            )
            .child(self.palette_generator(t, cx))
            .child(self.procedural_generator(t, cx))
            .child(self.effects(t, cx))
            .child(self.recipes_view(t, cx))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;
    use xd_art_doc::image::Rect;

    fn doc() -> Session {
        let mut d = Session::blank(4, 4, ColorMode::Indexed, 1).unwrap();
        d.sprite
            .set_palette(DocPalette::new([
                [0, 0, 0, 0],
                [250, 10, 10, 255],
                [10, 10, 250, 255],
            ]))
            .unwrap();
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(0, 0, 4, 4)).unwrap();
        let img = d.sprite.edit(id, Rect::new(0, 0, 4, 4)).unwrap();
        img.fill(1);
        img.set(0, 0, 2);
        d.sprite.commit();
        d
    }

    #[test]
    fn kinds_cycle_through_everything() {
        let mut g = PalGen::default();
        let mut seen = vec![g.kind];
        for _ in 0..10 {
            g.kind = g.next_kind();
            if g.kind == PalKind::FromSprite {
                break;
            }
            seen.push(g.kind);
        }
        assert_eq!(seen.len(), 2 + Harmony::ALL.len());
    }

    #[test]
    fn suggestions_come_from_the_sprite_or_the_foreground() {
        let d = doc();
        let g = PalGen {
            count: 2,
            ..PalGen::default()
        };
        let c = suggest(&d, [0, 0, 0], g).unwrap();
        assert!(c.contains(&[250, 10, 10]) && c.contains(&[10, 10, 250]));
        let h = suggest(
            &d,
            [255, 0, 0],
            PalGen {
                kind: PalKind::Harmony(Harmony::Triad),
                ..g
            },
        )
        .unwrap();
        assert_eq!(h.len(), 3);
        let r = suggest(
            &d,
            [200, 60, 60],
            PalGen {
                kind: PalKind::Ramp,
                count: 5,
                ..g
            },
        )
        .unwrap();
        assert_eq!(r.len(), 5);
    }

    #[test]
    fn colors_come_from_every_cel_the_frame_or_the_selection() {
        let mut d = doc();
        let g = PalGen {
            count: 8,
            ..PalGen::default()
        };
        let all = suggest(&d, [0; 3], g).unwrap();
        let frame = suggest(
            &d,
            [0; 3],
            PalGen {
                from: Take::Frame,
                ..g
            },
        )
        .unwrap();
        assert_eq!(all.len(), frame.len(), "one frame holds every cel here");
        assert!(
            suggest(
                &d,
                [0; 3],
                PalGen {
                    from: Take::Selection,
                    ..g
                }
            )
            .is_err(),
            "nothing selected"
        );
        let (w, h) = d.sprite.size();
        let first = all[0];
        // Select only where the first of the colors is.
        let img = xd_art_paint::compose::frame_image(&d.sprite, 0);
        let mut m = xd_art_doc::selection::Mask::new(w, h);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                let c = xd_art_doc::color::unpack(img.at(x as u32, y as u32));
                if [c[0], c[1], c[2]] == first {
                    m.set(x, y, 255);
                }
            }
        }
        d.sprite
            .select(&m, xd_art_doc::selection::Op::Replace)
            .unwrap();
        assert_eq!(
            suggest(
                &d,
                [0; 3],
                PalGen {
                    from: Take::Selection,
                    ..g
                }
            )
            .unwrap(),
            [first]
        );
        assert_eq!(Take::AllCels.next().next().next(), Take::AllCels);
    }

    #[test]
    fn colors_replace_or_extend_the_palette() {
        let mut d = doc();
        use_colors(&mut d, &[[1, 2, 3], [4, 5, 6]], false).unwrap();
        assert_eq!(d.sprite.palette().len(), 5);
        use_colors(&mut d, &[[240, 0, 0], [0, 0, 240]], true).unwrap();
        assert_eq!(d.sprite.palette().len(), 2);
        // Indexed pixels took the closest new colors.
        let l = d.layer.unwrap();
        let img = d.sprite.cel_image(l, 0).unwrap();
        assert_eq!(d.sprite.rgba(img.at(1, 1)), [240, 0, 0, 255]);
        let many: Vec<[u8; 3]> = (0..=255).map(|i| [i, i, i]).collect();
        assert!(use_colors(&mut d, &many, false).is_err());
    }
}
