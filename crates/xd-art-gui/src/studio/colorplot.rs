//! The color plot: every color of the frame on screen as a dot on two axes, as large
//! as the color is common, to see ramps, gaps in a palette and near duplicates.
//!
//! The dots are worked out once per sprite version, frame and choice of axes and kept,
//! so the canvas only paints them; moving the mouse costs nothing.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui::{AnyElement, Bounds, Context, Pixels, Rgba, Window, canvas, div, prelude::*, px};
use xd_art_core::cielab;
use xd_art_core::hsl::to_hsl;
use xd_art_core::ok;
use xd_art_doc::color::unpack;
use xd_art_doc::image::Image;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// Most colors drawn: the most common ones, so a photo does not bury the plot.
pub const MOST: usize = 1024;

/// The plot's side, in logical pixels.
const SIDE: f32 = 240.0;

/// The two axes the colors are spread over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Axes {
    /// LCH hue across, lightness up.
    #[default]
    HueLightness,
    /// CIELAB a across, b up.
    LabAB,
    /// HSL hue across, lightness up.
    HslHueLightness,
    /// Oklab a across, b up.
    OklabAB,
    /// Red across, green up.
    RedGreen,
}

impl Axes {
    /// Every choice, in order.
    pub const ALL: [Self; 5] = [
        Self::HueLightness,
        Self::LabAB,
        Self::HslHueLightness,
        Self::OklabAB,
        Self::RedGreen,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::HueLightness => mark("LCH hue and lightness"),
            Self::LabAB => mark("LAB a and b"),
            Self::HslHueLightness => mark("HSL hue and lightness"),
            Self::OklabAB => mark("Oklab a and b"),
            Self::RedGreen => mark("red and green"),
        }
    }

    /// Where `c` goes, `0..=1` each way, y growing down as on screen.
    #[must_use]
    pub fn place(self, c: [u8; 3]) -> (f32, f32) {
        let (x, up) = match self {
            Self::HueLightness => {
                let l = cielab::lch(cielab::from_srgb(cielab::unit(c)));
                (l.h / 360.0, l.l / 100.0)
            }
            Self::LabAB => {
                let l = cielab::from_srgb(cielab::unit(c));
                ((l.a + 128.0) / 256.0, (l.b + 128.0) / 256.0)
            }
            Self::HslHueLightness => {
                let [h, _, l] = to_hsl(c);
                (f64::from(h), f64::from(l))
            }
            Self::OklabAB => {
                let l = ok::from_srgb(ok::unit(c));
                (f64::from((l.a + 0.4) / 0.8), f64::from((l.b + 0.4) / 0.8))
            }
            Self::RedGreen => (f64::from(c[0]) / 255.0, f64::from(c[1]) / 255.0),
        };
        (x.clamp(0.0, 1.0) as f32, (1.0 - up).clamp(0.0, 1.0) as f32)
    }
}

/// One color on the plot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dot {
    /// Across, `0..=1`.
    pub x: f32,
    /// Down, `0..=1`.
    pub y: f32,
    /// Radius in logical pixels.
    pub r: f32,
    /// The color.
    pub color: [u8; 3],
    /// How many pixels have it.
    pub count: u64,
}

/// The colors of `img` that are not transparent, with how many pixels have each, the
/// most common first (equal counts by color, so the order is stable).
#[must_use]
pub fn colors_of(img: &Image) -> Vec<([u8; 3], u64)> {
    let mut seen: HashMap<[u8; 3], u64> = HashMap::new();
    for v in img.pixels() {
        let [r, g, b, a] = unpack(v);
        if a > 0 {
            *seen.entry([r, g, b]).or_default() += 1;
        }
    }
    let mut out: Vec<_> = seen.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// The dots for `colors` on `axes`, at most [`MOST`]: radius from 2 to 9 pixels by the
/// square root of the share of the most common color, so area follows count.
#[must_use]
pub fn dots(colors: &[([u8; 3], u64)], axes: Axes) -> Vec<Dot> {
    let top = colors.first().map_or(1, |c| c.1).max(1) as f32;
    colors
        .iter()
        .take(MOST)
        .map(|&(color, count)| {
            let (x, y) = axes.place(color);
            Dot {
                x,
                y,
                r: 2.0 + 7.0 * (count as f32 / top).sqrt(),
                color,
                count,
            }
        })
        .collect()
}

/// The dot under `(x, y)` (logical pixels from the plot's corner, `side` across): the
/// nearest one whose radius, plus two pixels of slack, reaches the point.
#[must_use]
pub fn hit(dots: &[Dot], x: f32, y: f32, side: f32) -> Option<usize> {
    dots.iter()
        .enumerate()
        .map(|(i, d)| {
            let (dx, dy) = (d.x * side - x, d.y * side - y);
            (i, dx * dx + dy * dy, d.r + 2.0)
        })
        .filter(|&(_, d2, reach)| d2 <= reach * reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, ..)| i)
}

/// The dots drawn on a dark square `side` pixels across, for saving as a picture.
#[must_use]
pub fn raster(dots: &[Dot], side: u32) -> xd_art_core::buffer::Image {
    let mut img = xd_art_core::buffer::Image::new(side, side, [24, 24, 28])
        .unwrap_or_else(|_| xd_art_core::buffer::Image::new(1, 1, [0; 3]).expect("one pixel"));
    let k = side as f32 / SIDE;
    // Common colors last, so they sit on top.
    for d in dots.iter().rev() {
        let (cx, cy, r) = (d.x * side as f32, d.y * side as f32, d.r * k);
        let (x0, x1) = (
            (cx - r).floor().max(0.0) as u32,
            ((cx + r).ceil() as u32).min(side),
        );
        let (y0, y1) = (
            (cy - r).floor().max(0.0) as u32,
            ((cy + r).ceil() as u32).min(side),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                if dx * dx + dy * dy <= r * r {
                    img.set(x, y, [d.color[0], d.color[1], d.color[2], 255]);
                }
            }
        }
    }
    img
}

/// What the dots were made for: document, its version, frame and axes.
type Key = (usize, u64, usize, Axes);

/// The open plot.
#[derive(Default)]
pub struct PlotDialog {
    /// The axes.
    pub axes: Axes,
    dots: RefCell<Option<(Key, Vec<Dot>)>>,
    /// Where the plot was laid out last frame.
    pub bounds: std::rc::Rc<Cell<Bounds<Pixels>>>,
}

fn rgb(c: [u8; 3]) -> Rgba {
    Rgba {
        r: f32::from(c[0]) / 255.0,
        g: f32::from(c[1]) / 255.0,
        b: f32::from(c[2]) / 255.0,
        a: 1.0,
    }
}

impl Studio {
    /// Opens or closes the plot.
    pub(crate) fn toggle_plot(&mut self, cx: &mut Context<Self>) {
        if self.plot_dlg.take().is_none() {
            self.plot_dlg = Some(PlotDialog::default());
        }
        cx.notify();
    }

    /// The dots of the frame on screen, made again only when something changed.
    fn plot_dots(&self, d: &PlotDialog) -> Vec<Dot> {
        let Some(doc) = self.doc() else {
            return Vec::new();
        };
        let key = (
            self.active,
            doc.sprite.history().version(),
            doc.frame,
            d.axes,
        );
        let mut kept = d.dots.borrow_mut();
        if let Some((k, v)) = kept.as_ref()
            && *k == key
        {
            return v.clone();
        }
        let img = xd_art_paint::compose::frame_image(&doc.sprite, doc.frame);
        let v = dots(&colors_of(&img), d.axes);
        *kept = Some((key, v.clone()));
        v
    }

    /// Follows a click on the plot at window position `p`: the color under it becomes
    /// the foreground, and its pixels on the active layer are selected.
    fn plot_click(&mut self, p: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let Some(d) = self.plot_dlg.as_ref() else {
            return;
        };
        let b = d.bounds.get();
        let (x, y) = (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y));
        let shown = self.plot_dots(d);
        let Some(i) = hit(&shown, x, y, f32::from(b.size.width)) else {
            return;
        };
        let c = shown[i].color;
        self.tools.fg = [c[0], c[1], c[2], 255];
        if let Some(doc) = self.docs.get_mut(self.active)
            && let Some(layer) = doc.layer
        {
            let v = doc.sprite.value([c[0], c[1], c[2], 255]);
            let mask = xd_art_paint::select::by_color(&doc.sprite, layer, doc.frame, v);
            if doc
                .sprite
                .select(&mask, xd_art_doc::selection::Op::Replace)
                .is_ok()
            {
                doc.refresh();
            }
            self.notice = Some(
                fill(
                    tr("{0}: {1} pixels"),
                    &[&super::picker::hex(c), &shown[i].count],
                )
                .into(),
            );
        }
        cx.notify();
    }

    /// Saves the plot as a picture, at four times its size on screen.
    fn export_plot(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.plot_dlg.as_ref() else {
            return;
        };
        let img = raster(&self.plot_dots(d), (SIDE * 4.0) as u32);
        let pick = cx.prompt_for_new_path(&std::path::PathBuf::new(), Some("colors.png"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = pick.await else {
                return;
            };
            let saved = xd_art_core::io::save(&img, &path);
            this.update(cx, |s, cx| {
                s.notice = Some(match saved {
                    Ok(()) => fill(tr("wrote {0}"), &[&path.display()]).into(),
                    Err(e) => e.to_string().into(),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The plot, when open.
    pub(crate) fn plot_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.plot_dlg.as_ref()?;
        let shown = self.plot_dots(d);
        let count = shown.len();
        let seen = d.bounds.clone();
        let back = t.elevated;
        let draw = canvas(
            move |b: Bounds<Pixels>, _: &mut Window, _: &mut gpui::App| seen.set(b),
            move |b: Bounds<Pixels>, (), window: &mut Window, _| {
                window.paint_quad(gpui::fill(b, back));
                let w = f32::from(b.size.width);
                for dot in shown.iter().rev() {
                    let r = dot.r;
                    let at = b.origin + gpui::point(px(dot.x * w - r), px(dot.y * w - r));
                    window.paint_quad(
                        gpui::fill(
                            Bounds::new(at, gpui::size(px(2.0 * r), px(2.0 * r))),
                            rgb(dot.color),
                        )
                        .corner_radii(px(r)),
                    );
                }
            },
        )
        .size(px(SIDE));
        let axes =
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(Axes::ALL.into_iter().enumerate().map(|(i, a)| {
                    form::chip(("plot-axes", i), tr(a.label()).to_owned(), d.axes == a, t).on_click(
                        cx.listener(move |s, _, _, cx| {
                            if let Some(d) = s.plot_dlg.as_mut() {
                                d.axes = a;
                            }
                            cx.notify();
                        }),
                    )
                }));
        Some(
            panel("plot-dialog", tr("color plot").to_owned(), SIDE + 26.0, t)
                .child(axes)
                .child(
                    div()
                        .relative()
                        .id("plot-area")
                        .on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                                s.plot_click(e.position, cx)
                            }),
                        )
                        .child(draw),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child(fill(tr("{0} colors"), &[&count])),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            form::button("plot-export", tr("save as a picture").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.export_plot(cx))),
                        )
                        .child(
                            form::button("plot-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_plot(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, pack};

    fn picture(colors: &[[u8; 4]]) -> Image {
        let mut img = Image::new(colors.len() as u32, 1, ColorMode::Rgba).unwrap();
        for (i, c) in colors.iter().enumerate() {
            img.set(i as i32, 0, pack(*c));
        }
        img
    }

    #[test]
    fn colors_are_counted_most_common_first_without_transparent_ones() {
        let img = picture(&[[1, 2, 3, 255], [9, 9, 9, 255], [1, 2, 3, 255], [5, 5, 5, 0]]);
        assert_eq!(colors_of(&img), vec![([1, 2, 3], 2), ([9, 9, 9], 1)]);
    }

    #[test]
    fn dots_land_where_their_axes_say() {
        let (x, y) = Axes::RedGreen.place([255, 0, 0]);
        assert_eq!((x, y), (1.0, 1.0), "right and at the bottom");
        let (_, y) = Axes::HueLightness.place([255, 255, 255]);
        assert!(y.abs() < 1e-4, "white at the top");
        let (x, y) = Axes::LabAB.place([128, 128, 128]);
        assert!(
            (x - 0.5).abs() < 0.01 && (y - 0.5).abs() < 0.01,
            "gray in the middle"
        );
        let d = dots(&[([0; 3], 100), ([255; 3], 25)], Axes::RedGreen);
        assert_eq!(d[0].r, 9.0);
        assert!(
            (d[1].r - 5.5).abs() < 1e-5,
            "half the radius growth for a quarter"
        );
    }

    #[test]
    fn a_click_finds_the_nearest_dot_it_reaches() {
        let d = vec![
            Dot {
                x: 0.5,
                y: 0.5,
                r: 4.0,
                color: [1; 3],
                count: 9,
            },
            Dot {
                x: 0.52,
                y: 0.5,
                r: 2.0,
                color: [2; 3],
                count: 1,
            },
        ];
        assert_eq!(hit(&d, 100.0, 100.0, 200.0), Some(0));
        assert_eq!(
            hit(&d, 104.5, 100.0, 200.0),
            Some(1),
            "nearer to the small one"
        );
        assert_eq!(hit(&d, 150.0, 20.0, 200.0), None);
        assert_eq!(
            hit(&d, 100.0, 105.5, 200.0),
            Some(0),
            "the slack reaches it"
        );
    }

    #[test]
    fn the_saved_picture_has_the_dots() {
        let d = dots(&[([200, 10, 10], 4)], Axes::RedGreen);
        let img = raster(&d, 96);
        let at = |x: u32, y: u32| img.get(x, y).unwrap();
        let (cx, cy) = ((d[0].x * 96.0) as u32, (d[0].y * 96.0) as u32);
        assert_eq!(at(cx.min(95), cy.min(95)), [200, 10, 10, 255]);
        assert_eq!(at(0, 0), [24, 24, 28, 255]);
    }
}
