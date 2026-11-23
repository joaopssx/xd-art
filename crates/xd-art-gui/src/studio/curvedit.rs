//! The curve editor of the curves filter: input across, output up, with the points to
//! drag. A press near a point picks it up; a press anywhere else adds a point there and
//! picks that up; a right click on a point removes it. A point moves between its
//! neighbours and never past them, and a curve keeps at least two points. Behind the
//! curve, when shown, is the histogram of the channel being edited on the active cel.
//!
//! Curves of one's own are kept in `curves.txt` next to the settings, each as a line
//! `[name]` followed by the curves as `Curves::to_text` writes them.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, MouseButton, Pixels, Point, Window, canvas, div, prelude::*, px,
};
use xd_art_doc::color::{luma, unpack};
use xd_art_doc::image::Image;
use xd_art_paint::filter::Filter;
use xd_art_paint::filter::curve::{Curve, Curves};
use xd_art_ui::theme::Palette;

use super::Studio;
use super::panels::Drag;

/// Side of the editor, in logical pixels.
pub const SIDE: f32 = 220.0;
/// How close a press must be to a point to pick it up, in logical pixels.
const REACH: f32 = 8.0;

/// The curve of channel `ch`: 0 red, green and blue together, then red, green, blue
/// and alpha.
#[must_use]
pub fn channel(c: &Curves, ch: usize) -> &Curve {
    match ch {
        1 => &c.red,
        2 => &c.green,
        3 => &c.blue,
        4 => &c.alpha,
        _ => &c.rgb,
    }
}

fn channel_mut(c: &mut Curves, ch: usize) -> &mut Curve {
    match ch {
        1 => &mut c.red,
        2 => &mut c.green,
        3 => &mut c.blue,
        4 => &mut c.alpha,
        _ => &mut c.rgb,
    }
}

/// The point under `(x, y)`, each from 0 to 1 across and down the editor.
#[must_use]
pub fn at(x: f32, y: f32) -> (u8, u8) {
    let v = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u8;
    (v(x), v(1.0 - y))
}

/// The point of `c` nearest `p` within `reach` values, if any.
#[must_use]
pub fn nearest(c: &Curve, p: (u8, u8), reach: f32) -> Option<usize> {
    c.points()
        .iter()
        .enumerate()
        .map(|(i, q)| {
            let d = (f32::from(q.0) - f32::from(p.0)).hypot(f32::from(q.1) - f32::from(p.1));
            (i, d)
        })
        .filter(|&(_, d)| d <= reach)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// `c` with point `i` moved toward `to`, kept strictly between its neighbours' inputs.
#[must_use]
pub fn moved(c: &Curve, i: usize, to: (u8, u8)) -> Curve {
    let mut p = c.points().to_vec();
    if i >= p.len() {
        return c.clone();
    }
    let lo = if i == 0 {
        0
    } else {
        p[i - 1].0.saturating_add(1)
    };
    let hi = if i + 1 == p.len() {
        255
    } else {
        p[i + 1].0.saturating_sub(1)
    };
    p[i] = (to.0.clamp(lo, hi.max(lo)), to.1);
    Curve::new(p)
}

/// `c` with a point at `p` added, and its index. A point at the same input is replaced.
#[must_use]
pub fn added(c: &Curve, p: (u8, u8)) -> (Curve, usize) {
    let mut pts = c.points().to_vec();
    pts.push(p);
    let n = Curve::new(pts);
    let i = n.points().iter().position(|q| q.0 == p.0).unwrap_or(0);
    (n, i)
}

/// `c` without point `i`, unless only two are left.
#[must_use]
pub fn removed(c: &Curve, i: usize) -> Curve {
    let mut p = c.points().to_vec();
    if p.len() > 2 && i < p.len() {
        p.remove(i);
    }
    Curve::new(p)
}

/// How many pixels have each value, for channel `ch` of `img` (lightness for 0).
/// Fully clear pixels are not counted.
#[must_use]
pub fn histogram(img: &Image, ch: usize) -> [u32; 256] {
    let mut h = [0u32; 256];
    for c in img.pixels().map(unpack).filter(|c| c[3] > 0) {
        let v = match ch {
            1..=4 => c[ch - 1],
            _ => luma([c[0], c[1], c[2]]),
        };
        h[usize::from(v)] += 1;
    }
    h
}

/// Saved curves as text.
#[must_use]
pub fn write_saved(saved: &[(String, Curves)]) -> String {
    let mut out = String::new();
    for (name, c) in saved {
        out.push('[');
        out.push_str(name);
        out.push_str("]\n");
        out.push_str(&c.to_text());
    }
    out
}

/// Saved curves read back from [`write_saved`]'s text. A section that does not read
/// is left out.
#[must_use]
pub fn read_saved(text: &str) -> Vec<(String, Curves)> {
    let mut out = Vec::new();
    let mut name: Option<String> = None;
    let mut body = String::new();
    let mut flush = |name: &mut Option<String>, body: &mut String| {
        if let Some(n) = name.take()
            && let Some(c) = Curves::from_text(body)
        {
            out.push((n, c));
        }
        body.clear();
    };
    for line in text.lines() {
        let l = line.trim();
        if let Some(n) = l.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            flush(&mut name, &mut body);
            name = Some(n.to_owned());
        } else {
            body.push_str(l);
            body.push('\n');
        }
    }
    flush(&mut name, &mut body);
    out
}

/// Where saved curves are kept.
#[must_use]
pub fn saved_path() -> Option<std::path::PathBuf> {
    crate::config::path().map(|p| p.with_file_name("curves.txt"))
}

/// The curves saved so far.
#[must_use]
pub fn load_saved() -> Vec<(String, Curves)> {
    saved_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| read_saved(&t))
        .unwrap_or_default()
}

/// Keeps `c` as `name`, replacing one saved under the same name.
///
/// # Errors
///
/// The file could not be written.
pub fn save(name: &str, c: &Curves) -> Result<(), String> {
    let path = saved_path().ok_or("no settings folder")?;
    let mut all = load_saved();
    all.retain(|(n, _)| n != name);
    all.push((name.to_owned(), c.clone()));
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, write_saved(&all)).map_err(|e| e.to_string())
}

/// The editor's place and state in the dialog.
#[derive(Debug, Default)]
pub struct Editor {
    /// The channel edited: 0 red, green and blue, then red, green, blue, alpha.
    pub channel: usize,
    /// Show the histogram behind the curve.
    pub histogram: bool,
    /// The histograms of the active cel, by channel, counted when the dialog opened.
    pub counts: Option<Box<[[u32; 256]; 5]>>,
    /// Where the editor was last drawn.
    pub bounds: Rc<Cell<Bounds<Pixels>>>,
}

impl Studio {
    /// The point under the pointer, from the editor's last bounds.
    fn curve_point(&self, p: Point<Pixels>) -> Option<(u8, u8)> {
        let b = self.filter_dlg.as_ref()?.curves.bounds.get();
        let x = f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.0);
        let y = f32::from(p.y - b.origin.y) / f32::from(b.size.height).max(1.0);
        Some(at(x, y))
    }

    /// Changes the edited curve with `f` and asks for a new preview.
    fn edit_curve(&mut self, f: impl FnOnce(&Curve) -> Curve, cx: &mut Context<Self>) {
        let Some(d) = self.filter_dlg.as_mut() else {
            return;
        };
        let ch = d.curves.channel;
        if let Filter::Curves(c) = &mut d.filter {
            let new = f(channel(c, ch));
            *channel_mut(c, ch) = new;
        }
        self.preview_filter(cx);
    }

    /// A press on the editor.
    fn curve_press(&mut self, p: Point<Pixels>, right: bool, cx: &mut Context<Self>) {
        let Some(pt) = self.curve_point(p) else {
            return;
        };
        let Some(d) = self.filter_dlg.as_ref() else {
            return;
        };
        let Filter::Curves(c) = &d.filter else {
            return;
        };
        let curve = channel(c, d.curves.channel).clone();
        let reach = REACH * 255.0 / SIDE;
        let near = nearest(&curve, pt, reach);
        if right {
            if let Some(i) = near {
                self.edit_curve(|c| removed(c, i), cx);
            }
            return;
        }
        let i = match near {
            Some(i) => i,
            None => {
                let (n, i) = added(&curve, pt);
                self.edit_curve(|_| n, cx);
                i
            }
        };
        self.drag = Some(Drag::CurvePoint(i));
    }

    /// Point `i` dragged to the pointer.
    pub(crate) fn curve_drag(&mut self, i: usize, p: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(pt) = self.curve_point(p) {
            self.edit_curve(|c| moved(c, i, pt), cx);
        }
    }

    /// The editor for the dialog's curves.
    pub(crate) fn curve_editor(
        &self,
        c: &Curves,
        ed: &Editor,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let curve = channel(c, ed.channel).clone();
        let table = curve.table();
        let counts = ed
            .histogram
            .then(|| ed.counts.as_ref().map(|h| h[ed.channel]))
            .flatten();
        let seen = ed.bounds.clone();
        let (line, dot, bars, grid) = (t.text, t.accent, t.elevated, t.border);
        let draw = canvas(
            move |b: Bounds<Pixels>, _: &mut Window, _: &mut gpui::App| seen.set(b),
            move |b: Bounds<Pixels>, (), window: &mut Window, _| {
                let s = f32::from(b.size.width) / 256.0;
                let h = f32::from(b.size.height);
                let quad = |window: &mut Window, x: f32, y: f32, w: f32, hh: f32, c| {
                    window.paint_quad(gpui::fill(
                        Bounds::new(
                            b.origin + gpui::point(px(x), px(y)),
                            gpui::size(px(w), px(hh)),
                        ),
                        c,
                    ));
                };
                for q in 1..4 {
                    let at = q as f32 * h / 4.0;
                    quad(window, 0.0, at, 256.0 * s, 1.0, grid);
                    quad(window, at, 0.0, 1.0, h, grid);
                }
                if let Some(counts) = counts {
                    let top = counts.iter().copied().max().unwrap_or(1).max(1) as f32;
                    for (v, &n) in counts.iter().enumerate() {
                        let bar = h * (n as f32 / top);
                        quad(window, v as f32 * s, h - bar, s.max(1.0), bar, bars);
                    }
                }
                for (v, &o) in table.iter().enumerate() {
                    let y = h - (f32::from(o) / 255.0) * h;
                    quad(window, v as f32 * s, y - 1.0, s.max(1.0), 2.0, line);
                }
            },
        )
        .size_full();
        let dots = curve.points().iter().map(|&(x, y)| {
            div()
                .absolute()
                .left(px(f32::from(x) / 255.0 * SIDE - 4.0))
                .top(px((1.0 - f32::from(y) / 255.0) * SIDE - 4.0))
                .size(px(8.0))
                .rounded(px(2.0))
                .bg(dot)
        });
        div()
            .id("curve-editor")
            .relative()
            .size(px(SIDE))
            .bg(t.base)
            .border_1()
            .border_color(t.border)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    s.curve_press(e.position, false, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    s.curve_press(e.position, true, cx);
                }),
            )
            .child(draw)
            .children(dots)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_map_to_values_with_output_up() {
        assert_eq!(at(0.0, 1.0), (0, 0));
        assert_eq!(at(1.0, 0.0), (255, 255));
        assert_eq!(at(0.5, 0.25), (128, 191));
        assert_eq!(at(-1.0, 2.0), (0, 0));
    }

    #[test]
    fn points_move_between_their_neighbours_and_stay_at_least_two() {
        let c = Curve::new(vec![(0, 0), (100, 120), (200, 200), (255, 255)]);
        let m = moved(&c, 1, (230, 50));
        assert_eq!(m.points()[1], (199, 50), "stops before the next point");
        let m = moved(&c, 2, (10, 90));
        assert_eq!(m.points()[2], (101, 90), "stops after the one before");
        assert_eq!(
            moved(&c, 0, (40, 30)).points()[0],
            (40, 30),
            "the first point moves in too"
        );
        assert_eq!(moved(&c, 9, (1, 1)), c);
        let (a, i) = added(&c, (150, 10));
        assert_eq!((a.points().len(), i, a.points()[i]), (5, 2, (150, 10)));
        let (same, _) = added(&c, (100, 7));
        assert_eq!(same.points()[1], (100, 7), "the same input replaces");
        let two = removed(&removed(&c, 1), 1);
        assert_eq!(two.points().len(), 2);
        assert_eq!(removed(&two, 0).points().len(), 2, "never fewer than two");
        assert_eq!(nearest(&c, (102, 118), 5.0), Some(1));
        assert_eq!(nearest(&c, (150, 150), 5.0), None);
    }

    #[test]
    fn histograms_count_by_channel_and_skip_clear_pixels() {
        let mut img = Image::new(3, 1, xd_art_doc::color::ColorMode::Rgba).unwrap();
        img.set(0, 0, xd_art_doc::color::pack([10, 20, 30, 255]));
        img.set(1, 0, xd_art_doc::color::pack([10, 99, 30, 128]));
        let red = histogram(&img, 1);
        assert_eq!(red[10], 2);
        assert_eq!(red.iter().sum::<u32>(), 2, "the clear pixel is not counted");
        assert_eq!(histogram(&img, 4)[128], 1);
        assert_eq!(histogram(&img, 0)[usize::from(luma([10, 20, 30]))], 1);
    }

    #[test]
    fn saved_curves_round_trip() {
        let mine = Curves {
            red: Curve::new(vec![(0, 9), (255, 200)]),
            ..Curves::default()
        };
        let saved = vec![
            ("warm".to_owned(), mine.clone()),
            ("plain".to_owned(), Curves::default()),
        ];
        assert_eq!(read_saved(&write_saved(&saved)), saved);
        let broken = "[ok]\nrgb 0 0 255 200\n[bad]\nhue 1 2\n";
        let back = read_saved(broken);
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].0, "ok");
    }
}
