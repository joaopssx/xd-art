//! Reference images in Studio: the list under the layers, and what the canvas needs to
//! draw them.
//!
//! A new reference is linked to its file. "Embed" copies its pixels into the document,
//! so it travels with the `.xda`; linked files are read in the background the first
//! time they are shown and kept in memory while Studio runs. A locked reference cannot
//! be moved or scaled.
//!
//! "Pixels" shows one reference as it would look converted: the part over the sprite is
//! taken at one sample per sprite pixel and run through the engine with the sprite's
//! palette (or PICO-8 when the sprite has none), in the background, again whenever the
//! reference or the palette changes. "Bake" puts that result on a new image layer; the
//! reference stays as it was.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use xd_art_doc::image::Image;
use xd_art_doc::reference::{Reference, Source};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::{Tooltip, icon_button};

use super::Studio;
use super::canvas::RefDraw;
use super::session::Session;

/// A change to a reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefOp {
    /// Show or hide.
    Visible(usize),
    /// Lock or unlock.
    Lock(usize),
    /// Opacity up or down a step.
    Opacity(usize, bool),
    /// Size up or down a step.
    Scale(usize, bool),
    /// Move by sprite pixels.
    Nudge(usize, i32, i32),
    /// Keep these pixels in the document instead of the file.
    Embed(usize, Arc<Image>),
    /// Take it away.
    Remove(usize),
}

/// Applies `op`; locked references keep their place and size.
///
/// # Errors
///
/// No such reference, or the sprite refused the change.
pub fn apply(doc: &mut Session, op: RefOp) -> Result<(), String> {
    let s = &mut doc.sprite;
    let i = match &op {
        RefOp::Visible(i)
        | RefOp::Lock(i)
        | RefOp::Opacity(i, _)
        | RefOp::Scale(i, _)
        | RefOp::Nudge(i, _, _)
        | RefOp::Embed(i, _)
        | RefOp::Remove(i) => *i,
    };
    let mut r = s.references().get(i).cloned().ok_or("no reference")?;
    let moves = matches!(op, RefOp::Scale(..) | RefOp::Nudge(..));
    if moves && r.locked {
        return Err("the reference is locked".into());
    }
    match op {
        RefOp::Visible(_) => r.visible = !r.visible,
        RefOp::Lock(_) => r.locked = !r.locked,
        RefOp::Opacity(_, up) => {
            r.opacity = (i32::from(r.opacity) + if up { 32 } else { -32 }).clamp(16, 255) as u8;
        }
        RefOp::Scale(_, up) => {
            let next = if up {
                u32::from(r.scale) * 5 / 4
            } else {
                u32::from(r.scale) * 4 / 5
            };
            r.scale = next.clamp(5, 10_000) as u16;
        }
        RefOp::Nudge(_, dx, dy) => {
            r.x = r.x.saturating_add(dx);
            r.y = r.y.saturating_add(dy);
        }
        RefOp::Embed(_, img) => r.source = Source::Embedded(img),
        RefOp::Remove(_) => {
            s.remove_reference(i);
            return Ok(());
        }
    }
    s.set_reference(i, r).map_err(|e| e.to_string())
}

/// Linked reference files read so far, by path; `None` while reading or when the file
/// could not be read.
pub type Loaded = HashMap<String, Option<Arc<Image>>>;

/// What the canvas draws for `doc`'s visible references, bottom first, each with its
/// index, and the linked files it still needs.
#[must_use]
pub fn draws(doc: &Session, loaded: &Loaded) -> (Vec<(usize, RefDraw)>, Vec<String>) {
    let mut out = Vec::new();
    let mut want = Vec::new();
    for (i, r) in doc
        .sprite
        .references()
        .iter()
        .enumerate()
        .filter(|(_, r)| r.visible)
    {
        let image = match &r.source {
            Source::Embedded(img) => Some(img.clone()),
            Source::Linked(p) => match loaded.get(p) {
                Some(img) => img.clone(),
                None => {
                    want.push(p.clone());
                    None
                }
            },
        };
        if let Some(image) = image {
            out.push((
                i,
                RefDraw {
                    image,
                    at: (r.x, r.y),
                    zoom: f32::from(r.scale) / 100.0,
                    opacity: r.opacity,
                },
            ));
        }
    }
    (out, want)
}

/// `d`'s pixels on the sprite's grid: one sample (the image pixel under the sprite
/// pixel's center) per sprite pixel, clear where the reference does not reach.
///
/// # Errors
///
/// The sprite size is not valid for an image.
pub fn on_grid(d: &RefDraw, size: (u32, u32)) -> xd_art_doc::Result<Image> {
    let mut out = Image::new(size.0, size.1, xd_art_doc::color::ColorMode::Rgba)?;
    let (iw, ih) = (d.image.width() as f32, d.image.height() as f32);
    for y in 0..size.1 {
        for x in 0..size.0 {
            let ix = ((x as f32 + 0.5 - d.at.0 as f32) / d.zoom).floor();
            let iy = ((y as f32 + 0.5 - d.at.1 as f32) / d.zoom).floor();
            if ix >= 0.0 && iy >= 0.0 && ix < iw && iy < ih {
                out.put(x, y, d.image.at(ix as u32, iy as u32));
            }
        }
    }
    Ok(out)
}

/// The engine settings for converting a reference in `doc`: its palette, or PICO-8.
#[must_use]
pub fn settings_for(doc: &Session) -> xd_art_core::settings::Settings {
    use xd_art_core::settings::PaletteSource;
    let mut s = xd_art_core::settings::Settings::default();
    let colors: Vec<[u8; 3]> = doc
        .sprite
        .palette()
        .colors()
        .filter(|c| c[3] > 0)
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    s.colors.palette = if colors.is_empty() {
        PaletteSource::Builtin("pico-8".into())
    } else {
        PaletteSource::Colors(colors)
    };
    s
}

/// What a converted reference was made from: the image's identity, its place and
/// size, and the palette.
type PixelsKey = (usize, (i32, i32), u32, Vec<[u8; 4]>);

/// One reference shown converted.
#[derive(Default)]
pub struct Pixels {
    /// Which reference.
    pub index: usize,
    key: Option<PixelsKey>,
    /// The last finished conversion, sprite sized.
    pub result: Option<Arc<Image>>,
    live: xd_art_gen::live::Live,
}

/// Reads an image file as an RGBA Studio image.
fn read(path: &str) -> Option<Arc<Image>> {
    let img = xd_art_core::io::load(std::path::Path::new(path)).ok()?;
    xd_art_gen::convert::from_engine(&img).ok().map(Arc::new)
}

impl Studio {
    /// The references the canvas draws for the active document; starts reading linked
    /// files it has not seen.
    pub(crate) fn ref_draws(&mut self, cx: &mut Context<Self>) -> Vec<RefDraw> {
        let Some(doc) = self.docs.get(self.active) else {
            return Vec::new();
        };
        let (out, want) = draws(doc, &self.ref_images);
        let size = doc.sprite.size();
        let palette: Vec<[u8; 4]> = doc.sprite.palette().colors().collect();
        let settings = settings_for(doc);
        let mut out = out;
        if let Some(px) = self.ref_pixels.as_mut()
            && let Some((_, d)) = out.iter_mut().find(|(i, _)| *i == px.index)
        {
            let key = (
                Arc::as_ptr(&d.image) as usize,
                d.at,
                d.zoom.to_bits(),
                palette,
            );
            if px.key.as_ref() != Some(&key) {
                px.key = Some(key);
                if let Ok(src) = on_grid(d, size) {
                    let ticket = px.live.request();
                    let t = ticket.clone();
                    cx.spawn(async move |this, cx| {
                        let done = cx
                            .background_executor()
                            .spawn(async move { t.run(&src, &settings, size) })
                            .await;
                        this.update(cx, |s, cx| {
                            if let (Some(px), Ok(img)) = (s.ref_pixels.as_mut(), done)
                                && px.live.is_current(&ticket)
                            {
                                px.result = Some(Arc::new(img));
                                cx.notify();
                            }
                        })
                        .ok();
                    })
                    .detach();
                }
            }
            if let Some(img) = &px.result {
                *d = RefDraw {
                    image: img.clone(),
                    at: (0, 0),
                    zoom: 1.0,
                    opacity: d.opacity,
                };
            }
        }
        let out: Vec<RefDraw> = out.into_iter().map(|(_, d)| d).collect();
        for p in want {
            self.ref_images.insert(p.clone(), None);
            cx.spawn(async move |this, cx| {
                let q = p.clone();
                let img = cx
                    .background_executor()
                    .spawn(async move { read(&q) })
                    .await;
                this.update(cx, |s, cx| {
                    if img.is_none() {
                        s.notice = Some(fill(tr("could not read reference {0}"), &[&p]).into());
                    }
                    s.ref_images.insert(p, img);
                    cx.notify();
                })
                .ok();
            })
            .detach();
        }
        out
    }

    /// Shows reference `i` converted, or stops showing it.
    fn toggle_pixels(&mut self, i: usize, cx: &mut Context<Self>) {
        self.ref_pixels = match &self.ref_pixels {
            Some(p) if p.index == i => None,
            _ => Some(Pixels {
                index: i,
                ..Pixels::default()
            }),
        };
        cx.notify();
    }

    /// Puts the converted reference on a new image layer.
    fn bake(&mut self, cx: &mut Context<Self>) {
        let Some(img) = self.ref_pixels.as_ref().and_then(|p| p.result.clone()) else {
            self.notice = Some(tr("the conversion is not ready yet").to_owned().into());
            cx.notify();
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            match super::gendlg::add_layer(doc, &img) {
                Ok(()) => {
                    doc.refresh();
                    self.notice = Some(tr("baked into a new layer").to_owned().into());
                }
                Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// Applies a reference change and shows any error.
    pub(crate) fn ref_op(&mut self, op: RefOp, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active)
            && let Err(e) = apply(doc, op)
        {
            self.notice = Some(tr(&e).to_owned().into());
        }
        cx.notify();
    }

    fn add_reference(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path): Option<PathBuf> = paths.into_iter().next() else {
                return;
            };
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| {
                        let name = path
                            .file_name()
                            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                        let r = Reference::new(
                            &name,
                            Source::Linked(path.to_string_lossy().into_owned()),
                        );
                        if let Some(doc) = s.docs.get_mut(s.active)
                            && let Err(e) = doc.sprite.add_reference(r)
                        {
                            s.notice = Some(tr(&e.to_string()).to_owned().into());
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    /// The references list, under the layers.
    pub(crate) fn references_view(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let small = |id: (&'static str, usize), text: String| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text)
        };
        let pixels_on = self.ref_pixels.as_ref().map(|p| p.index);
        let rows =
            doc.sprite
                .references()
                .iter()
                .enumerate()
                .rev()
                .map(|(i, r)| {
                    let linked = match &r.source {
                        Source::Linked(p) => Some(p.clone()),
                        Source::Embedded(_) => None,
                    };
                    let loaded = linked
                        .as_ref()
                        .and_then(|p| self.ref_images.get(p).cloned().flatten());
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .py_1()
                        .border_b_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    icon_button(
                                        ("ref-eye", i),
                                        if r.visible { "eye" } else { "eye-off" },
                                        false,
                                        t,
                                    )
                                    .size(px(20.0))
                                    .on_click(cx.listener(
                                        move |s, _, _, cx| s.ref_op(RefOp::Visible(i), cx),
                                    )),
                                )
                                .child(
                                    icon_button(("ref-lock", i), "lock", r.locked, t)
                                        .size(px(20.0))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.ref_op(RefOp::Lock(i), cx)
                                        })),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .overflow_hidden()
                                        .text_color(t.text)
                                        .child(r.name.clone()),
                                )
                                .child(
                                    small(("ref-px", i), tr("pixels").to_owned())
                                        .when(pixels_on == Some(i), |d| {
                                            d.bg(t.elevated).text_color(t.text)
                                        })
                                        .tooltip(Tooltip::text(
                                            tr("show it converted to pixel art"),
                                            None,
                                            t,
                                        ))
                                        .on_click(
                                            cx.listener(move |s, _, _, cx| s.toggle_pixels(i, cx)),
                                        ),
                                )
                                .when(pixels_on == Some(i), |d| {
                                    d.child(
                                        small(("ref-bake", i), tr("bake").to_owned())
                                            .tooltip(Tooltip::text(
                                                tr("put the pixel art on a new layer"),
                                                None,
                                                t,
                                            ))
                                            .on_click(cx.listener(|s, _, _, cx| s.bake(cx))),
                                    )
                                })
                                .children(loaded.map(|img| {
                                    small(("ref-embed", i), tr("embed").to_owned())
                                        .tooltip(Tooltip::text(
                                            tr("keep the pixels in the document"),
                                            None,
                                            t,
                                        ))
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            s.ref_op(RefOp::Embed(i, img.clone()), cx)
                                        }))
                                }))
                                .child(small(("ref-remove", i), "x".into()).on_click(
                                    cx.listener(move |s, _, _, cx| s.ref_op(RefOp::Remove(i), cx)),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .font(theme::number_font())
                                .child(small(("ref-o-", i), "-".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Opacity(i, false), cx),
                                )))
                                .child(
                                    div()
                                        .text_color(t.muted)
                                        .child(format!("{}%", u32::from(r.opacity) * 100 / 255)),
                                )
                                .child(small(("ref-o+", i), "+".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Opacity(i, true), cx),
                                )))
                                .child(div().w(px(6.0)))
                                .child(small(("ref-s-", i), "-".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Scale(i, false), cx),
                                )))
                                .child(
                                    div()
                                        .text_color(t.muted)
                                        .child(fill(tr("size {0}%"), &[&r.scale])),
                                )
                                .child(small(("ref-s+", i), "+".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Scale(i, true), cx),
                                )))
                                .child(div().w(px(6.0)))
                                .child(small(("ref-l", i), "<".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, -1, 0), cx),
                                )))
                                .child(small(("ref-r", i), ">".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, 1, 0), cx),
                                )))
                                .child(small(("ref-u", i), "^".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, 0, -1), cx),
                                )))
                                .child(small(("ref-d", i), "v".into()).on_click(cx.listener(
                                    move |s, _, _, cx| s.ref_op(RefOp::Nudge(i, 0, 1), cx),
                                ))),
                        )
                });
        div()
            .flex()
            .flex_col()
            .p_1()
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_color(t.muted)
                            .child(tr("References").to_owned()),
                    )
                    .child(
                        small(("ref-add", 0), tr("add a reference").to_owned())
                            .on_click(cx.listener(|s, _, window, cx| s.add_reference(window, cx))),
                    ),
            )
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn doc() -> Session {
        let mut d = Session::blank(8, 8, ColorMode::Rgba, 1).unwrap();
        d.sprite
            .add_reference(Reference::new("a", Source::Linked("a.png".into())))
            .unwrap();
        d
    }

    #[test]
    fn a_reference_is_sampled_on_the_sprite_grid() {
        let mut img = Image::new(2, 2, ColorMode::Rgba).unwrap();
        img.put(1, 1, xd_art_doc::color::pack([9, 9, 9, 255]));
        let d = RefDraw {
            image: Arc::new(img),
            at: (1, 0),
            zoom: 2.0,
            opacity: 100,
        };
        let g = on_grid(&d, (6, 5)).unwrap();
        // Image pixel (1, 1) covers sprite pixels 3..5 by 2..4.
        assert_eq!(g.get(3, 2), Some(xd_art_doc::color::pack([9, 9, 9, 255])));
        assert_eq!(g.get(4, 3), Some(xd_art_doc::color::pack([9, 9, 9, 255])));
        assert_eq!(g.get(0, 0), Some(0), "the reference does not reach here");
        assert_eq!(g.get(5, 4), Some(0));
    }

    #[test]
    fn conversion_uses_the_sprites_palette() {
        use xd_art_core::settings::PaletteSource;
        let d = doc();
        assert_eq!(
            settings_for(&d).colors.palette,
            PaletteSource::Builtin("pico-8".into())
        );
        let mut d = d;
        d.sprite
            .set_palette(xd_art_doc::palette::Palette::new([
                [0, 0, 0, 0],
                [5, 6, 7, 255],
            ]))
            .unwrap();
        assert_eq!(
            settings_for(&d).colors.palette,
            PaletteSource::Colors(vec![[5, 6, 7]])
        );
    }

    #[test]
    fn locked_references_stay_put() {
        let mut d = doc();
        apply(&mut d, RefOp::Nudge(0, 3, -2)).unwrap();
        apply(&mut d, RefOp::Scale(0, true)).unwrap();
        let r = &d.sprite.references()[0];
        assert_eq!((r.x, r.y, r.scale), (3, -2, 125));
        apply(&mut d, RefOp::Lock(0)).unwrap();
        assert!(apply(&mut d, RefOp::Nudge(0, 1, 1)).is_err());
        assert!(apply(&mut d, RefOp::Scale(0, false)).is_err());
        apply(&mut d, RefOp::Opacity(0, true)).unwrap();
        assert_eq!(d.sprite.references()[0].opacity, 160);
    }

    #[test]
    fn linked_files_are_asked_for_once_loaded_they_draw() {
        let d = doc();
        let mut loaded = Loaded::new();
        let (draw, want) = draws(&d, &loaded);
        assert!(draw.is_empty());
        assert_eq!(want, ["a.png"]);
        loaded.insert("a.png".into(), None);
        assert!(draws(&d, &loaded).1.is_empty(), "not asked twice");
        let img = Arc::new(Image::new(2, 2, ColorMode::Rgba).unwrap());
        loaded.insert("a.png".into(), Some(img.clone()));
        let (draw, _) = draws(&d, &loaded);
        assert_eq!(draw.len(), 1);
        assert!((draw[0].1.zoom - 1.0).abs() < f32::EPSILON);
        let mut d = d;
        apply(&mut d, RefOp::Embed(0, img)).unwrap();
        assert!(matches!(
            d.sprite.references()[0].source,
            Source::Embedded(_)
        ));
        apply(&mut d, RefOp::Visible(0)).unwrap();
        assert!(draws(&d, &Loaded::new()).0.is_empty(), "hidden");
        apply(&mut d, RefOp::Remove(0)).unwrap();
        assert!(d.sprite.references().is_empty());
    }
}
