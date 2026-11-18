//! The new sprite dialog: a size (common sizes one click away), a color mode and a
//! background. No wizard: one panel, Enter makes the sprite.

use gpui::{Context, Entity, div, prelude::*, px};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Rect;
use xd_art_doc::sprite::Sprite;
use xd_art_text::{mark, tr};
use xd_art_ui::slider::{Slider, SliderSpec};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// Sizes offered as one click choices.
pub const SIZES: [u32; 4] = [16, 32, 64, 128];

/// What fills the new sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// Nothing.
    #[default]
    Transparent,
    /// Opaque white.
    White,
    /// Opaque black.
    Black,
}

impl Background {
    /// Every choice, in dialog order.
    pub const ALL: [Self; 3] = [Self::Transparent, Self::White, Self::Black];

    fn name(self) -> &'static str {
        match self {
            Self::Transparent => mark("transparent"),
            Self::White => mark("white"),
            Self::Black => mark("black"),
        }
    }
}

/// The choices of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// Width.
    pub w: u32,
    /// Height.
    pub h: u32,
    /// Color mode.
    pub mode: ColorMode,
    /// Background.
    pub bg: Background,
}

impl Default for Spec {
    fn default() -> Self {
        Self {
            w: 32,
            h: 32,
            mode: ColorMode::Rgba,
            bg: Background::Transparent,
        }
    }
}

impl Spec {
    /// The sprite these choices make. An indexed sprite starts with a small palette
    /// (transparent, black, white) so it can be drawn on right away.
    pub fn build(&self, untitled: usize) -> xd_art_doc::Result<Session> {
        self.build_with(untitled, None)
    }

    /// Like [`Spec::build`], an indexed sprite starting with `palette` when given.
    pub fn build_with(
        &self,
        untitled: usize,
        palette: Option<xd_art_doc::palette::Palette>,
    ) -> xd_art_doc::Result<Session> {
        let mut s = Sprite::new(self.w, self.h, self.mode)?;
        if let (ColorMode::Indexed, Some(p)) = (self.mode, palette) {
            s.set_palette(p)?;
        } else if self.mode == ColorMode::Indexed {
            let mut p = xd_art_doc::palette::Palette::new([
                [0, 0, 0, 0],
                [0, 0, 0, 255],
                [255, 255, 255, 255],
            ]);
            p.set_transparent(Some(0));
            s.set_palette(p)?;
        }
        let fill = match self.bg {
            Background::Transparent => None,
            Background::White => Some([255, 255, 255, 255]),
            Background::Black => Some([0, 0, 0, 255]),
        };
        if let Some(c) = fill {
            let l = s.image_layers()[0];
            let all = Rect::new(0, 0, self.w, self.h);
            let id = s.ensure_cel(l, 0, all)?;
            let v = s.value(c);
            if let Some(img) = s.edit(id, all) {
                img.fill(v);
            }
            // A solid background is a background layer: erasing it gives the color back.
            s.rename_layer(l, xd_art_text::tr("Background"))?;
            s.set_background(c);
            s.set_background_layer(Some(l))?;
        }
        s.clear_history();
        Ok(Session::new(s, untitled))
    }
}

/// The dialog while it is open.
pub struct Dialog {
    /// The choices so far.
    pub spec: Spec,
    width: Entity<Slider>,
    height: Entity<Slider>,
}

fn side(label: &'static str, v: u32, cx: &mut Context<Studio>) -> Entity<Slider> {
    let spec = SliderSpec {
        label: tr(label).into(),
        min: 1.0,
        max: 1024.0,
        step: 1.0,
        default: 32.0,
        unit: "px",
        decimals: 0,
    };
    cx.new(|cx| Slider::new(spec, v as f32, cx))
}

impl Dialog {
    /// A dialog with the last choices.
    pub fn new(spec: Spec, cx: &mut Context<Studio>) -> Self {
        Self {
            spec,
            width: side(mark("width"), spec.w, cx),
            height: side(mark("height"), spec.h, cx),
        }
    }

    /// The choices with the sliders read.
    pub fn read(&self, cx: &gpui::App) -> Spec {
        Spec {
            w: self.width.read(cx).value() as u32,
            h: self.height.read(cx).value() as u32,
            ..self.spec
        }
    }
}

fn chip(
    id: (&'static str, usize),
    label: String,
    on: bool,
    t: Palette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_2()
        .h(px(24.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(if on { t.accent } else { t.border })
        .text_color(if on { t.text } else { t.muted })
        .cursor_pointer()
        .hover(|d| d.text_color(t.text))
        .child(label)
}

impl Studio {
    /// Opens the new sprite dialog.
    pub(crate) fn open_new_dialog(&mut self, cx: &mut Context<Self>) {
        let spec = self.new_spec;
        self.new_dialog = Some(Dialog::new(spec, cx));
        cx.notify();
    }

    /// Makes the sprite the dialog describes and closes it.
    pub(crate) fn confirm_new(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.new_dialog.take() else {
            return;
        };
        let spec = d.read(cx);
        self.new_spec = spec;
        self.untitled += 1;
        // The palette for new sprites is read now, when a sprite is made, not at start.
        let palette = (spec.mode == ColorMode::Indexed)
            .then(super::swatches::default_palette)
            .flatten();
        match spec.build_with(self.untitled, palette) {
            Ok(doc) => self.add(doc, cx),
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        cx.notify();
    }

    pub(crate) fn new_dialog_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let d = self.new_dialog.as_ref()?;
        let spec = d.spec;
        let current = d.read(cx);
        let sizes = SIZES.iter().enumerate().map(|(i, &n)| {
            chip(
                ("new-size", i),
                format!("{n} x {n}"),
                current.w == n && current.h == n,
                t,
            )
            .on_click(cx.listener(move |s, _, _, cx| {
                if let Some(d) = &s.new_dialog {
                    d.width.update(cx, |w, cx| w.set_value(n as f32, cx));
                    d.height.update(cx, |h, cx| h.set_value(n as f32, cx));
                }
                cx.notify();
            }))
        });
        let modes = [
            (ColorMode::Rgba, mark("RGBA")),
            (ColorMode::Indexed, mark("indexed")),
            (ColorMode::Gray, mark("gray")),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (m, name))| {
            chip(("new-mode", i), tr(name).to_owned(), spec.mode == m, t).on_click(cx.listener(
                move |s, _, _, cx| {
                    if let Some(d) = &mut s.new_dialog {
                        d.spec.mode = m;
                    }
                    cx.notify();
                },
            ))
        });
        let bgs = Background::ALL.into_iter().enumerate().map(|(i, b)| {
            chip(("new-bg", i), tr(b.name()).to_owned(), spec.bg == b, t).on_click(cx.listener(
                move |s, _, _, cx| {
                    if let Some(d) = &mut s.new_dialog {
                        d.spec.bg = b;
                    }
                    cx.notify();
                },
            ))
        });
        let row = |label: &str| {
            div().flex().flex_wrap().items_center().gap_1().child(
                div()
                    .w(px(90.0))
                    .text_color(t.muted)
                    .child(tr(label).to_owned()),
            )
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(theme::alpha(t.base, 0.6))
                .child(
                    div()
                        .id("new-dialog")
                        .w(px(420.0))
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .rounded(px(6.0))
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(xd_art_ui::widgets::title(tr("New sprite"), t))
                        .child(row(mark("size")).children(sizes))
                        .child(d.width.clone())
                        .child(d.height.clone())
                        .child(row(mark("color mode")).children(modes))
                        .child(row(mark("background")).children(bgs))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    chip(("new-cancel", 0), tr("Cancel").to_owned(), false, t)
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            s.new_dialog = None;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    chip(("new-ok", 0), tr("Create").to_owned(), true, t)
                                        .on_click(cx.listener(|s, _, _, cx| s.confirm_new(cx))),
                                ),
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
    fn specs_build_sprites() {
        let white = Spec {
            w: 16,
            h: 8,
            mode: ColorMode::Indexed,
            bg: Background::White,
        };
        let doc = white.build(1).unwrap();
        let s = &doc.sprite;
        assert_eq!(s.size(), (16, 8));
        assert_eq!(s.palette().len(), 3);
        let img = s.cel_image(s.image_layers()[0], 0).unwrap();
        assert!(img.pixels().all(|v| s.rgba(v) == [255, 255, 255, 255]));
        assert_eq!(s.background_layer(), Some(s.image_layers()[0]));
        assert_eq!(s.background(), [255, 255, 255, 255]);
        assert!(!doc.dirty(), "a fresh sprite has nothing to save");
        let clear = Spec::default().build(2).unwrap();
        assert!(clear.sprite.cels().next().is_none());
        assert!(
            clear.sprite.background_layer().is_none(),
            "transparent has none"
        );
        assert!(
            Spec {
                w: 0,
                ..Spec::default()
            }
            .build(3)
            .is_err()
        );
    }
}
