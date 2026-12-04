//! The filter dialog, one for every filter: its settings on the left, the result shown
//! on the canvas while they change, and apply or cancel.
//!
//! The preview filters a copy of the sprite without its history (`Sprite::snapshot`,
//! which shares the pixels until they change) on a background thread and composites
//! the frame on screen. Every change asks for a new preview and drops the task of the
//! one before; a result that arrives after a newer one was asked for is thrown away,
//! so the canvas only ever shows the latest settings. Applying runs the filter on the
//! sprite itself, as one undo step named after it. The settings each filter was last
//! applied with come back the next time it opens.

use std::collections::HashMap;

use gpui::{AnyElement, Context, ElementId, Task, div, prelude::*, px};
use xd_art_doc::image::Image;
use xd_art_paint::filter::{
    Channels, Filter, Target, adjust, convolve, curve, hue, invert, kernels, median, replace,
};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// Which filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Replace colors.
    Replace,
    /// Invert.
    Invert,
    /// Curves.
    Curves,
    /// Convolution.
    Convolve,
    /// Despeckle.
    Despeckle,
    /// Hue and saturation.
    Hue,
    /// Color adjust.
    Adjust,
    /// Reduce colors.
    Reduce,
    /// Invert in LAB.
    LabInvert,
    /// Grain in LCH.
    Grain,
}

impl Kind {
    /// The filter's title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::Replace => mark("replace color"),
            Self::Invert => mark("invert"),
            Self::Curves => mark("curves"),
            Self::Convolve => mark("convolution"),
            Self::Despeckle => mark("despeckle"),
            Self::Hue => mark("hue and saturation"),
            Self::Adjust => mark("color adjust"),
            Self::Reduce => mark("reduce colors"),
            Self::LabInvert => mark("lab invert"),
            Self::Grain => mark("lch noise"),
        }
    }

    /// The kind of `f`.
    #[must_use]
    pub fn of(f: &Filter) -> Self {
        match f {
            Filter::Replace(_) => Self::Replace,
            Filter::Invert(..) => Self::Invert,
            Filter::Curves(_) => Self::Curves,
            Filter::Convolve(_) => Self::Convolve,
            Filter::Despeckle(_) => Self::Despeckle,
            Filter::Hue(..) => Self::Hue,
            Filter::Adjust(_) => Self::Adjust,
            Filter::Reduce(..) => Self::Reduce,
            Filter::LabInvert(_) => Self::LabInvert,
            Filter::Grain(_) => Self::Grain,
        }
    }

    /// The settings it starts with, the foreground color becoming the background color
    /// for a replacement.
    #[must_use]
    pub fn start(self, fg: [u8; 4], bg: [u8; 4]) -> Filter {
        match self {
            Self::Replace => Filter::Replace(vec![replace::Replace::new(fg, bg)]),
            Self::Invert => Filter::Invert(invert::Invert::Channels, invert::Indexed::Palette),
            Self::Curves => Filter::Curves(curve::Curves::default()),
            Self::Convolve => Filter::Convolve(kernels::gaussian(1)),
            Self::Despeckle => Filter::Despeckle(median::Despeckle::default()),
            Self::Hue => Filter::Hue(hue::Shift::default(), hue::Scope::Image),
            Self::Adjust => Filter::Adjust(adjust::Adjust::default()),
            Self::Reduce => Filter::Reduce(
                xd_art_paint::reduce::Reduce::default(),
                xd_art_paint::reduce::Source::default(),
            ),
            Self::LabInvert => Filter::LabInvert(xd_art_paint::filter::lab::Flip::default()),
            Self::Grain => Filter::Grain(xd_art_paint::filter::lab::Grain::default()),
        }
    }
}

/// Previews asked for and the latest one that arrived.
#[derive(Debug, Default)]
pub struct Previews {
    asked: u64,
    shown: Option<(u64, Image)>,
}

impl Previews {
    /// Asks for a new preview and returns its number. Older ones are dropped when they
    /// arrive.
    pub fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// Takes preview `n`. Returns whether it is the latest one asked for and is now
    /// shown.
    pub fn arrive(&mut self, n: u64, img: Image) -> bool {
        if n != self.asked {
            return false;
        }
        self.shown = Some((n, img));
        true
    }

    /// What to show on the canvas.
    #[must_use]
    pub fn image(&self) -> Option<&Image> {
        self.shown.as_ref().map(|(_, i)| i)
    }
}

/// The open dialog.
pub struct FilterDialog {
    /// The filter and its settings.
    pub filter: Filter,
    /// Every shown, unlocked image layer instead of the active one.
    pub all_layers: bool,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
    /// The channels the filter may change.
    pub channels: Channels,
    /// The previews.
    pub preview: Previews,
    /// The frame the preview shows.
    pub frame: usize,
    /// The curve editor, for the curves filter.
    pub curves: super::curvedit::Editor,
    /// Curves kept by the user, read when the dialog opened.
    pub saved: Vec<(String, curve::Curves)>,
    /// Kernels kept by the user, read when the dialog opened.
    pub kernels: Vec<(String, convolve::Convolution)>,
    /// The original is shown while the compare button is held.
    pub comparing: bool,
    task: Option<Task<()>>,
}

/// The filter target for `doc` and the dialog's choices.
#[must_use]
pub fn target(
    doc: &super::session::Session,
    all_layers: bool,
    all_frames: bool,
    channels: Channels,
) -> Option<Target> {
    let s = &doc.sprite;
    let layers = if all_layers {
        s.image_layers()
            .into_iter()
            .filter(|&l| s.layer(l).is_some_and(|x| x.visible && !x.locked))
            .collect()
    } else {
        vec![doc.layer?]
    };
    let frames = if all_frames {
        (0..s.frame_count()).collect()
    } else {
        vec![doc.frame]
    };
    Some(Target {
        layers,
        frames,
        channels,
    })
}

/// What the canvas shows for `filter` on `target` in `frame`: the frame of a copy of
/// `s` with the filter run on it. `s` itself is left as it is.
#[must_use]
pub fn preview_image(
    s: &xd_art_doc::sprite::Sprite,
    filter: &Filter,
    target: &Target,
    frame: usize,
) -> Image {
    let mut copy = s.snapshot();
    filter.run(&mut copy, target).ok();
    xd_art_paint::compose::frame_image(&copy, frame)
}

/// A number of the color adjust settings: label, value as shown, step, bounds, and
/// which field it is.
type Row = (&'static str, String, f32, (f32, f32), u8);

/// A choice that is on or off.
fn chip(
    id: impl Into<ElementId>,
    label: String,
    on: bool,
    t: Palette,
    cx: &mut Context<Studio>,
    f: impl Fn(&mut FilterDialog, &mut Studio) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px_2()
        .h(px(22.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(if on { t.accent } else { t.border })
        .text_color(if on { t.text } else { t.muted })
        .hover(|d| d.text_color(t.text))
        .on_click(cx.listener(move |s, _, _, cx| s.tweak_filter(&f, cx)))
        .child(label)
        .into_any_element()
}

/// A number with minus and plus.
fn stepper(
    id: &'static str,
    label: &'static str,
    value: String,
    t: Palette,
    cx: &mut Context<Studio>,
    f: impl Fn(&mut FilterDialog, i32) + 'static,
) -> AnyElement {
    let f = std::rc::Rc::new(f);
    let button = |sign: i32, text: &'static str| {
        let f = f.clone();
        div()
            .id((id, (sign + 1) as usize))
            .w(px(18.0))
            .flex()
            .justify_center()
            .rounded(px(3.0))
            .text_color(t.muted)
            .hover(|d| d.bg(t.elevated).text_color(t.text))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.tweak_filter(&|d: &mut FilterDialog, _: &mut Studio| f(d, sign), cx);
            }))
            .child(text)
    };
    div()
        .flex()
        .items_center()
        .gap_1()
        .child(div().text_color(t.muted).child(tr(label).to_owned()))
        .child(button(-1, "-"))
        .child(
            div()
                .min_w(px(28.0))
                .flex()
                .justify_center()
                .font(theme::number_font())
                .child(value),
        )
        .child(button(1, "+"))
        .into_any_element()
}

fn swatch(c: [u8; 4], t: Palette) -> gpui::Div {
    div()
        .size(px(16.0))
        .rounded(px(2.0))
        .border_1()
        .border_color(t.border)
        .bg(gpui::Rgba {
            r: f32::from(c[0]) / 255.0,
            g: f32::from(c[1]) / 255.0,
            b: f32::from(c[2]) / 255.0,
            a: 1.0,
        })
}

impl Studio {
    /// Opens the dialog for `kind`, with the settings it was last applied with.
    pub(crate) fn open_filter(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(frame) = self.doc().map(|d| d.frame) else {
            return;
        };
        let filter = self
            .filter_last
            .get(&kind)
            .cloned()
            .unwrap_or_else(|| kind.start(self.tools.fg, self.tools.bg));
        let counts = (kind == Kind::Curves)
            .then(|| self.doc().and_then(|d| Some((d.layer?, d))))
            .flatten()
            .map(|(l, d)| {
                let img = xd_art_paint::filter::cel_canvas(&d.sprite, l, d.frame);
                Box::new(std::array::from_fn(|ch| {
                    super::curvedit::histogram(&img, ch)
                }))
            });
        let saved = if kind == Kind::Curves {
            super::curvedit::load_saved()
        } else {
            Vec::new()
        };
        self.filter_dlg = Some(FilterDialog {
            filter,
            all_layers: false,
            all_frames: false,
            channels: Channels::default(),
            preview: Previews::default(),
            frame,
            curves: super::curvedit::Editor {
                counts,
                histogram: true,
                ..super::curvedit::Editor::default()
            },
            saved,
            kernels: if kind == Kind::Convolve {
                super::kernedit::load_saved()
            } else {
                Vec::new()
            },
            comparing: false,
            task: None,
        });
        self.preview_filter(cx);
    }

    /// Changes the open dialog's settings with `f` and asks for a new preview.
    fn tweak_filter(&mut self, f: &dyn Fn(&mut FilterDialog, &mut Self), cx: &mut Context<Self>) {
        let Some(mut d) = self.filter_dlg.take() else {
            return;
        };
        f(&mut d, self);
        self.filter_dlg = Some(d);
        self.preview_filter(cx);
    }

    /// Keeps the dialog's curves under `name`.
    pub(crate) fn save_curves(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(d) = self.filter_dlg.as_mut() else {
            return;
        };
        let Filter::Curves(c) = &d.filter else {
            return;
        };
        if name.is_empty() {
            return;
        }
        match super::curvedit::save(name, c) {
            Ok(()) => {
                d.saved.retain(|(n, _)| n != name);
                d.saved.push((name.to_owned(), c.clone()));
            }
            Err(e) => self.notice = Some(e.into()),
        }
        cx.notify();
    }

    /// Starts the preview of the open dialog's settings, dropping the one before.
    pub(crate) fn preview_filter(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(d) = self.filter_dlg.as_mut() else {
            return;
        };
        let Some(target) = target(doc, d.all_layers, d.all_frames, d.channels) else {
            return;
        };
        // Only the frame on screen is previewed.
        let target = Target {
            frames: vec![doc.frame],
            ..target
        };
        let n = d.preview.ask();
        d.frame = doc.frame;
        let copy = doc.sprite.snapshot();
        let filter = d.filter.clone();
        let frame = doc.frame;
        d.task = Some(cx.spawn(async move |this, cx| {
            let img = cx
                .background_executor()
                .spawn(async move { preview_image(&copy, &filter, &target, frame) })
                .await;
            this.update(cx, |s, cx| {
                let shown = s
                    .filter_dlg
                    .as_mut()
                    .is_some_and(|d| d.preview.arrive(n, img));
                if shown && let Some(doc) = s.docs.get_mut(s.active) {
                    doc.view.invalidate_all(&doc.sprite);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Closes the dialog, applying the filter first when `apply`.
    pub(crate) fn finish_filter(&mut self, apply: bool, cx: &mut Context<Self>) {
        let Some(d) = self.filter_dlg.take() else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if apply && let Some(t) = target(doc, d.all_layers, d.all_frames, d.channels) {
            match d.filter.run(&mut doc.sprite, &t) {
                Ok(_) => {
                    self.filter_last
                        .insert(Kind::of(&d.filter), d.filter.clone());
                }
                Err(e) => self.notice = Some(e.to_string().into()),
            }
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The settings of the open filter.
    fn filter_settings(
        &self,
        d: &FilterDialog,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let indexed = self
            .doc()
            .is_some_and(|d| d.sprite.mode() == xd_art_doc::color::ColorMode::Indexed);
        let mut out = Vec::new();
        match &d.filter {
            Filter::Replace(rules) => {
                for (i, r) in rules.iter().enumerate() {
                    out.push(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(swatch(r.from, t))
                            .child("\u{2192}")
                            .child(swatch(r.to, t))
                            .children((rules.len() > 1).then(|| {
                                chip(
                                    ("replace-remove", i),
                                    tr("remove").to_owned(),
                                    false,
                                    t,
                                    cx,
                                    move |d, _| {
                                        if let Filter::Replace(r) = &mut d.filter {
                                            r.remove(i);
                                        }
                                    },
                                )
                            }))
                            .into_any_element(),
                    );
                }
                let first = rules[0].clone();
                out.push(stepper(
                    "replace-tolerance",
                    mark("tolerance"),
                    first.tolerance.to_string(),
                    t,
                    cx,
                    |d, by| {
                        if let Filter::Replace(r) = &mut d.filter {
                            for x in r {
                                x.tolerance = (i32::from(x.tolerance) + by * 4).clamp(0, 255) as u8;
                            }
                        }
                    },
                ));
                let perceptual = first.distance == replace::Distance::Perceptual;
                out.push(chip(
                    "replace-distance",
                    tr(if perceptual {
                        mark("distance as the eye sees it")
                    } else {
                        mark("distance in rgb")
                    })
                    .to_owned(),
                    perceptual,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Replace(r) = &mut d.filter {
                            for x in r {
                                x.distance = match x.distance {
                                    replace::Distance::Rgb => replace::Distance::Perceptual,
                                    replace::Distance::Perceptual => replace::Distance::Rgb,
                                };
                            }
                        }
                    },
                ));
                out.push(chip(
                    "replace-alpha",
                    tr(mark("keep alpha")).to_owned(),
                    first.keep_alpha,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Replace(r) = &mut d.filter {
                            let on = !r[0].keep_alpha;
                            for x in r {
                                x.keep_alpha = on;
                            }
                        }
                    },
                ));
                out.push(chip(
                    "replace-lightness",
                    tr(mark("keep lightness")).to_owned(),
                    first.keep_lightness,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Replace(r) = &mut d.filter {
                            let on = !r[0].keep_lightness;
                            for x in r {
                                x.keep_lightness = on;
                            }
                        }
                    },
                ));
                out.push(chip(
                    "replace-add",
                    tr(mark("add a pair: foreground to background")).to_owned(),
                    false,
                    t,
                    cx,
                    |d, s| {
                        if let Filter::Replace(r) = &mut d.filter {
                            let like = r[0].clone();
                            r.push(replace::Replace {
                                from: s.tools.fg,
                                to: s.tools.bg,
                                ..like
                            });
                        }
                    },
                ));
            }
            Filter::Invert(how, way) => {
                let light = *how == invert::Invert::Lightness;
                out.push(chip(
                    "invert-light",
                    tr(mark("lightness only")).to_owned(),
                    light,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Invert(h, _) = &mut d.filter {
                            *h = match h {
                                invert::Invert::Channels => invert::Invert::Lightness,
                                invert::Invert::Lightness => invert::Invert::Channels,
                            };
                        }
                    },
                ));
                if indexed {
                    let pal = *way == invert::Indexed::Palette;
                    out.push(chip(
                        "invert-way",
                        tr(if pal {
                            mark("invert the palette")
                        } else {
                            mark("invert the pixels")
                        })
                        .to_owned(),
                        pal,
                        t,
                        cx,
                        |d, _| {
                            if let Filter::Invert(_, w) = &mut d.filter {
                                *w = match w {
                                    invert::Indexed::Palette => invert::Indexed::Pixels,
                                    invert::Indexed::Pixels => invert::Indexed::Palette,
                                };
                            }
                        },
                    ));
                }
            }
            Filter::Curves(c) => {
                let names = [
                    mark("rgb"),
                    mark("red"),
                    mark("green"),
                    mark("blue"),
                    mark("alpha"),
                ];
                for (i, name) in names.into_iter().enumerate() {
                    out.push(chip(
                        ("curve-channel", i),
                        tr(name).to_owned(),
                        d.curves.channel == i,
                        t,
                        cx,
                        move |d, _| {
                            d.curves.channel = i;
                        },
                    ));
                }
                out.push(chip(
                    "curve-histogram",
                    tr(mark("histogram")).to_owned(),
                    d.curves.histogram,
                    t,
                    cx,
                    |d, _| {
                        d.curves.histogram = !d.curves.histogram;
                    },
                ));
                out.push(self.curve_editor(c, &d.curves, t, cx));
                out.push(note(
                    mark("drag a point, press to add one, right click to remove it"),
                    t,
                ));
                for (i, (name, preset)) in curve::presets().into_iter().enumerate() {
                    let on = *c == preset;
                    out.push(chip(
                        ("curve-preset", i),
                        tr(name).to_owned(),
                        on,
                        t,
                        cx,
                        move |d, _| {
                            d.filter = Filter::Curves(preset.clone());
                        },
                    ));
                }
                for (i, (name, kept)) in d.saved.iter().enumerate() {
                    let on = c == kept;
                    let kept = kept.clone();
                    out.push(chip(
                        ("curve-saved", i),
                        name.clone(),
                        on,
                        t,
                        cx,
                        move |d, _| {
                            d.filter = Filter::Curves(kept.clone());
                        },
                    ));
                }
                out.push(chip(
                    "curve-reset",
                    tr(mark("straight")).to_owned(),
                    *c == curve::Curves::default(),
                    t,
                    cx,
                    |d, _| {
                        d.filter = Filter::Curves(curve::Curves::default());
                    },
                ));
                out.push(
                    self.field_view(super::field::Target::CurveName, t)
                        .unwrap_or_else(|| {
                            div()
                                .id("curve-save")
                                .px_2()
                                .h(px(22.0))
                                .flex()
                                .items_center()
                                .rounded(px(4.0))
                                .border_1()
                                .border_color(t.border)
                                .text_color(t.muted)
                                .hover(|d| d.text_color(t.text))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.open_field(super::field::Target::CurveName, "", cx);
                                }))
                                .child(tr(mark("keep these curves as")).to_owned())
                                .into_any_element()
                        }),
                );
                if indexed {
                    out.push(note(
                        mark("in an indexed sprite the curves change the palette"),
                        t,
                    ));
                }
            }
            Filter::Convolve(c) => {
                for (i, (name, k)) in kernels::library().into_iter().enumerate() {
                    let on = c.kernel == k.kernel && c.bias == k.bias && c.divisor == k.divisor;
                    let alpha = c.alpha;
                    let edge = c.edge;
                    out.push(chip(
                        ("kernel", i),
                        tr(name).to_owned(),
                        on,
                        t,
                        cx,
                        move |d, _| {
                            d.filter = Filter::Convolve(convolve::Convolution {
                                alpha,
                                edge,
                                ..k.clone()
                            });
                        },
                    ));
                }
                for (i, (name, k)) in d.kernels.iter().enumerate() {
                    let on = c == k;
                    let k = k.clone();
                    out.push(chip(
                        ("kernel-saved", i),
                        name.clone(),
                        on,
                        t,
                        cx,
                        move |d, _| {
                            if let Filter::Convolve(c) = &mut d.filter {
                                *c = convolve::Convolution {
                                    alpha: c.alpha,
                                    edge: c.edge,
                                    ..k.clone()
                                };
                            }
                        },
                    ));
                }
                out.extend(self.kernel_editor(c, t, cx));
                let edge = match c.edge {
                    convolve::Edge::Repeat => mark("past the edge: repeat"),
                    convolve::Edge::Mirror => mark("past the edge: mirror"),
                    convolve::Edge::Skip => mark("past the edge: skip"),
                };
                out.push(chip(
                    "kernel-edge",
                    tr(edge).to_owned(),
                    c.edge != convolve::Edge::Repeat,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Convolve(c) = &mut d.filter {
                            c.edge = match c.edge {
                                convolve::Edge::Repeat => convolve::Edge::Mirror,
                                convolve::Edge::Mirror => convolve::Edge::Skip,
                                convolve::Edge::Skip => convolve::Edge::Repeat,
                            };
                        }
                    },
                ));
                out.push(chip(
                    "kernel-alpha",
                    tr(mark("filter alpha too")).to_owned(),
                    c.alpha,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Convolve(c) = &mut d.filter {
                            c.alpha = !c.alpha;
                        }
                    },
                ));
                if indexed {
                    out.push(note(
                        mark("in an indexed sprite the result takes the closest palette colors"),
                        t,
                    ));
                }
            }
            Filter::Despeckle(m) => {
                out.push(stepper(
                    "despeckle-radius",
                    mark("radius"),
                    m.radius.to_string(),
                    t,
                    cx,
                    |d, by| {
                        if let Filter::Despeckle(m) = &mut d.filter {
                            m.radius = (i32::from(m.radius) + by).clamp(1, 7) as u8;
                        }
                    },
                ));
                out.push(stepper(
                    "despeckle-threshold",
                    mark("threshold"),
                    m.threshold.to_string(),
                    t,
                    cx,
                    |d, by| {
                        if let Filter::Despeckle(m) = &mut d.filter {
                            m.threshold = (i32::from(m.threshold) + by * 8).clamp(0, 255) as u8;
                        }
                    },
                ));
                if !indexed {
                    let light = m.how == median::Median::Lightness;
                    out.push(chip(
                        "despeckle-how",
                        tr(mark("keep to colors already there")).to_owned(),
                        light,
                        t,
                        cx,
                        |d, _| {
                            if let Filter::Despeckle(m) = &mut d.filter {
                                m.how = match m.how {
                                    median::Median::Channels => median::Median::Lightness,
                                    median::Median::Lightness => median::Median::Channels,
                                };
                            }
                        },
                    ));
                }
            }
            Filter::Hue(sh, scope) => {
                let set = |f: fn(&mut hue::Shift, i32)| {
                    move |d: &mut FilterDialog, by: i32| {
                        if let Filter::Hue(sh, _) = &mut d.filter {
                            f(sh, by);
                        }
                    }
                };
                out.push(stepper(
                    "hue-turn",
                    mark("hue"),
                    format!("{:+}", sh.hue.round() as i32),
                    t,
                    cx,
                    set(|sh, by| {
                        let v = (sh.hue + 5.0 * by as f32 + 180.0).rem_euclid(360.0) - 180.0;
                        sh.hue = v;
                    }),
                ));
                out.push(stepper(
                    "hue-saturation",
                    mark("saturation"),
                    format!("{:+}", sh.saturation.round() as i32),
                    t,
                    cx,
                    set(|sh, by| {
                        sh.saturation = (sh.saturation + 5.0 * by as f32).clamp(-100.0, 100.0)
                    }),
                ));
                out.push(stepper(
                    "hue-lightness",
                    mark("lightness"),
                    format!("{:+}", sh.lightness.round() as i32),
                    t,
                    cx,
                    set(|sh, by| {
                        sh.lightness = (sh.lightness + 5.0 * by as f32).clamp(-100.0, 100.0)
                    }),
                ));
                for (i, (space, name)) in [(hue::Space::Hsl, "HSL"), (hue::Space::Hsv, "HSV")]
                    .into_iter()
                    .enumerate()
                {
                    out.push(chip(
                        ("hue-space", i),
                        name.to_owned(),
                        sh.space == space,
                        t,
                        cx,
                        move |d, _| {
                            if let Filter::Hue(sh, _) = &mut d.filter {
                                sh.space = space;
                            }
                        },
                    ));
                }
                out.push(note(mark("grays"), t));
                let grays = [
                    (hue::Grays::Ignore, mark("leave alone")),
                    (hue::Grays::Cool, mark("cool")),
                    (hue::Grays::Warm, mark("warm")),
                    (hue::Grays::Desaturate, mark("take any tint away")),
                ];
                for (i, (g, name)) in grays.into_iter().enumerate() {
                    out.push(chip(
                        ("hue-grays", i),
                        tr(name).to_owned(),
                        sh.grays == g,
                        t,
                        cx,
                        move |d, _| {
                            if let Filter::Hue(sh, _) = &mut d.filter {
                                sh.grays = g;
                            }
                        },
                    ));
                }
                if matches!(sh.grays, hue::Grays::Cool | hue::Grays::Warm) {
                    out.push(stepper(
                        "hue-strength",
                        mark("strength"),
                        format!("{}%", (sh.strength * 100.0).round() as i32),
                        t,
                        cx,
                        set(|sh, by| sh.strength = (sh.strength + 0.1 * by as f32).clamp(0.0, 1.0)),
                    ));
                }
                let palette = *scope == hue::Scope::Palette;
                out.push(chip(
                    "hue-scope",
                    tr(mark("the palette only")).to_owned(),
                    palette,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Hue(_, s) = &mut d.filter {
                            *s = match s {
                                hue::Scope::Image => hue::Scope::Palette,
                                hue::Scope::Palette => hue::Scope::Image,
                            };
                        }
                    },
                ));
                out.push(note(
                    if indexed || palette {
                        mark("the palette's colors change, and the pixels using them")
                    } else {
                        mark("the pixels change; the palette stays")
                    },
                    t,
                ));
            }
            Filter::Adjust(a) => {
                let rows: [Row; 7] = [
                    (
                        mark("exposure"),
                        format!("{:+.1}", a.exposure),
                        0.1,
                        (-4.0, 4.0),
                        0,
                    ),
                    (
                        mark("gamma"),
                        format!("{:.2}", a.gamma),
                        0.05,
                        (0.2, 5.0),
                        1,
                    ),
                    (
                        mark("contrast"),
                        format!("{:.2}", a.contrast),
                        0.05,
                        (0.0, 4.0),
                        2,
                    ),
                    (
                        mark("brightness"),
                        format!("{:+.2}", a.brightness),
                        0.02,
                        (-1.0, 1.0),
                        3,
                    ),
                    (
                        mark("hue"),
                        format!("{:+}", a.hue.round() as i32),
                        5.0,
                        (-180.0, 180.0),
                        4,
                    ),
                    (
                        mark("saturation"),
                        format!("{:+}", a.saturation.round() as i32),
                        5.0,
                        (-100.0, 100.0),
                        5,
                    ),
                    (
                        mark("lightness"),
                        format!("{:+}", a.lightness.round() as i32),
                        5.0,
                        (-100.0, 100.0),
                        6,
                    ),
                ];
                for (label, shown, step, (lo, hi), field) in rows {
                    out.push(stepper(
                        [
                            "adjust-0", "adjust-1", "adjust-2", "adjust-3", "adjust-4", "adjust-5",
                            "adjust-6",
                        ][usize::from(field)],
                        label,
                        shown,
                        t,
                        cx,
                        move |d, by| {
                            if let Filter::Adjust(a) = &mut d.filter {
                                let v = match field {
                                    0 => &mut a.exposure,
                                    1 => &mut a.gamma,
                                    2 => &mut a.contrast,
                                    3 => &mut a.brightness,
                                    4 => &mut a.hue,
                                    5 => &mut a.saturation,
                                    _ => &mut a.lightness,
                                };
                                *v = (*v + step * by as f32).clamp(lo, hi);
                            }
                        },
                    ));
                }
                out.push(chip(
                    "adjust-sigmoid",
                    tr(mark("soft contrast curve")).to_owned(),
                    a.curve == adjust::Contrast::Sigmoid,
                    t,
                    cx,
                    |d, _| {
                        if let Filter::Adjust(a) = &mut d.filter {
                            a.curve = match a.curve {
                                adjust::Contrast::Linear => adjust::Contrast::Sigmoid,
                                adjust::Contrast::Sigmoid => adjust::Contrast::Linear,
                            };
                        }
                    },
                ));
            }
            Filter::Reduce(r, source) => {
                use xd_art_paint::reduce::{Dither, Kernel, Source};
                let set_source = |src: Source| {
                    move |d: &mut FilterDialog, _: &mut Studio| {
                        if let Filter::Reduce(_, s) = &mut d.filter {
                            *s = src;
                        }
                    }
                };
                out.push(chip(
                    ("reduce-source", 0usize),
                    tr(mark("the palette")).to_owned(),
                    *source == Source::Sprite,
                    t,
                    cx,
                    set_source(Source::Sprite),
                ));
                out.push(chip(
                    ("reduce-source", 1usize),
                    tr(mark("even levels")).to_owned(),
                    matches!(source, Source::Uniform(_)),
                    t,
                    cx,
                    set_source(Source::Uniform(4)),
                ));
                out.push(chip(
                    ("reduce-source", 2usize),
                    tr(mark("best colors")).to_owned(),
                    matches!(source, Source::Octree(_)),
                    t,
                    cx,
                    set_source(Source::Octree(16)),
                ));
                match *source {
                    Source::Uniform(n) => out.push(stepper(
                        "reduce-levels",
                        mark("levels a channel"),
                        n.to_string(),
                        t,
                        cx,
                        |d, by| {
                            if let Filter::Reduce(_, Source::Uniform(n)) = &mut d.filter {
                                *n = (i32::from(*n) + by).clamp(2, 16) as u8;
                            }
                        },
                    )),
                    Source::Octree(n) => out.push(stepper(
                        "reduce-count",
                        mark("colors"),
                        n.to_string(),
                        t,
                        cx,
                        |d, by| {
                            if let Filter::Reduce(_, Source::Octree(n)) = &mut d.filter {
                                let step = if *n >= 32 { 8 } else { 1 };
                                *n = (i32::from(*n) + by * step).clamp(2, 256) as u16;
                            }
                        },
                    )),
                    Source::Sprite => {}
                }
                let dithers = [
                    (Dither::None, mark("no dithering")),
                    (Dither::Bayer(2), mark("Bayer 2")),
                    (Dither::Bayer(4), mark("Bayer 4")),
                    (Dither::Bayer(8), mark("Bayer 8")),
                    (Dither::Block, mark("blocks")),
                    (Dither::Diffuse(Kernel::Floyd), mark("Floyd and Steinberg")),
                    (Dither::Diffuse(Kernel::Atkinson), mark("Atkinson")),
                    (Dither::Diffuse(Kernel::Burkes), mark("Burkes")),
                    (Dither::Diffuse(Kernel::Sierra), mark("Sierra")),
                    (Dither::Random(1), mark("random")),
                ];
                for (i, (dither, label)) in dithers.into_iter().enumerate() {
                    out.push(chip(
                        ("reduce-dither", i),
                        tr(label).to_owned(),
                        r.dither == dither,
                        t,
                        cx,
                        move |d, _| {
                            if let Filter::Reduce(r, _) = &mut d.filter {
                                r.dither = dither;
                            }
                        },
                    ));
                }
                out.push(stepper(
                    "reduce-strength",
                    mark("strength"),
                    format!("{}%", (r.strength * 100.0).round()),
                    t,
                    cx,
                    |d, by| {
                        if let Filter::Reduce(r, _) = &mut d.filter {
                            r.strength = (r.strength + 0.1 * by as f32).clamp(0.0, 1.0);
                        }
                    },
                ));
                if matches!(r.dither, Dither::Diffuse(_)) {
                    out.push(chip(
                        "reduce-serpentine",
                        tr(mark("back and forth rows")).to_owned(),
                        r.serpentine,
                        t,
                        cx,
                        |d, _| {
                            if let Filter::Reduce(r, _) = &mut d.filter {
                                r.serpentine = !r.serpentine;
                            }
                        },
                    ));
                }
                if *source != Source::Sprite {
                    let src = *source;
                    out.push(chip(
                        "reduce-keep-palette",
                        tr(mark("make these the palette")).to_owned(),
                        false,
                        t,
                        cx,
                        move |_, st| {
                            st.palette_from_reduce(src);
                        },
                    ));
                }
            }
            Filter::LabInvert(flip) => {
                use xd_art_paint::filter::lab::Flip;
                for (i, (f, label)) in [
                    (Flip::Lightness, mark("lightness only")),
                    (Flip::Color, mark("color only")),
                    (Flip::All, mark("lightness and color")),
                ]
                .into_iter()
                .enumerate()
                {
                    out.push(chip(
                        ("lab-flip", i),
                        tr(label).to_owned(),
                        *flip == f,
                        t,
                        cx,
                        move |d, _| {
                            if let Filter::LabInvert(x) = &mut d.filter {
                                *x = f;
                            }
                        },
                    ));
                }
            }
            Filter::Grain(g) => {
                let rows: [(&'static str, &'static str, String, u8); 3] = [
                    (
                        "grain-l",
                        mark("lightness"),
                        format!("{:.0}", g.lightness),
                        0,
                    ),
                    ("grain-c", mark("chroma"), format!("{:.0}", g.chroma), 1),
                    ("grain-h", mark("hue"), format!("{:.0}", g.hue), 2),
                ];
                for (id, label, shown, field) in rows {
                    out.push(stepper(id, label, shown, t, cx, move |d, by| {
                        if let Filter::Grain(g) = &mut d.filter {
                            let (v, top) = match field {
                                0 => (&mut g.lightness, 50.0),
                                1 => (&mut g.chroma, 50.0),
                                _ => (&mut g.hue, 180.0),
                            };
                            *v = (*v + by as f32).clamp(0.0, top);
                        }
                    }));
                }
                out.push(stepper(
                    "grain-seed",
                    mark("seed"),
                    g.seed.to_string(),
                    t,
                    cx,
                    |d, by| {
                        if let Filter::Grain(g) = &mut d.filter {
                            g.seed = g.seed.saturating_add_signed(i64::from(by));
                        }
                    },
                ));
                for (i, b) in [1u8, 2, 4].into_iter().enumerate() {
                    out.push(chip(
                        ("grain-block", i),
                        fill(tr("{0} px blocks"), &[&b]),
                        g.block == b,
                        t,
                        cx,
                        move |d, _| {
                            if let Filter::Grain(g) = &mut d.filter {
                                g.block = b;
                            }
                        },
                    ));
                }
            }
        }
        out
    }

    /// Makes the palette that `source` gives for the frame on screen the sprite's
    /// palette, as one undo step.
    fn palette_from_reduce(&mut self, source: xd_art_paint::reduce::Source) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let colors = xd_art_paint::reduce::palette_of(source, &doc.sprite, doc.frame);
        let pal = xd_art_doc::palette::Palette::new(colors.iter().map(|c| [c[0], c[1], c[2], 255]));
        match doc.sprite.set_palette(pal) {
            Ok(()) => {
                self.notice = Some(
                    xd_art_text::fill(tr("the palette now has {0} colors"), &[&colors.len()])
                        .into(),
                );
                doc.refresh();
            }
            Err(e) => self.notice = Some(e.to_string().into()),
        }
    }

    /// Shows the original while held.
    pub(crate) fn compare_filter(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(d) = self.filter_dlg.as_mut()
            && d.comparing != on
        {
            d.comparing = on;
            if let Some(doc) = self.docs.get_mut(self.active) {
                doc.view.invalidate_all(&doc.sprite);
            }
            cx.notify();
        }
    }

    /// The dialog, when open.
    pub(crate) fn filter_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.filter_dlg.as_ref()?;
        let doc = self.doc()?;
        let settings = self.filter_settings(d, t, cx);
        let mut target = vec![
            chip(
                "filter-layers",
                tr(if d.all_layers {
                    mark("every shown layer")
                } else {
                    mark("this layer")
                })
                .to_owned(),
                d.all_layers,
                t,
                cx,
                |d, _| d.all_layers = !d.all_layers,
            ),
            chip(
                "filter-frames",
                tr(if d.all_frames {
                    mark("every frame")
                } else {
                    mark("this frame")
                })
                .to_owned(),
                d.all_frames,
                t,
                cx,
                |d, _| d.all_frames = !d.all_frames,
            ),
        ];
        for (i, name) in ["R", "G", "B", "A"].into_iter().enumerate() {
            target.push(chip(
                ("filter-channel", i),
                name.to_owned(),
                d.channels.0[i],
                t,
                cx,
                move |d, _| d.channels.0[i] = !d.channels.0[i],
            ));
        }
        let selected = doc.sprite.selection().is_some();
        let button = |id: &'static str, label: &'static str, apply: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if apply { t.accent } else { t.border })
                .hover(|d| d.border_color(t.accent))
                .on_click(cx.listener(move |s, _, _, cx| s.finish_filter(apply, cx)))
                .child(tr(label).to_owned())
        };
        let waiting = d.preview.image().is_none();
        Some(
            div()
                .id("filter-dialog")
                .absolute()
                .top(px(48.0))
                .left(px(12.0))
                .w(px(300.0))
                .max_h(px(560.0))
                .overflow_y_scroll()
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
                        .text_color(t.text)
                        .child(tr(Kind::of(&d.filter).title()).to_owned()),
                )
                .child(div().flex().flex_wrap().gap_1().children(settings))
                .child(div().text_color(t.muted).child(tr("apply to").to_owned()))
                .child(div().flex().flex_wrap().gap_1().children(target))
                .children(selected.then(|| note(mark("only inside the selection"), t)))
                .children(waiting.then(|| note(mark("working on the preview"), t)))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(button("filter-apply", mark("apply"), true))
                        .child(button("filter-cancel", mark("Cancel"), false))
                        .child(
                            div()
                                .id("filter-compare")
                                .px_2()
                                .py(px(2.0))
                                .rounded(px(3.0))
                                .border_1()
                                .border_color(if d.comparing { t.accent } else { t.border })
                                .text_color(t.muted)
                                .hover(|d| d.text_color(t.text))
                                .on_mouse_down(
                                    gpui::MouseButton::Left,
                                    cx.listener(|s, _, _, cx| s.compare_filter(true, cx)),
                                )
                                .on_mouse_up(
                                    gpui::MouseButton::Left,
                                    cx.listener(|s, _, _, cx| s.compare_filter(false, cx)),
                                )
                                .child(tr(mark("hold to see the original")).to_owned()),
                        ),
                )
                .into_any_element(),
        )
    }
}

fn note(text: &'static str, t: Palette) -> AnyElement {
    div()
        .w_full()
        .text_color(t.muted)
        .child(tr(text).to_owned())
        .into_any_element()
}

/// Remembers the settings each filter was last applied with.
pub type Last = HashMap<Kind, Filter>;

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};
    use xd_art_doc::image::Rect;

    fn image(v: u8) -> Image {
        let mut i = Image::new(1, 1, ColorMode::Rgba).unwrap();
        i.fill(pack([v, v, v, 255]));
        i
    }

    #[test]
    fn a_late_preview_is_dropped_and_only_the_latest_shows() {
        let mut p = Previews::default();
        let first = p.ask();
        let second = p.ask();
        assert!(!p.arrive(first, image(1)), "older than the last asked");
        assert!(p.image().is_none());
        assert!(p.arrive(second, image(2)));
        assert_eq!(p.image().map(|i| i.at(0, 0)), Some(pack([2, 2, 2, 255])));
        let third = p.ask();
        assert!(!p.arrive(second, image(9)), "the same one twice");
        assert_eq!(
            p.image().map(|i| i.at(0, 0)),
            Some(pack([2, 2, 2, 255])),
            "kept until the new one"
        );
        assert!(p.arrive(third, image(3)));
    }

    /// A 2 by 1 document, black then white, on one layer.
    fn doc() -> super::super::session::Session {
        let mut d = super::super::input::tests::doc();
        let l = d.layer.unwrap();
        d.sprite.begin("paint");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(0, 0, 2, 1)).unwrap();
        let img = d.sprite.edit(id, Rect::new(0, 0, 2, 1)).unwrap();
        img.set(0, 0, pack([0, 0, 0, 255]));
        img.set(1, 0, pack([255, 255, 255, 255]));
        d.sprite.commit();
        d
    }

    #[test]
    fn the_preview_is_what_applying_gives_and_changes_nothing() {
        let mut d = doc();
        let before = xd_art_paint::compose::frame_image(&d.sprite, 0);
        let steps = d.sprite.history().done().count();
        let f = Kind::Invert.start([0; 4], [0; 4]);
        let t = target(&d, false, false, Channels::default()).unwrap();
        let shown = preview_image(&d.sprite, &f, &t, 0);
        assert_eq!(
            xd_art_paint::compose::frame_image(&d.sprite, 0).bytes(),
            before.bytes()
        );
        assert_eq!(d.sprite.history().done().count(), steps);
        f.run(&mut d.sprite, &t).unwrap();
        assert_eq!(
            xd_art_paint::compose::frame_image(&d.sprite, 0).bytes(),
            shown.bytes()
        );
        assert_ne!(shown.bytes(), before.bytes());
    }

    #[test]
    fn every_shown_layer_leaves_out_hidden_and_locked_ones() {
        let mut d = doc();
        let a = d.layer.unwrap();
        let b = d.sprite.add_layer("b", None, 1).unwrap();
        let c = d.sprite.add_layer("c", None, 2).unwrap();
        d.sprite
            .set_layer(b, Some(false), None, None, None)
            .unwrap();
        d.sprite.set_layer(c, None, Some(true), None, None).unwrap();
        d.sprite.add_frame(1);
        let t = target(&d, true, true, Channels::default()).unwrap();
        assert_eq!(t.layers, [a]);
        assert_eq!(t.frames, [0, 1]);
        let one = target(&d, false, false, Channels([true, false, false, false])).unwrap();
        assert_eq!((one.layers, one.frames), (vec![a], vec![0]));
        d.layer = None;
        assert!(target(&d, false, false, Channels::default()).is_none());
    }

    #[test]
    fn every_kind_starts_with_its_own_filter() {
        for k in [
            Kind::Replace,
            Kind::Invert,
            Kind::Curves,
            Kind::Convolve,
            Kind::Despeckle,
            Kind::Hue,
            Kind::Adjust,
            Kind::Reduce,
            Kind::LabInvert,
            Kind::Grain,
        ] {
            assert_eq!(Kind::of(&k.start([1; 4], [2; 4])), k);
        }
    }
}
