//! The ink selector and the dither pattern editor.

use gpui::{AnyElement, Bounds, Context, Pixels, Window, canvas, div, prelude::*, px};
use xd_art_core::settings::DitherMode;
use xd_art_paint::ink::{Ink, pattern_on};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// The kind of ink, with its settings kept apart in [`InkSettings`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// The color as it is.
    #[default]
    Simple,
    /// Laid over by alpha.
    Alpha,
    /// Only on drawn pixels, keeping their alpha.
    LockAlpha,
    /// Keeping each pixel's color, taking the color's alpha.
    CopyAlpha,
    /// A step along a palette range.
    Shade,
    /// Only pixels of the background color change.
    Replace,
    /// A dither pattern.
    Pattern,
}

impl Kind {
    /// Every kind, in menu order.
    pub const ALL: [Self; 7] = [
        Self::Simple,
        Self::Alpha,
        Self::LockAlpha,
        Self::CopyAlpha,
        Self::Shade,
        Self::Replace,
        Self::Pattern,
    ];

    /// Name for the menu.
    pub fn name(self) -> &'static str {
        match self {
            Self::Simple => mark("simple"),
            Self::Alpha => mark("blend by alpha"),
            Self::LockAlpha => mark("keep alpha"),
            Self::CopyAlpha => mark("keep color, copy alpha"),
            Self::Shade => mark("shade"),
            Self::Replace => mark("replace color"),
            Self::Pattern => mark("pattern"),
        }
    }
}

/// Ordered matrices offered for patterns.
pub const MATRICES: [DitherMode; 7] = [
    DitherMode::Bayer2,
    DitherMode::Bayer3,
    DitherMode::Bayer4,
    DitherMode::Bayer5,
    DitherMode::Bayer8,
    DitherMode::Cluster4,
    DitherMode::Cluster8,
];

/// Everything the inks are set with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InkSettings {
    /// Which ink.
    pub kind: Kind,
    /// First and last palette index of the shading range.
    pub ramp: (u8, u8),
    /// Shade lighter (toward the end of the range) or darker.
    pub lighter: bool,
    /// Pattern matrix.
    pub matrix: DitherMode,
    /// Pattern density, 0 to 255.
    pub density: u8,
    /// Patterns put the background color between dots instead of leaving them.
    pub fill_gaps: bool,
    /// Shade along this locked ramp of the document (its place in the list) instead of
    /// the range.
    pub locked: Option<u8>,
}

/// The locked ramps of `doc`, from its metadata.
#[must_use]
pub fn doc_ramps(doc: &Session) -> Vec<xd_art_core::ramps::Ramp> {
    doc.sprite
        .meta()
        .iter()
        .find(|(k, _)| k == xd_art_core::ramps::META_KEY)
        .map(|(_, v)| xd_art_core::ramps::decode(v))
        .unwrap_or_default()
}

/// Keeps `ramps` in `doc`'s metadata, as one undo step.
pub fn set_doc_ramps(doc: &mut Session, ramps: &[xd_art_core::ramps::Ramp]) {
    doc.sprite.set_meta(
        xd_art_core::ramps::META_KEY,
        &xd_art_core::ramps::encode(ramps),
    );
}

impl Default for InkSettings {
    fn default() -> Self {
        Self {
            kind: Kind::Simple,
            ramp: (0, 7),
            lighter: true,
            matrix: DitherMode::Bayer4,
            density: 128,
            fill_gaps: false,
            locked: None,
        }
    }
}

impl InkSettings {
    /// The ink to draw with on `doc`, with `bg` the background color's value there.
    pub fn ink(&self, doc: &Session, bg: u32) -> Ink {
        match self.kind {
            Kind::Simple => Ink::Simple,
            Kind::Alpha => Ink::Alpha,
            Kind::LockAlpha => Ink::LockAlpha,
            Kind::CopyAlpha => Ink::CopyAlpha,
            Kind::Shade
                if let Some(r) = self
                    .locked
                    .and_then(|i| doc_ramps(doc).into_iter().nth(usize::from(i))) =>
            {
                Ink::ShadeAlong {
                    ramp: r.indices,
                    step: if self.lighter { 1 } else { -1 },
                }
            }
            Kind::Shade => {
                let last = doc.sprite.palette().len().saturating_sub(1).min(255) as u8;
                Ink::Shade {
                    ramp: (self.ramp.0.min(last), self.ramp.1.min(last)),
                    step: if self.lighter { 1 } else { -1 },
                }
            }
            Kind::Replace => Ink::Replace { from: bg },
            Kind::Pattern => Ink::Pattern {
                matrix: self.matrix,
                density: self.density,
                other: self.fill_gaps.then_some(bg),
            },
        }
    }
}

/// A shading ramp from the palette entry nearest the current color to the one nearest
/// the background color.
#[must_use]
pub fn ramp_from_colors(
    doc: &Session,
    fg: xd_art_doc::color::Rgba,
    bg: xd_art_doc::color::Rgba,
) -> (u8, u8) {
    let p = doc.sprite.palette();
    let near = |c| {
        xd_art_doc::sprite::from_rgba(xd_art_doc::color::ColorMode::Indexed, p, c).min(255) as u8
    };
    (near(fg), near(bg))
}

/// The pattern's on and off cells over 8x8 pixels.
#[must_use]
pub fn pattern_cells(matrix: DitherMode, density: u8) -> Vec<bool> {
    (0..64)
        .map(|i| pattern_on(matrix, density, i % 8, i / 8))
        .collect()
}

fn chip(
    id: (&'static str, usize),
    label: &'static str,
    on: bool,
    t: Palette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .px_2()
        .py(px(2.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(if on { t.accent } else { t.border })
        .text_color(if on { t.text } else { t.muted })
        .hover(|d| d.text_color(t.text))
        .child(tr(label).to_owned())
}

impl Studio {
    pub(crate) fn ink_picker(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.ink_picker {
            return None;
        }
        let ink = self.tools.inks;
        let kinds = Kind::ALL
            .into_iter()
            .enumerate()
            .map(|(i, k)| {
                chip(("ink-kind", i), k.name(), ink.kind == k, t).on_click(cx.listener(
                    move |s, _, _, cx| {
                        s.tools.inks.kind = k;
                        cx.notify();
                    },
                ))
            })
            .collect::<Vec<_>>();
        let mut body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().flex_wrap().gap_1().children(kinds))
            .child(super::optbar::toggle(
                "own-inks",
                mark("each tool keeps its own ink"),
                self.tools.own_inks,
                t,
                cx,
                |t| {
                    let on = !t.own_inks;
                    t.set_own_inks(on);
                },
            ));
        match ink.kind {
            Kind::Shade => {
                body = body
                    .child(self.locked_ramps_view(t, cx))
                    .child(super::optbar::stepper(
                        "ramp-from",
                        mark("from color"),
                        u32::from(ink.ramp.0),
                        t,
                        cx,
                        |t, d| {
                            t.inks.ramp.0 = (i32::from(t.inks.ramp.0) + d).clamp(0, 255) as u8;
                        },
                    ))
                    .child(super::optbar::stepper(
                        "ramp-to",
                        mark("to color"),
                        u32::from(ink.ramp.1),
                        t,
                        cx,
                        |t, d| {
                            t.inks.ramp.1 = (i32::from(t.inks.ramp.1) + d).clamp(0, 255) as u8;
                        },
                    ))
                    .child(
                        div()
                            .id("ramp-from-colors")
                            .text_color(t.muted)
                            .hover(|d| d.text_color(t.text))
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(d) = s.doc() {
                                    s.tools.inks.ramp = ramp_from_colors(d, s.tools.fg, s.tools.bg);
                                }
                                cx.notify();
                            }))
                            .child(tr(mark("from the current to the background color")).to_owned()),
                    )
                    .child(super::optbar::toggle(
                        "shade-lighter",
                        mark("toward the last color"),
                        ink.lighter,
                        t,
                        cx,
                        |t| {
                            t.inks.lighter = !t.inks.lighter;
                        },
                    ));
            }
            Kind::Pattern => {
                let matrices = MATRICES
                    .iter()
                    .enumerate()
                    .map(|(i, &m)| {
                        let name = match m {
                            DitherMode::Bayer2 => "2x2",
                            DitherMode::Bayer3 => "3x3",
                            DitherMode::Bayer4 => "4x4",
                            DitherMode::Bayer5 => "5x5",
                            DitherMode::Bayer8 => "8x8",
                            DitherMode::Cluster4 => mark("dots 4x4"),
                            _ => mark("dots 8x8"),
                        };
                        chip(("matrix", i), name, ink.matrix == m, t).on_click(cx.listener(
                            move |s, _, _, cx| {
                                s.tools.inks.matrix = m;
                                cx.notify();
                            },
                        ))
                    })
                    .collect::<Vec<_>>();
                let cells = pattern_cells(ink.matrix, ink.density);
                let (on, off) = (t.text, t.elevated);
                let grid = canvas(
                    |_: Bounds<Pixels>, _: &mut Window, _: &mut gpui::App| {},
                    move |b: Bounds<Pixels>, (), window: &mut Window, _| {
                        let c = f32::from(b.size.width) / 8.0;
                        for (i, set) in cells.iter().enumerate() {
                            let at = b.origin
                                + gpui::point(px((i % 8) as f32 * c), px((i / 8) as f32 * c));
                            window.paint_quad(gpui::fill(
                                Bounds::new(at, gpui::size(px(c - 1.0), px(c - 1.0))),
                                if *set { on } else { off },
                            ));
                        }
                    },
                )
                .size(px(96.0));
                body = body
                    .child(div().flex().flex_wrap().gap_1().children(matrices))
                    .child(
                        div().flex().gap_3().child(grid).child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(super::optbar::stepper(
                                    "density",
                                    mark("density"),
                                    u32::from(ink.density),
                                    t,
                                    cx,
                                    |t, d| {
                                        t.inks.density = (i32::from(t.inks.density) + d * 16)
                                            .clamp(0, 255)
                                            as u8;
                                    },
                                ))
                                .child(super::optbar::toggle(
                                    "fill-gaps",
                                    mark("background between dots"),
                                    ink.fill_gaps,
                                    t,
                                    cx,
                                    |t| {
                                        t.inks.fill_gaps = !t.inks.fill_gaps;
                                    },
                                )),
                        ),
                    );
            }
            _ => {}
        }
        Some(
            div()
                .id("ink-picker")
                .absolute()
                .top(px(30.0))
                .left(px(160.0))
                .w(px(360.0))
                .p_2()
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .rounded(px(6.0))
                .text_size(theme::size::small())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(xd_art_ui::widgets::title(tr("Ink"), t).mb_2())
                .child(body)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn ramps_come_from_the_nearest_palette_entries() {
        let mut d = Session::blank(2, 2, xd_art_doc::color::ColorMode::Indexed, 1).unwrap();
        d.sprite
            .set_palette(xd_art_doc::palette::Palette::new([
                [0, 0, 0, 255],
                [80, 80, 80, 255],
                [160, 160, 160, 255],
                [250, 250, 250, 255],
            ]))
            .unwrap();
        assert_eq!(
            ramp_from_colors(&d, [90, 85, 80, 255], [255, 255, 255, 255]),
            (1, 3)
        );
        assert_eq!(
            InkSettings {
                kind: Kind::CopyAlpha,
                ..InkSettings::default()
            }
            .ink(&d, 0),
            Ink::CopyAlpha
        );
    }
    use super::*;
    use crate::studio::input::tests::doc;

    #[test]
    fn settings_make_inks() {
        let d = doc();
        let mut s = InkSettings::default();
        assert_eq!(s.ink(&d, 5), Ink::Simple);
        s.kind = Kind::Replace;
        assert_eq!(s.ink(&d, 5), Ink::Replace { from: 5 });
        s.kind = Kind::Pattern;
        s.fill_gaps = true;
        assert_eq!(
            s.ink(&d, 5),
            Ink::Pattern {
                matrix: DitherMode::Bayer4,
                density: 128,
                other: Some(5)
            }
        );
        s.kind = Kind::Shade;
        s.lighter = false;
        assert_eq!(
            s.ink(&d, 5),
            Ink::Shade {
                ramp: (0, 0),
                step: -1
            },
            "an empty palette clamps the range"
        );
    }

    #[test]
    fn pattern_preview_follows_density() {
        let half = pattern_cells(DitherMode::Bayer4, 128)
            .iter()
            .filter(|c| **c)
            .count();
        assert_eq!(half, 32);
        assert_eq!(
            pattern_cells(DitherMode::Bayer8, 0)
                .iter()
                .filter(|c| **c)
                .count(),
            0
        );
    }
}
