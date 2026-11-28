//! The status bar: the last notice on the left, and on the right where the pointer is,
//! the color under it, the selection size, the zoom, the frame and the layer.

use gpui::{AnyElement, Context, Rgba, div, prelude::*, px};
use xd_art_doc::color::unpack;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// What the right side of the status bar shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// The pixel under the pointer, when it is inside the sprite.
    pub at: Option<(i32, i32)>,
    /// The color seen there, all layers together.
    pub color: Option<[u8; 4]>,
    /// Width and height of the selection's bounds.
    pub selection: Option<(u32, u32)>,
    /// Zoom in percent.
    pub zoom: u32,
    /// Whether the zoom is a whole number, so pixels show sharp.
    pub crisp: bool,
    /// The frame shown, from 1, and how many there are.
    pub frame: (usize, usize),
    /// The active layer's name.
    pub layer: Option<String>,
    /// The tag of the frame shown, the frame's place in it from 1, and its length.
    pub tag: Option<(String, usize, usize)>,
}

impl Info {
    /// Reads `doc` with the pointer over sprite pixel `hover`.
    #[must_use]
    pub fn of(doc: &Session, hover: Option<(i32, i32)>) -> Self {
        let s = &doc.sprite;
        let (w, h) = s.size();
        let at = hover.filter(|&(x, y)| x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h);
        Self {
            at,
            color: at.and_then(|(x, y)| doc.view.image().get(x, y)).map(unpack),
            selection: s
                .selection()
                .and_then(xd_art_doc::selection::Mask::bounds)
                .map(|b| (b.w, b.h)),
            zoom: (doc.camera.zoom * 100.0).round() as u32,
            crisp: doc.camera.crisp(),
            frame: (doc.frame + 1, s.frame_count()),
            layer: doc.layer.and_then(|l| s.layer(l)).map(|l| l.name.clone()),
            tag: super::timeline::tag_at(s, doc.frame).map(|i| {
                let t = &s.tags()[i];
                (t.name.clone(), doc.frame - t.from + 1, t.to - t.from + 1)
            }),
        }
    }

    /// The text fields, left to right.
    #[must_use]
    pub fn fields(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some((x, y)) = self.at {
            out.push(format!("{x}, {y}"));
        }
        if let Some(c) = self.color {
            out.push(if c[3] == 0 {
                tr("clear").to_owned()
            } else {
                format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
            });
        }
        if let Some((w, h)) = self.selection {
            out.push(fill(tr("selection {0} x {1}"), &[&w, &h]));
        }
        out.push(if self.crisp {
            fill(tr("{0}% crisp"), &[&self.zoom])
        } else {
            format!("{}%", self.zoom)
        });
        out.push(fill(tr("frame {0}/{1}"), &[&self.frame.0, &self.frame.1]));
        if let Some((name, at, len)) = &self.tag {
            out.push(fill(tr("{0} {1}/{2}"), &[name, at, len]));
        }
        if let Some(l) = &self.layer {
            out.push(l.clone());
        }
        out
    }
}

impl Studio {
    /// The status bar, above the footer.
    pub(crate) fn status_bar(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let notice = self.notice.clone().unwrap_or_else(|| tr("Studio").into());
        let info = self.doc().map(|d| Info::of(d, self.hover));
        let swatch = info.as_ref().and_then(|i| i.color).map(|c| {
            div()
                .size(px(10.0))
                .border_1()
                .border_color(t.border)
                .bg(Rgba {
                    r: f32::from(c[0]) / 255.0,
                    g: f32::from(c[1]) / 255.0,
                    b: f32::from(c[2]) / 255.0,
                    a: f32::from(c[3]) / 255.0,
                })
        });
        // A running export, with a way to stop it.
        let exporting = self.exporting.as_ref().map(|p| {
            use std::sync::atomic::Ordering;
            let (done, total) = (
                p.done.load(Ordering::Relaxed),
                p.total.load(Ordering::Relaxed),
            );
            div()
                .flex_none()
                .flex()
                .gap_1()
                .child(fill(tr("exporting {0} of {1}"), &[&done, &total.max(1)]))
                .child(
                    div()
                        .id("export-stop")
                        .px_1()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(t.border)
                        .hover(|d| d.text_color(t.text))
                        .child(tr("stop").to_owned())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.stop_export();
                            cx.notify();
                        })),
                )
        });
        // The document changed since its last sheet export.
        let stale = self
            .doc()
            .and_then(|d| {
                d.last_export
                    .as_ref()
                    .map(|(_, v)| *v != d.sprite.history().version())
            })
            .filter(|&s| s && self.exporting.is_none())
            .map(|_| {
                div().flex_none().text_color(t.accent).child(fill(
                    tr("sheet out of date: {0} exports it again"),
                    &[&self
                        .keys_of("export the sprite sheet again")
                        .unwrap_or_default()],
                ))
            });
        div()
            .h(px(22.0))
            .flex_none()
            .px_2()
            .flex()
            .items_center()
            .gap_3()
            .bg(t.panel)
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .text_color(t.muted)
            .children(
                self.field_view(super::field::Target::GoToFrame, t)
                    .map(|f| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(tr("go to frame").to_owned())
                            .child(div().w(px(60.0)).child(f))
                    }),
            )
            .children(
                self.field_view(super::field::Target::SelectArea, t)
                    .map(|f| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(tr("select x y width height").to_owned())
                            .child(div().w(px(110.0)).child(f))
                    }),
            )
            .child(div().flex_1().overflow_hidden().child(notice))
            .children(
                self.input
                    .measure()
                    .map(|m| div().flex_none().text_color(t.text).child(m)),
            )
            .children(exporting)
            .children(self.script_status(t, cx))
            .children(self.automation_status(t, cx))
            .children(stale)
            .children(swatch)
            .children(
                info.iter()
                    .flat_map(Info::fields)
                    .map(|f| div().flex_none().child(f)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;
    use xd_art_doc::sprite::Sprite;

    fn doc() -> Session {
        let s = Sprite::new(8, 4, ColorMode::Rgba).unwrap();
        let mut d = Session::new(s, 1);
        d.view.update(&d.sprite);
        d
    }

    #[test]
    fn outside_the_sprite_there_is_no_place_or_color() {
        let d = doc();
        assert_eq!(Info::of(&d, Some((8, 0))).at, None);
        assert_eq!(Info::of(&d, Some((-1, 2))).color, None);
        assert_eq!(Info::of(&d, None).at, None);
    }

    #[test]
    fn inside_it_shows_place_color_zoom_and_frame() {
        let d = doc();
        let i = Info::of(&d, Some((2, 3)));
        assert_eq!(i.at, Some((2, 3)));
        assert_eq!(i.color, Some([0, 0, 0, 0]));
        assert_eq!(i.frame, (1, 1));
        let f = i.fields();
        assert_eq!(f[0], "2, 3");
        assert_eq!(f[1], "clear");
        assert!(f.iter().any(|s| s == "frame 1/1"));
    }
}
