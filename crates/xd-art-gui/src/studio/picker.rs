//! The color panel: a saturation and value square for the current hue, bars for red,
//! green, blue, hue, saturation and value, a hex field, and the foreground and
//! background swatches. A click or drag on any of them sets the color being edited.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, Hsla, MouseButton, Pixels, Point, Rgba, canvas, div,
    linear_color_stop, linear_gradient, prelude::*, px,
};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::field::Target;
use super::panels::Drag;

/// The color math is the generators' own, so the picker and the palette generators
/// agree on every color.
pub use xd_art_gen::palettes::{Hsv, to_hsv, to_rgb};

/// `#rrggbb` (the `#` is optional) as a color; three digit forms double each digit.
#[must_use]
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    let digits: Vec<u8> = t
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    match digits.len() {
        3 => Some([digits[0] * 17, digits[1] * 17, digits[2] * 17]),
        6 => Some([
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
        ]),
        _ => None,
    }
}

/// `#rrggbb`.
#[must_use]
pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Colors that go with one of hue `hsv`: the complement, the two neighbours 30
/// degrees away, and the two thirds of the circle away, with its saturation and value.
#[must_use]
pub fn harmonies(hsv: Hsv) -> [(&'static str, [u8; 3]); 5] {
    let (h, s, v) = hsv;
    let at = |d: f32| to_rgb(((h + d).rem_euclid(360.0), s, v));
    [
        (mark("complement"), at(180.0)),
        (mark("analogous"), at(-30.0)),
        (mark("analogous"), at(30.0)),
        (mark("triad"), at(120.0)),
        (mark("triad"), at(240.0)),
    ]
}

/// [`harmonies`] of `rgb` on `wheel`: on the painter's wheel the hue of its red, yellow
/// and blue amounts turns, so red's complement is green.
#[must_use]
pub fn harmonies_on(
    rgb: [u8; 3],
    hsv: Hsv,
    wheel: xd_art_gen::palettes::Wheel,
) -> [(&'static str, [u8; 3]); 5] {
    use xd_art_gen::palettes::{Wheel, from_ryb, to_ryb};
    match wheel {
        Wheel::Rgb => harmonies(hsv),
        Wheel::Ryb => harmonies(to_hsv(to_ryb(rgb))).map(|(n, c)| (n, from_ryb(c))),
    }
}

/// How many recent colors are kept.
pub const RECENT: usize = 12;

/// Puts `c` first in `list`, without repeats and at most [`RECENT`] long.
pub fn remember(list: &mut Vec<[u8; 4]>, c: [u8; 4]) {
    list.retain(|&o| o != c);
    list.insert(0, c);
    list.truncate(RECENT);
}

/// One bar of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    /// Red.
    R,
    /// Green.
    G,
    /// Blue.
    B,
    /// Hue.
    H,
    /// Saturation.
    S,
    /// Value.
    V,
}

impl Channel {
    /// Every bar, top to bottom.
    pub const ALL: [Self; 6] = [Self::R, Self::G, Self::B, Self::H, Self::S, Self::V];

    fn label(self) -> &'static str {
        match self {
            Self::R => "R",
            Self::G => "G",
            Self::B => "B",
            Self::H => "H",
            Self::S => "S",
            Self::V => "V",
        }
    }
}

/// A place in the panel that takes clicks and drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The saturation and value square.
    Square,
    /// A bar.
    Bar(Channel),
}

/// The color being edited, with its HSV form kept so the hue survives grays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edit {
    /// RGB.
    pub rgb: [u8; 3],
    /// HSV.
    pub hsv: Hsv,
}

impl Edit {
    /// Follows `rgb`, keeping the hue and saturation when they still give it.
    #[must_use]
    pub fn follow(self, rgb: [u8; 3]) -> Self {
        if to_rgb(self.hsv) == rgb {
            Self { rgb, ..self }
        } else {
            Self {
                rgb,
                hsv: to_hsv(rgb),
            }
        }
    }

    /// Where the marker sits on a bar, 0 to 1.
    #[must_use]
    pub fn get(self, ch: Channel) -> f32 {
        let (h, s, v) = self.hsv;
        match ch {
            Channel::R => f32::from(self.rgb[0]) / 255.0,
            Channel::G => f32::from(self.rgb[1]) / 255.0,
            Channel::B => f32::from(self.rgb[2]) / 255.0,
            Channel::H => h / 360.0,
            Channel::S => s,
            Channel::V => v,
        }
    }

    /// The color with bar `ch` set to `f` (0 to 1).
    #[must_use]
    pub fn set(self, ch: Channel, f: f32) -> Self {
        let f = f.clamp(0.0, 1.0);
        let byte = (f * 255.0).round() as u8;
        let (h, s, v) = self.hsv;
        let rgb = |c: [u8; 3]| Self {
            rgb: c,
            hsv: to_hsv(c),
        };
        let hsv = |n: Hsv| Self {
            rgb: to_rgb(n),
            hsv: n,
        };
        let [r, g, b] = self.rgb;
        match ch {
            Channel::R => rgb([byte, g, b]),
            Channel::G => rgb([r, byte, b]),
            Channel::B => rgb([r, g, byte]),
            Channel::H => hsv((f * 359.9, s, v)),
            Channel::S => hsv((h, f, v)),
            Channel::V => hsv((h, s, f)),
        }
    }

    /// The square at `(x, y)`, both 0 to 1, `y` growing down: saturation across and
    /// value up.
    #[must_use]
    pub fn square(self, x: f32, y: f32) -> Self {
        let n = (self.hsv.0, x.clamp(0.0, 1.0), 1.0 - y.clamp(0.0, 1.0));
        Self {
            rgb: to_rgb(n),
            hsv: n,
        }
    }

    /// The colors at the two ends of bar `ch`, with this color's other channels.
    #[must_use]
    pub fn ends(self, ch: Channel) -> ([u8; 3], [u8; 3]) {
        (self.set(ch, 0.0).rgb, self.set(ch, 1.0).rgb)
    }
}

fn rgba(c: [u8; 3]) -> Rgba {
    Rgba {
        r: f32::from(c[0]) / 255.0,
        g: f32::from(c[1]) / 255.0,
        b: f32::from(c[2]) / 255.0,
        a: 1.0,
    }
}

/// Where each part was laid out last frame, for turning pointer positions into values.
pub type Places = Rc<RefCell<HashMap<Part, Bounds<Pixels>>>>;

/// An invisible element that records its bounds as `part`.
fn place(places: &Places, part: Part) -> impl IntoElement {
    let places = places.clone();
    canvas(
        move |b, _, _| {
            places.borrow_mut().insert(part, b);
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

impl Studio {
    /// The color the panel edits: foreground, or background when that was picked.
    fn edited(&self) -> [u8; 3] {
        let c = if self.edit_bg {
            self.tools.bg
        } else {
            self.tools.fg
        };
        [c[0], c[1], c[2]]
    }

    fn picker_edit(&self) -> Edit {
        self.picker.follow(self.edited())
    }

    /// Sets the color being edited, keeping its alpha.
    pub(crate) fn set_edited(&mut self, e: Edit, cx: &mut Context<Self>) {
        self.picker = e;
        let c = if self.edit_bg {
            &mut self.tools.bg
        } else {
            &mut self.tools.fg
        };
        c[..3].copy_from_slice(&e.rgb);
        cx.notify();
    }

    /// Follows a press or drag over `part` at window position `p`.
    pub(crate) fn picker_at(&mut self, part: Part, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(b) = self.picker_places.borrow().get(&part).copied() else {
            return;
        };
        let x = f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.0);
        let y = f32::from(p.y - b.origin.y) / f32::from(b.size.height).max(1.0);
        let e = self.picker_edit();
        let e = match part {
            Part::Square => e.square(x, y),
            Part::Bar(ch) => e.set(ch, x),
        };
        self.set_edited(e, cx);
    }

    fn pressable(&self, part: Part, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .relative()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseDownEvent, _, cx| {
                    s.drag = Some(Drag::Picker(part));
                    s.picker_at(part, e.position, cx);
                }),
            )
            .child(place(&self.picker_places, part))
    }

    /// The color panel.
    pub(crate) fn color_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let e = self.picker_edit();
        let hue = to_rgb((e.hsv.0, 1.0, 1.0));
        let marker = |x: f32, y: f32| {
            div()
                .absolute()
                .left(gpui::relative(x))
                .top(gpui::relative(y))
                .ml(px(-5.0))
                .mt(px(-5.0))
                .size(px(10.0))
                .rounded_full()
                .border_2()
                .border_color(gpui::white())
        };
        let square = self
            .pressable(Part::Square, cx)
            .h(px(120.0))
            .w_full()
            .rounded(px(3.0))
            .overflow_hidden()
            .bg(linear_gradient(
                90.0,
                linear_color_stop(gpui::white(), 0.0),
                linear_color_stop(rgba(hue), 1.0),
            ))
            .child(div().absolute().size_full().bg(linear_gradient(
                180.0,
                linear_color_stop(Hsla::transparent_black(), 0.0),
                linear_color_stop(gpui::black(), 1.0),
            )))
            .child(marker(e.hsv.1, 1.0 - e.hsv.2));
        let bars = Channel::ALL.map(|ch| {
            let track = self.pressable(Part::Bar(ch), cx).h(px(10.0)).flex_1();
            let track = if ch == Channel::H {
                // Six hue segments, each a two-color gradient.
                track.flex().children((0..6).map(|i| {
                    let a = to_rgb((i as f32 * 60.0, 1.0, 1.0));
                    let b = to_rgb(((i + 1) as f32 * 60.0, 1.0, 1.0));
                    div().h_full().flex_1().bg(linear_gradient(
                        90.0,
                        linear_color_stop(rgba(a), 0.0),
                        linear_color_stop(rgba(b), 1.0),
                    ))
                }))
            } else {
                let (a, b) = e.ends(ch);
                track.bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgba(a), 0.0),
                    linear_color_stop(rgba(b), 1.0),
                ))
            };
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(div().w(px(10.0)).text_color(t.muted).child(ch.label()))
                .child(track.child(marker(e.get(ch), 0.5)))
                .child(
                    div()
                        .w(px(28.0))
                        .flex()
                        .justify_end()
                        .font(theme::number_font())
                        .text_color(t.muted)
                        .child(match ch {
                            Channel::H => format!("{}", e.hsv.0.round() as u32),
                            Channel::S | Channel::V => {
                                format!("{}", (e.get(ch) * 100.0).round() as u32)
                            }
                            _ => format!("{}", (e.get(ch) * 255.0).round() as u32),
                        }),
                )
        });
        let swatch = |id: &'static str, c: [u8; 4], on: bool, bg: bool| {
            div()
                .id(id)
                .size(px(26.0))
                .rounded(px(3.0))
                .border_2()
                .border_color(if on { t.accent } else { t.border })
                .bg(rgba([c[0], c[1], c[2]]))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.edit_bg = bg;
                    cx.notify();
                }))
        };
        let (fg, bg) = (self.tools.fg, self.tools.bg);
        let indexes = self
            .doc()
            .filter(|d| d.sprite.mode() == xd_art_doc::color::ColorMode::Indexed)
            .map(|d| indexes(d.sprite.palette(), fg, bg));
        let note = (indexes.is_some() || look_alike(fg, bg)).then(|| {
            let at = |i: Option<usize>| i.map_or_else(|| "-".to_owned(), |i| i.to_string());
            div()
                .flex()
                .gap_2()
                .font(theme::number_font())
                .text_color(t.muted)
                .children(indexes.map(|(a, b)| fill(tr("index {0} and {1}"), &[&at(a), &at(b)])))
                .children(look_alike(fg, bg).then(|| {
                    div()
                        .text_color(t.danger)
                        .child(tr(mark("the two colors look the same")).to_owned())
                }))
        });
        let hex_text = hex(e.rgb);
        let hex_field = self.field_view(Target::Hex, t).unwrap_or_else(|| {
            div()
                .id("hex")
                .flex_1()
                .px_1()
                .rounded(px(3.0))
                .font(theme::number_font())
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.open_field(Target::Hex, &hex_text, cx);
                }))
                .child(hex(e.rgb))
                .into_any_element()
        });
        let chip = |id: (&'static str, usize), c: [u8; 3], tip: &'static str| {
            div()
                .id(id)
                .size(px(16.0))
                .rounded(px(2.0))
                .border_1()
                .border_color(t.border)
                .bg(rgba(c))
                .tooltip(Tooltip::text(format!("{} {}", tr(tip), hex(c)), None, t))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.set_edited(
                        Edit {
                            rgb: c,
                            hsv: to_hsv(c),
                        },
                        cx,
                    );
                }))
        };
        let row = |label: &'static str| {
            div().flex().items_center().gap_1().child(
                div()
                    .w(px(64.0))
                    .text_color(t.muted)
                    .child(tr(label).to_owned()),
            )
        };
        let wheel = if self.ryb_wheel {
            xd_art_gen::palettes::Wheel::Ryb
        } else {
            xd_art_gen::palettes::Wheel::Rgb
        };
        let harmony = row(mark("harmony"))
            .children(
                harmonies_on(e.rgb, e.hsv, wheel)
                    .into_iter()
                    .enumerate()
                    .map(|(i, (tip, c))| chip(("harmony", i), c, tip)),
            )
            .child(
                div()
                    .id("ryb-wheel")
                    .ml_1()
                    .px_1()
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(if self.ryb_wheel { t.accent } else { t.border })
                    .text_color(if self.ryb_wheel { t.text } else { t.muted })
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.ryb_wheel = !s.ryb_wheel;
                        cx.notify();
                    }))
                    .child(tr(mark("painter's wheel")).to_owned()),
            );
        let mixes = [
            (mark("tints"), xd_art_gen::palettes::Toward::White, "tint"),
            (mark("shades"), xd_art_gen::palettes::Toward::Black, "shade"),
            (mark("tones"), xd_art_gen::palettes::Toward::Gray, "tone"),
        ]
        .into_iter()
        .map(|(label, toward, id)| {
            row(label).children(
                xd_art_gen::palettes::mixes(e.rgb, toward, 7)
                    .into_iter()
                    .skip(1)
                    .enumerate()
                    .map(move |(i, c)| chip((id, i), c, label)),
            )
        })
        .collect::<Vec<_>>();
        let recent = (!self.recent.is_empty()).then(|| {
            row(mark("recent")).flex_wrap().children(
                self.recent
                    .iter()
                    .enumerate()
                    .map(|(i, c)| chip(("recent", i), [c[0], c[1], c[2]], mark("recent"))),
            )
        });
        div()
            .size_full()
            .p_2()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(theme::size::small())
            .child(square)
            .children(bars)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(swatch("swatch-fg", self.tools.fg, !self.edit_bg, false))
                    .child(swatch("swatch-bg", self.tools.bg, self.edit_bg, true))
                    .child(
                        xd_art_ui::widgets::icon_button("swap-colors", "swap", false, t)
                            .tooltip(Tooltip::text(tr("swap foreground and background"), None, t))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.tools.swap_colors();
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("reset-colors")
                            .px_1()
                            .rounded(px(3.0))
                            .text_color(t.muted)
                            .hover(|d| d.bg(t.elevated).text_color(t.text))
                            .tooltip(Tooltip::text(
                                tr("default foreground and background"),
                                None,
                                t,
                            ))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.reset_colors();
                                cx.notify();
                            }))
                            .child(tr(mark("default")).to_owned()),
                    )
                    .child(hex_field),
            )
            .children(note)
            .child(harmony)
            .children(mixes)
            .children(recent)
            .into_any_element()
    }
}

/// Where the foreground and background colors are in the palette, exactly.
#[must_use]
pub fn indexes(
    p: &xd_art_doc::palette::Palette,
    fg: [u8; 4],
    bg: [u8; 4],
) -> (Option<usize>, Option<usize>) {
    let at = |c: [u8; 4]| p.colors().position(|x| x == c);
    (at(fg), at(bg))
}

/// Whether two colors are so close that one cannot be told from the other: a
/// contrast ratio under 1.1, where 1 is the same color.
#[must_use]
pub fn look_alike(a: [u8; 4], b: [u8; 4]) -> bool {
    xd_art_doc::color::contrast([a[0], a[1], a[2]], [b[0], b[1], b[2]]) < 1.1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_colors_look_alike_and_indexes_are_exact() {
        assert!(look_alike([40, 40, 40, 255], [42, 41, 40, 255]));
        assert!(!look_alike([40, 40, 40, 255], [70, 70, 70, 255]));
        assert!(!look_alike([0, 0, 0, 255], [255, 255, 255, 255]));
        let p = xd_art_doc::palette::Palette::new([[0; 4], [9, 9, 9, 255], [200, 0, 0, 255]]);
        assert_eq!(
            indexes(&p, [200, 0, 0, 255], [9, 9, 9, 255]),
            (Some(2), Some(1))
        );
        assert_eq!(indexes(&p, [201, 0, 0, 255], [0; 4]), (None, Some(0)));
    }

    #[test]
    fn hsv_round_trips_on_primaries_and_grays() {
        for c in [
            [255, 0, 0],
            [0, 255, 0],
            [0, 0, 255],
            [255, 255, 0],
            [12, 200, 99],
            [128, 128, 128],
            [0, 0, 0],
            [255, 255, 255],
        ] {
            assert_eq!(to_rgb(to_hsv(c)), c, "{c:?}");
        }
        assert_eq!(to_hsv([0, 255, 0]).0, 120.0);
        assert_eq!(to_hsv([128, 128, 128]).1, 0.0);
    }

    #[test]
    fn harmonies_turn_the_hue() {
        let h = harmonies(to_hsv([255, 0, 0]));
        assert_eq!(h[0].1, [0, 255, 255]);
        assert_eq!(h[3].1, [0, 255, 0]);
        assert_eq!(h[4].1, [0, 0, 255]);
        // Grays have no hue to turn.
        assert!(
            harmonies(to_hsv([90, 90, 90]))
                .iter()
                .all(|(_, c)| *c == [90, 90, 90])
        );
    }

    #[test]
    fn the_painters_wheel_turns_red_to_green() {
        use xd_art_gen::palettes::Wheel;
        let red = [255, 0, 0];
        assert_eq!(
            harmonies_on(red, to_hsv(red), Wheel::Rgb)[0].1,
            [0, 255, 255]
        );
        let c = harmonies_on(red, to_hsv(red), Wheel::Ryb)[0].1;
        assert!(c[1] > c[0] && c[1] > c[2], "{c:?}");
    }

    #[test]
    fn recent_colors_move_to_the_front() {
        let mut l = Vec::new();
        for i in 0..20u8 {
            remember(&mut l, [i, 0, 0, 255]);
        }
        assert_eq!(l.len(), RECENT);
        assert_eq!(l[0], [19, 0, 0, 255]);
        remember(&mut l, [15, 0, 0, 255]);
        assert_eq!(l[0], [15, 0, 0, 255]);
        assert_eq!(l.len(), RECENT);
    }

    #[test]
    fn hex_reads_and_writes() {
        assert_eq!(parse_hex("#ff8000"), Some([255, 128, 0]));
        assert_eq!(parse_hex("f80"), Some([255, 136, 0]));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("zzzzzz"), None);
        assert_eq!(hex([1, 171, 255]), "#01abff");
    }

    #[test]
    fn bars_change_one_thing() {
        let e = Edit {
            rgb: [10, 20, 30],
            hsv: to_hsv([10, 20, 30]),
        };
        assert_eq!(e.set(Channel::R, 1.0).rgb, [255, 20, 30]);
        assert_eq!(e.set(Channel::B, 0.0).rgb, [10, 20, 0]);
        let red = e
            .set(Channel::H, 0.0)
            .set(Channel::S, 1.0)
            .set(Channel::V, 1.0);
        assert_eq!(red.rgb, [255, 0, 0]);
        assert_eq!(e.ends(Channel::G), ([10, 0, 30], [10, 255, 30]));
    }

    #[test]
    fn the_hue_survives_black() {
        let e = Edit {
            rgb: [0, 255, 0],
            hsv: to_hsv([0, 255, 0]),
        };
        let black = e.square(1.0, 1.0);
        assert_eq!(black.rgb, [0, 0, 0]);
        assert_eq!(black.follow([0, 0, 0]).hsv.0, 120.0);
        // A color set elsewhere replaces the kept form.
        assert_eq!(black.follow([255, 0, 0]).hsv.0, 0.0);
        assert_eq!(black.square(1.0, 0.0).rgb, [0, 255, 0]);
    }
}
