//! The "generate from image" dialog: pick an image, a size and how to convert it, and
//! get a new sprite (or a new layer in the open one) with the pixel art.
//!
//! The conversion is the engine Convert uses. Settings come from either a short list
//! here (a built-in palette and a dithering method) or Convert's own settings as they
//! are, with every option Convert has; only the size is always chosen here. The work
//! runs in the background and can be cancelled.
//!
//! A preview follows every change, the way Convert's does (see `xd_art_gen::live`):
//! one pipeline kept between runs, each change cancelling the run before it, and a
//! result shown only if no newer change came in meanwhile.

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, Entity, RenderImage, Task, Window, div, prelude::*, px};
use image::Frame;
use xd_art_core::settings::{DitherMode, PaletteSource, Settings};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::palette::Palette as DocPalette;
use xd_art_doc::sprite::Sprite;
use xd_art_gen::convert::{convert_with_palette, from_engine};
use xd_art_gen::generator::Cancel;
use xd_art_gen::live::{Live, Ticket};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::slider::{Slider, SliderEvent, SliderSpec};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// Side of the preview box, in logical pixels.
const PREVIEW: f32 = 180.0;

/// Where the settings come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A palette and a dithering method chosen here.
    Simple,
    /// Convert's settings as they are now.
    Convert,
}

/// The settings for a run: Convert's, or the defaults with the chosen palette and
/// dithering.
#[must_use]
pub fn settings(
    source: Source,
    convert: Option<&Settings>,
    palette: &str,
    dither: DitherMode,
) -> Settings {
    match (source, convert) {
        (Source::Convert, Some(s)) => s.clone(),
        _ => {
            let mut s = Settings::default();
            s.colors.palette = PaletteSource::Builtin(palette.to_owned());
            s.dither.mode = dither;
            s
        }
    }
}

/// The height that keeps `src`'s shape at `width`, at least 1.
#[must_use]
pub fn height_for(src: (u32, u32), width: u32) -> u32 {
    let h = u64::from(width) * u64::from(src.1) / u64::from(src.0.max(1));
    u32::try_from(h).unwrap_or(u32::MAX).max(1)
}

/// A sprite holding `img` on its one layer, with `colors` as its palette, and no undo
/// steps.
///
/// # Errors
///
/// The size is not valid for a sprite.
pub fn sprite_from(img: &Image, colors: &[[u8; 3]]) -> xd_art_doc::Result<Sprite> {
    let mut s = Sprite::new(img.width(), img.height(), ColorMode::Rgba)?;
    let l = s.image_layers()[0];
    let all = Rect::new(0, 0, img.width(), img.height());
    let id = s.ensure_cel(l, 0, all)?;
    if let Some(target) = s.edit(id, all) {
        target.blit(img, 0, 0);
    }
    s.set_palette(DocPalette::new(
        colors.iter().take(256).map(|c| [c[0], c[1], c[2], 255]),
    ))?;
    s.clear_history();
    Ok(s)
}

/// The dialog while it is open.
pub struct GenDialog {
    /// The chosen image file.
    pub path: Option<PathBuf>,
    /// The image, read.
    pub source: Option<Arc<Image>>,
    width: Entity<Slider>,
    height: Entity<Slider>,
    /// Keep the image's shape: the height follows the width.
    pub keep_shape: bool,
    /// Where the settings come from.
    pub from: Source,
    /// Index into the built-in palettes.
    pub palette: usize,
    /// Index into the dithering methods.
    pub dither: usize,
    /// Convert's settings, once asked for.
    pub convert: Option<Settings>,
    /// The run in progress and how to stop it.
    pub running: Option<(Cancel, Task<()>)>,
    live: Live,
    preview: Option<Arc<RenderImage>>,
    retired: RefCell<Vec<Arc<RenderImage>>>,
    _subs: Vec<gpui::Subscription>,
}

/// Convert's settings, asked of the shell when the dialog wants them.
pub struct WantConvertSettings;

impl gpui::EventEmitter<WantConvertSettings> for Studio {}

fn side(label: &'static str, v: u32, cx: &mut Context<Studio>) -> Entity<Slider> {
    let spec = SliderSpec {
        label: tr(label).into(),
        min: 1.0,
        max: 1024.0,
        step: 1.0,
        default: 64.0,
        unit: "px",
        decimals: 0,
    };
    cx.new(|cx| Slider::new(spec, v as f32, cx))
}

fn palettes() -> Vec<&'static str> {
    xd_art_core::palette::builtin_names().collect()
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_gen_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.gen_dlg.take() {
            if let Some((c, _)) = d.running {
                c.cancel();
            }
            cx.notify();
            return;
        }
        let pico = palettes().iter().position(|p| *p == "pico-8").unwrap_or(0);
        let (width, height) = (side(mark("width"), 64, cx), side(mark("height"), 64, cx));
        let subs = [&width, &height]
            .map(|e| cx.subscribe(e, |s, _, _: &SliderEvent, cx| s.gen_changed(cx)))
            .into();
        self.gen_dlg = Some(GenDialog {
            path: None,
            source: None,
            width,
            height,
            keep_shape: true,
            from: if self.recipe_settings.is_some() {
                Source::Convert
            } else {
                Source::Simple
            },
            palette: pico,
            dither: 0,
            convert: self.recipe_settings.clone(),
            running: None,
            live: Live::default(),
            preview: None,
            retired: RefCell::default(),
            _subs: subs,
        });
        // A loaded recipe stands for Convert's settings; asking the shell would replace it.
        if self.recipe_settings.is_none() {
            cx.emit(WantConvertSettings);
        }
        cx.notify();
    }

    /// Convert's settings, from the shell.
    pub fn take_convert_settings(&mut self, s: Settings, cx: &mut Context<Self>) {
        if let Some(d) = self.gen_dlg.as_mut() {
            d.convert = Some(s);
            self.gen_changed(cx);
        }
    }

    fn pick_source(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let p = path.clone();
            let read = cx
                .background_executor()
                .spawn(async move {
                    xd_art_core::io::load(&p)
                        .map_err(|e| e.to_string())
                        .and_then(|img| from_engine(&img).map_err(|e| e.to_string()))
                })
                .await;
            handle
                .update(cx, |_, _, cx| {
                    this.update(cx, |s, cx| s.source_read(path, read, cx)).ok();
                })
                .ok();
        })
        .detach();
    }

    fn source_read(&mut self, path: PathBuf, read: Result<Image, String>, cx: &mut Context<Self>) {
        let Some(d) = self.gen_dlg.as_mut() else {
            return;
        };
        match read {
            Ok(img) => {
                if d.keep_shape {
                    let w = d.width.read(cx).value() as u32;
                    let h = height_for((img.width(), img.height()), w);
                    d.height.update(cx, |s, cx| s.set_value(h as f32, cx));
                }
                d.source = Some(Arc::new(img));
                d.path = Some(path);
                self.gen_changed(cx);
            }
            Err(e) => {
                self.notice =
                    Some(fill(tr("could not open {0}: {1}"), &[&path.display(), &e]).into());
            }
        }
        cx.notify();
    }

    /// Starts a preview of the dialog's current choices.
    pub(crate) fn gen_changed(&mut self, cx: &mut Context<Self>) {
        let request = self.gen_request(cx);
        let Some(d) = self.gen_dlg.as_mut() else {
            return;
        };
        cx.notify();
        let Some((src, s, wh)) = request else { return };
        let ticket = d.live.request();
        let t = ticket.clone();
        cx.spawn(async move |this, cx| {
            let out = cx
                .background_executor()
                .spawn(async move { t.run(&src, &s, wh) })
                .await;
            this.update(cx, |st, cx| st.preview_ready(&ticket, out, cx))
                .ok();
        })
        .detach();
    }

    fn preview_ready(
        &mut self,
        t: &Ticket,
        out: xd_art_gen::Result<Image>,
        cx: &mut Context<Self>,
    ) {
        let dpr = self.dpr;
        let bd = super::backdrop(
            crate::shell::colors(cx),
            super::canvas::Background::Checker,
            xd_art_paint::tiled::Wrap::Off,
        );
        let Some(d) = self.gen_dlg.as_mut() else {
            return;
        };
        if !d.live.is_current(t) {
            return;
        }
        if let Ok(img) = out {
            let side = PREVIEW * dpr;
            let k = (side / img.width() as f32).min(side / img.height() as f32);
            let size = (
                ((img.width() as f32 * k) as u32).max(1),
                ((img.height() as f32 * k) as u32).max(1),
            );
            let fresh = Arc::new(RenderImage::new(vec![Frame::new(super::anim::sample(
                &img, size, bd.checker,
            ))]));
            if let Some(old) = d.preview.replace(fresh) {
                d.retired.borrow_mut().push(old);
            }
        }
        cx.notify();
    }

    /// The settings and size the dialog stands at now.
    fn gen_request(&self, cx: &gpui::App) -> Option<(Arc<Image>, Settings, (u32, u32))> {
        let d = self.gen_dlg.as_ref()?;
        let src = d.source.clone()?;
        let s = self.gen_settings()?;
        let w = d.width.read(cx).value() as u32;
        let h = if d.keep_shape {
            height_for((src.width(), src.height()), w)
        } else {
            d.height.read(cx).value() as u32
        };
        Some((src, s, (w, h)))
    }

    /// The settings the dialog stands at now.
    fn gen_settings(&self) -> Option<Settings> {
        let d = self.gen_dlg.as_ref()?;
        let names = palettes();
        Some(settings(
            d.from,
            d.convert.as_ref(),
            names.get(d.palette).copied().unwrap_or("pico-8"),
            DitherMode::ALL[d.dither % DitherMode::ALL.len()],
        ))
    }

    /// Converts the shown cel of the active layer in place, at its own size, in the
    /// background; with `selection`, only the selected pixels change.
    fn run_on_cel(&mut self, selection: bool, cx: &mut Context<Self>) {
        let Some(s) = self.gen_settings() else { return };
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else { return };
        let frame = doc.frame;
        let src = match xd_art_gen::convert::cel_source(&doc.sprite, layer, frame) {
            Ok(Some(src)) => src,
            Ok(None) => {
                self.notice = Some(tr("no cel here").to_owned().into());
                cx.notify();
                return;
            }
            Err(e) => {
                self.notice = Some(tr(&e.to_string()).to_owned().into());
                cx.notify();
                return;
            }
        };
        let only = if selection {
            match doc.sprite.selection() {
                Some(m) => Some(m.clone()),
                None => {
                    self.notice = Some(tr("nothing is selected").to_owned().into());
                    cx.notify();
                    return;
                }
            }
        } else {
            None
        };
        let cancel = Cancel::new();
        let c = cancel.clone();
        let task = cx.spawn(async move |this, cx| {
            let size = (src.width(), src.height());
            let out = cx
                .background_executor()
                .spawn(async move { xd_art_gen::convert::convert(&src, &s, size, &c) })
                .await;
            this.update(cx, |st, cx| {
                st.cel_converted(layer, frame, out, only.as_ref(), cx)
            })
            .ok();
        });
        if let Some(d) = self.gen_dlg.as_mut() {
            d.running = Some((cancel, task));
        }
        self.notice = Some(tr("converting...").to_owned().into());
        cx.notify();
    }

    fn cel_converted(
        &mut self,
        layer: xd_art_doc::layer::LayerId,
        frame: usize,
        out: xd_art_gen::Result<Image>,
        only: Option<&xd_art_doc::selection::Mask>,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = self.gen_dlg.as_mut() {
            d.running = None;
        }
        let result = out.and_then(|img| {
            let doc = self
                .docs
                .get_mut(self.active)
                .ok_or(xd_art_gen::Error::Invalid("document"))?;
            let r = xd_art_gen::convert::apply_cel(&mut doc.sprite, layer, frame, &img, only)?;
            doc.view.invalidate(r);
            Ok(())
        });
        self.notice = Some(match result {
            Ok(()) => tr("converted").to_owned().into(),
            Err(xd_art_gen::Error::Cancelled) => tr("cancelled").to_owned().into(),
            Err(e) => tr(&e.to_string()).to_owned().into(),
        });
        cx.notify();
    }

    /// Converts every frame of the active layer with one shared palette, in the
    /// background, on the threads the preferences allow, showing the progress.
    fn run_all_frames(&mut self, cx: &mut Context<Self>) {
        let Some(s) = self.gen_settings() else { return };
        let threads = usize::from(self.prefs.settings.threads);
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else { return };
        let size = doc.sprite.size();
        let frames = match xd_art_gen::frames::layer_frames(&doc.sprite, layer) {
            Ok(f) if !f.is_empty() => f,
            Ok(_) => {
                self.notice = Some(tr("this layer has no cels").to_owned().into());
                cx.notify();
                return;
            }
            Err(e) => {
                self.notice = Some(tr(&e.to_string()).to_owned().into());
                cx.notify();
                return;
            }
        };
        let cancel = Cancel::new();
        let (c, progress) = (cancel.clone(), cancel.clone());
        let task = cx.spawn(async move |this, cx| {
            let numbers: Vec<usize> = frames.iter().map(|(f, _)| *f).collect();
            let images: Vec<Image> = frames.into_iter().map(|(_, i)| i).collect();
            let work = cx.background_executor().spawn(async move {
                xd_art_gen::frames::convert_frames(&images, &s, size, threads, &c)
            });
            // Show how far it got while it runs.
            let watch = async {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(200))
                        .await;
                    let (done, total) = progress.progress();
                    let alive = this.update(cx, |st, cx| {
                        st.notice =
                            Some(fill(tr("converting {0} of {1} frames"), &[&done, &total]).into());
                        cx.notify();
                    });
                    if alive.is_err() || (total > 0 && done >= total) {
                        break;
                    }
                }
            };
            let out = while_running(work, watch).await;
            this.update(cx, |st, cx| st.frames_converted(layer, numbers, out, cx))
                .ok();
        });
        if let Some(d) = self.gen_dlg.as_mut() {
            d.running = Some((cancel, task));
        }
        cx.notify();
    }

    fn frames_converted(
        &mut self,
        layer: xd_art_doc::layer::LayerId,
        numbers: Vec<usize>,
        out: xd_art_gen::Result<(Vec<Image>, Vec<[u8; 3]>)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = self.gen_dlg.as_mut() {
            d.running = None;
        }
        let result = out.and_then(|(images, _)| {
            let doc = self
                .docs
                .get_mut(self.active)
                .ok_or(xd_art_gen::Error::Invalid("document"))?;
            let back: Vec<(usize, Image)> = numbers.into_iter().zip(images).collect();
            xd_art_gen::frames::apply_frames(&mut doc.sprite, layer, &back)?;
            doc.refresh();
            Ok(back.len())
        });
        self.notice = Some(match result {
            Ok(n) => fill(tr("converted {0} frames"), &[&n]).into(),
            Err(xd_art_gen::Error::Cancelled) => tr("cancelled").to_owned().into(),
            Err(e) => tr(&e.to_string()).to_owned().into(),
        });
        cx.notify();
    }

    /// Converts in the background; the result becomes a new sprite, or a new layer of
    /// the open document when `layer`.
    fn run_generate(&mut self, layer: bool, cx: &mut Context<Self>) {
        let size = if layer {
            self.doc().map(|d| d.sprite.size())
        } else {
            None
        };
        let Some((src, s, mut wh)) = self.gen_request(cx) else {
            self.notice = Some(tr("choose an image first").to_owned().into());
            cx.notify();
            return;
        };
        if let Some(size) = size {
            wh = size;
        }
        let cancel = Cancel::new();
        let c = cancel.clone();
        let task = cx.spawn(async move |this, cx| {
            let out = cx
                .background_executor()
                .spawn(async move { convert_with_palette(&src, &s, wh, &c) })
                .await;
            this.update(cx, |st, cx| st.conversion_done(out, layer, cx))
                .ok();
        });
        if let Some(d) = self.gen_dlg.as_mut() {
            d.running = Some((cancel, task));
        }
        self.notice = Some(tr("converting...").to_owned().into());
        cx.notify();
    }

    fn conversion_done(
        &mut self,
        out: xd_art_gen::Result<(Image, Vec<[u8; 3]>)>,
        layer: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = self.gen_dlg.as_mut() {
            d.running = None;
        }
        let (img, colors) = match out {
            Ok(r) => r,
            Err(xd_art_gen::Error::Cancelled) => {
                self.notice = Some(tr("cancelled").to_owned().into());
                cx.notify();
                return;
            }
            Err(e) => {
                self.notice = Some(tr(&e.to_string()).to_owned().into());
                cx.notify();
                return;
            }
        };
        if layer {
            if let Some(doc) = self.docs.get_mut(self.active) {
                match add_layer(doc, &img) {
                    Ok(()) => doc.refresh(),
                    Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
                }
            }
        } else {
            match sprite_from(&img, &colors) {
                Ok(s) => {
                    self.untitled += 1;
                    let n = self.untitled;
                    self.add(Session::new(s, n), cx);
                }
                Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
            }
        }
        self.gen_dlg = None;
        self.notice = Some(fill(tr("made {0} x {1}"), &[&img.width(), &img.height()]).into());
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn gen_dialog_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.gen_dlg.as_ref()?;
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
        let names = palettes();
        let source_line = match (&d.path, &d.source) {
            (Some(p), Some(img)) => format!(
                "{} ({} x {})",
                p.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
                img.width(),
                img.height()
            ),
            _ => tr("no image yet").to_owned(),
        };
        let running = d.running.is_some();
        let simple = d.from == Source::Simple;
        let has_doc = self.doc().is_some();
        let label = |text: &'static str| {
            div()
                .w(px(90.0))
                .text_color(t.muted)
                .child(tr(text).to_owned())
        };
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-220.0))
                .w(px(440.0))
                .flex()
                .flex_col()
                .gap_2()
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
                                .text_color(t.text)
                                .child(tr("Generate from image").to_owned()),
                        )
                        .child(
                            button(("gen-close", 0), tr("close").to_owned(), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_gen_dialog(cx))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button(("gen-pick", 0), tr("choose image").to_owned(), false).on_click(
                                cx.listener(|s, _, window, cx| s.pick_source(window, cx)),
                            ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_color(t.text)
                                .child(source_line),
                        ),
                )
                .child(
                    div()
                        .h(px(PREVIEW))
                        .flex()
                        .justify_center()
                        .bg(t.canvas)
                        .rounded(px(4.0))
                        .children(d.preview.clone().map(|img| {
                            div()
                                .size(px(PREVIEW))
                                .child(super::anim::picture(img, d.retired.take()))
                        }))
                        .when(d.preview.is_none(), |el| {
                            el.items_center()
                                .text_color(t.muted)
                                .child(tr("preview").to_owned())
                        }),
                )
                .child(d.width.clone())
                .when(!d.keep_shape, |el| el.child(d.height.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(label(mark("shape")))
                        .child(
                            button(
                                ("gen-keep", 0),
                                tr(if d.keep_shape {
                                    "keep the image's shape"
                                } else {
                                    "free height"
                                })
                                .to_owned(),
                                d.keep_shape,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(d) = s.gen_dlg.as_mut() {
                                    d.keep_shape = !d.keep_shape;
                                }
                                s.gen_changed(cx);
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(label(mark("settings")))
                        .child(
                            button(("gen-from", 0), tr("simple").to_owned(), simple).on_click(
                                cx.listener(|s, _, _, cx| {
                                    if let Some(d) = s.gen_dlg.as_mut() {
                                        d.from = Source::Simple;
                                    }
                                    s.gen_changed(cx);
                                }),
                            ),
                        )
                        .child(
                            button(("gen-from", 1), tr("as in Convert").to_owned(), !simple)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    if let Some(d) = s.gen_dlg.as_mut() {
                                        d.from = Source::Convert;
                                    }
                                    s.gen_changed(cx);
                                })),
                        ),
                )
                .when(simple, |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(label(mark("palette")))
                            .child(
                                button(
                                    ("gen-pal", 0),
                                    names.get(d.palette).copied().unwrap_or("").to_owned(),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        let n = palettes().len().max(1);
                                        if let Some(d) = s.gen_dlg.as_mut() {
                                            d.palette = (d.palette + 1) % n;
                                        }
                                        s.gen_changed(cx);
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(label(mark("dithering")))
                            .child(
                                button(
                                    ("gen-dither", 0),
                                    tr(DitherMode::ALL[d.dither % DitherMode::ALL.len()].name())
                                        .to_owned(),
                                    false,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        if let Some(d) = s.gen_dlg.as_mut() {
                                            d.dither = (d.dither + 1) % DitherMode::ALL.len();
                                        }
                                        s.gen_changed(cx);
                                    },
                                )),
                            ),
                    )
                })
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .justify_end()
                        .when(running, |el| {
                            el.child(
                                button(("gen-cancel", 0), tr("cancel").to_owned(), false).on_click(
                                    cx.listener(|s, _, _, cx| {
                                        if let Some((c, _)) =
                                            s.gen_dlg.as_ref().and_then(|d| d.running.as_ref())
                                        {
                                            c.cancel();
                                        }
                                        cx.notify();
                                    }),
                                ),
                            )
                        })
                        .when(has_doc && !running, |el| {
                            el.child(
                                button(("gen-cel", 0), tr("this cel").to_owned(), false)
                                    .on_click(cx.listener(|s, _, _, cx| s.run_on_cel(false, cx))),
                            )
                            .child(
                                button(("gen-sel", 0), tr("the selection").to_owned(), false)
                                    .on_click(cx.listener(|s, _, _, cx| s.run_on_cel(true, cx))),
                            )
                            .child(
                                button(("gen-all", 0), tr("all frames").to_owned(), false)
                                    .on_click(cx.listener(|s, _, _, cx| s.run_all_frames(cx))),
                            )
                            .child(
                                button(("gen-layer", 0), tr("new layer").to_owned(), false)
                                    .on_click(cx.listener(|s, _, _, cx| s.run_generate(true, cx))),
                            )
                        })
                        .when(!running, |el| {
                            el.child(
                                button(("gen-sprite", 0), tr("new sprite").to_owned(), true)
                                    .on_click(cx.listener(|s, _, _, cx| s.run_generate(false, cx))),
                            )
                        }),
                )
                .into_any_element(),
        )
    }
}

/// Waits for `work` while running `side` next to it; `side` stops mattering once
/// `work` is done.
async fn while_running<T>(
    work: impl std::future::Future<Output = T>,
    side: impl std::future::Future<Output = ()>,
) -> T {
    let mut work = std::pin::pin!(work);
    let mut side = std::pin::pin!(side);
    let mut side_done = false;
    std::future::poll_fn(move |cx| {
        if let std::task::Poll::Ready(v) = work.as_mut().poll(cx) {
            return std::task::Poll::Ready(v);
        }
        if !side_done && side.as_mut().poll(cx).is_ready() {
            side_done = true;
        }
        std::task::Poll::Pending
    })
    .await
}

/// Puts `img` on a new layer above the active one, at the sprite's corner.
pub(crate) fn add_layer(doc: &mut Session, img: &Image) -> xd_art_doc::Result<()> {
    let s = &mut doc.sprite;
    s.begin("generate layer");
    let parent = doc.layer.and_then(|l| s.layer(l)).and_then(|l| l.parent);
    let at = s.children(parent).len();
    let l = match s.add_layer(tr("converted image"), parent, at) {
        Ok(l) => l,
        Err(e) => {
            s.rollback();
            return Err(e);
        }
    };
    let (w, h) = (img.width(), img.height());
    let all = Rect::new(0, 0, w, h);
    let values: Vec<u32> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| s.value(xd_art_doc::color::unpack(img.at(x, y))))
        .collect();
    let id = s.ensure_cel(l, doc.frame, all)?;
    if let Some(target) = s.edit(id, all) {
        let mut v = values.into_iter();
        for y in 0..h {
            for x in 0..w {
                target.put(x, y, v.next().unwrap_or_default());
            }
        }
    }
    s.commit();
    doc.layer = Some(l);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::pack;

    #[test]
    fn heights_follow_the_shape() {
        assert_eq!(height_for((200, 100), 64), 32);
        assert_eq!(height_for((10, 1000), 1), 100);
        assert_eq!(height_for((1000, 1), 64), 1);
    }

    #[test]
    fn simple_settings_use_the_choices() {
        let s = settings(Source::Simple, None, "pico-8", DitherMode::Bayer4);
        assert_eq!(s.colors.palette, PaletteSource::Builtin("pico-8".into()));
        assert_eq!(s.dither.mode, DitherMode::Bayer4);
        let mut c = Settings::default();
        c.dither.mode = DitherMode::Floyd;
        assert_eq!(
            settings(Source::Convert, Some(&c), "x", DitherMode::None),
            c
        );
        // Without Convert's settings yet, the simple ones are used.
        assert_eq!(
            settings(Source::Convert, None, "pico-8", DitherMode::None)
                .dither
                .mode,
            DitherMode::None
        );
    }

    #[test]
    fn a_converted_image_becomes_a_sprite_and_a_layer() {
        let mut img = Image::new(4, 2, ColorMode::Rgba).unwrap();
        img.put(3, 1, pack([255, 0, 77, 255]));
        let s = sprite_from(&img, &[[255, 0, 77], [0, 0, 0]]).unwrap();
        assert_eq!(s.size(), (4, 2));
        assert_eq!(s.palette().len(), 2);
        assert_eq!(s.history().done().count(), 0);
        assert_eq!(
            s.cel_image(s.image_layers()[0], 0).unwrap().get(3, 1),
            Some(pack([255, 0, 77, 255]))
        );
        let mut d = Session::new(s, 1);
        add_layer(&mut d, &img).unwrap();
        assert_eq!(d.sprite.image_layers().len(), 2);
        assert_eq!(d.sprite.history().done().count(), 1);
    }
}
