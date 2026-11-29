//! The color window: an Okhsl wheel floating over the canvas, with bars for lightness
//! and alpha and buttons that put its color to use.
//!
//! The window keeps a color of its own. It loads the foreground whenever that changes
//! somewhere else (a pick from the canvas, a click in the palette), and it changes the
//! foreground, the background or the palette only when one of its buttons is pressed,
//! so trying colors on the wheel never disturbs what is being drawn with.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, MouseButton, Pixels, Point, Rgba, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use xd_art_core::ok::{self, Hsl};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::wheel::{self, Textures};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::field::Target;
use super::panels::Drag;

/// Smallest and largest wheel, in logical pixels.
pub const SIZES: (u16, u16) = (120, 320);

/// What a button of the window does with its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Makes it the foreground color.
    Foreground,
    /// Makes it the background color.
    Background,
    /// Adds it at the end of the palette.
    Palette,
    /// Switches to the color picking tool; what it picks comes back to the window.
    Eyedropper,
}

impl Button {
    /// Every button, in the order of the row.
    pub const ALL: [Self; 4] = [
        Self::Foreground,
        Self::Background,
        Self::Palette,
        Self::Eyedropper,
    ];

    fn bit(self) -> u8 {
        1 << Self::ALL.iter().position(|&b| b == self).unwrap_or(0)
    }

    /// Its text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Foreground => mark("foreground"),
            Self::Background => mark("background"),
            Self::Palette => mark("add to palette"),
            Self::Eyedropper => mark("pick from canvas"),
        }
    }
}

/// Where the window is and how it looks, kept with the preferences.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// Shown or not.
    pub open: bool,
    /// Top left corner, in logical pixels from the canvas' top left.
    pub at: (i16, i16),
    /// The wheel's side in logical pixels, within [`SIZES`].
    pub size: u16,
    /// The buttons shown, one bit per [`Button::ALL`] entry.
    pub buttons: u8,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            open: false,
            at: (40, 40),
            size: 180,
            buttons: 0b1111,
        }
    }
}

impl Window {
    /// Bytes [`Window::encode`] writes.
    pub const BYTES: usize = 8;

    /// Whether `b` is in the row.
    #[must_use]
    pub fn shows(&self, b: Button) -> bool {
        self.buttons & b.bit() != 0
    }

    /// Puts `b` in the row or takes it out.
    pub fn show(&mut self, b: Button, on: bool) {
        if on {
            self.buttons |= b.bit();
        } else {
            self.buttons &= !b.bit();
        }
    }

    /// `open, x, y, size, buttons`: x, y and size little endian.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::BYTES] {
        let [x0, x1] = self.at.0.to_le_bytes();
        let [y0, y1] = self.at.1.to_le_bytes();
        let [s0, s1] = self.size.to_le_bytes();
        [u8::from(self.open), x0, x1, y0, y1, s0, s1, self.buttons]
    }

    /// The window from [`Window::encode`]'s bytes, its size brought into range.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b = b.get(..Self::BYTES)?;
        Some(Self {
            open: b[0] & 1 != 0,
            at: (
                i16::from_le_bytes([b[1], b[2]]),
                i16::from_le_bytes([b[3], b[4]]),
            ),
            size: u16::from_le_bytes([b[5], b[6]]).clamp(SIZES.0, SIZES.1),
            buttons: b[7],
        })
    }
}

/// The window's color in Okhsl, with the bytes it gives, so the hue and saturation of
/// a gray (which has none) survive moving the lightness to the end and back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    /// Hue, saturation, lightness.
    pub hsl: Hsl,
    /// The sRGB color it gives.
    pub rgb: [u8; 3],
    /// Alpha.
    pub alpha: u8,
}

impl Pick {
    /// The color `hsl` with `alpha`.
    #[must_use]
    pub fn new(hsl: Hsl, alpha: u8) -> Self {
        Self {
            hsl,
            rgb: ok::bytes(ok::okhsl_to_srgb(hsl)),
            alpha,
        }
    }

    /// Follows `c`, keeping hue and saturation when they still give it.
    #[must_use]
    pub fn follow(self, c: [u8; 4]) -> Self {
        let rgb = [c[0], c[1], c[2]];
        if rgb == self.rgb {
            return Self {
                alpha: c[3],
                ..self
            };
        }
        Self {
            hsl: ok::okhsl_from_srgb(ok::unit(rgb)),
            rgb,
            alpha: c[3],
        }
    }

    /// The color as RGBA bytes.
    #[must_use]
    pub fn rgba(self) -> [u8; 4] {
        [self.rgb[0], self.rgb[1], self.rgb[2], self.alpha]
    }

    /// Value `i` as shown: hue in degrees, saturation and lightness in percent, alpha
    /// 0 to 255.
    #[must_use]
    pub fn value(self, i: usize) -> u32 {
        match i {
            0 => (self.hsl.h * 360.0).round() as u32 % 360,
            1 => (self.hsl.s * 100.0).round() as u32,
            2 => (self.hsl.l * 100.0).round() as u32,
            _ => u32::from(self.alpha),
        }
    }

    /// The color with value `i` set to `v`, in the units of [`Pick::value`], brought
    /// into range.
    #[must_use]
    pub fn with_value(self, i: usize, v: f32) -> Self {
        let Hsl { h, s, l } = self.hsl;
        match i {
            0 => Self::new(
                Hsl {
                    h: (v / 360.0).rem_euclid(1.0),
                    s,
                    l,
                },
                self.alpha,
            ),
            1 => Self::new(
                Hsl {
                    h,
                    s: (v / 100.0).clamp(0.0, 1.0),
                    l,
                },
                self.alpha,
            ),
            2 => Self::new(
                Hsl {
                    h,
                    s,
                    l: (v / 100.0).clamp(0.0, 1.0),
                },
                self.alpha,
            ),
            _ => Self {
                alpha: v.round().clamp(0.0, 255.0) as u8,
                ..self
            },
        }
    }
}

/// Small and large steps of each value, in its units.
pub const STEPS: [(f32, f32); 4] = [(1.0, 15.0), (1.0, 10.0), (1.0, 10.0), (1.0, 16.0)];

/// What each value goes back to: no hue, no saturation, middle lightness, opaque.
pub const DEFAULTS: [f32; 4] = [0.0, 0.0, 50.0, 255.0];

impl Pick {
    /// The color with value `i` moved `by` steps, small or `large`; the hue goes round.
    #[must_use]
    pub fn step(self, i: usize, by: f32, large: bool) -> Self {
        let (small, big) = STEPS[i.min(3)];
        let v = self.value(i) as f32 + by * if large { big } else { small };
        self.with_value(i, v)
    }
}

impl Default for Pick {
    fn default() -> Self {
        Self::new(
            Hsl {
                h: 0.0,
                s: 0.0,
                l: 0.0,
            },
            255,
        )
    }
}

/// A place in the window that takes presses and drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// The wheel.
    Wheel,
    /// The lightness bar.
    Lightness,
    /// The alpha bar.
    Alpha,
}

/// The window's state that is not a preference.
#[derive(Default)]
pub struct State {
    /// The color.
    pub pick: Pick,
    /// The foreground last seen, to notice when something else changes it.
    pub seen: Option<[u8; 4]>,
    /// The wheel pictures made so far.
    pub textures: RefCell<Textures>,
    /// Where each part was laid out last frame.
    pub places: Rc<RefCell<HashMap<Part, Bounds<Pixels>>>>,
    /// The value the keys change: 0 hue, 1 saturation, 2 lightness, 3 alpha.
    pub focus: usize,
}

fn rgba(c: [u8; 3], a: f32) -> Rgba {
    Rgba {
        r: f32::from(c[0]) / 255.0,
        g: f32::from(c[1]) / 255.0,
        b: f32::from(c[2]) / 255.0,
        a,
    }
}

fn place(places: &Rc<RefCell<HashMap<Part, Bounds<Pixels>>>>, part: Part) -> impl IntoElement {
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
    /// Opens or closes the color window.
    pub(crate) fn toggle_color_window(&mut self, cx: &mut Context<Self>) {
        self.prefs.colorwin.open = !self.prefs.colorwin.open;
        self.okwin.seen = None;
        self.store(cx);
    }

    /// Loads the foreground into the window when something else changed it.
    pub(crate) fn sync_color_window(&mut self) {
        let fg = self.tools.fg;
        if self.prefs.colorwin.open && self.okwin.seen != Some(fg) {
            self.okwin.pick = self.okwin.pick.follow(fg);
            self.okwin.seen = Some(fg);
        }
    }

    /// Sets the window's color.
    pub(crate) fn set_pick(&mut self, p: Pick, cx: &mut Context<Self>) {
        self.okwin.pick = p;
        cx.notify();
    }

    /// Follows a press or drag over `part` at window position `p`.
    pub(crate) fn color_window_at(&mut self, part: Part, p: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(b) = self.okwin.places.borrow().get(&part).copied() else {
            return;
        };
        let x = f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.0);
        let y = f32::from(p.y - b.origin.y) / f32::from(b.size.height).max(1.0);
        let pick = self.okwin.pick;
        let Hsl { l, .. } = pick.hsl;
        let next = match part {
            Part::Wheel => {
                let (h, s) = wheel::at(x, y);
                Pick::new(Hsl { h, s, l }, pick.alpha)
            }
            Part::Lightness => pick.with_value(2, x * 100.0),
            Part::Alpha => pick.with_value(3, x * 255.0),
        };
        self.set_pick(next, cx);
    }

    /// Does what `b` does with the window's color.
    pub(crate) fn color_window_button(&mut self, b: Button, cx: &mut Context<Self>) {
        let c = self.okwin.pick.rgba();
        match b {
            Button::Foreground => {
                self.tools.fg = c;
                self.okwin.seen = Some(c);
            }
            Button::Background => self.tools.bg = c,
            Button::Palette => {
                let r = match self.docs.get_mut(self.active) {
                    Some(doc) => {
                        let r = super::genpanel::use_colors(doc, &[[c[0], c[1], c[2]]], false);
                        doc.refresh();
                        r
                    }
                    None => Err("no sprite is open".into()),
                };
                if let Err(e) = r {
                    self.notice = Some(tr(&e).to_owned().into());
                }
            }
            Button::Eyedropper => self.select_tool(super::tool::Tool::Picker),
        }
        cx.notify();
    }

    /// Moves the chosen value `by` steps.
    pub(crate) fn color_step(&mut self, by: f32, large: bool, cx: &mut Context<Self>) {
        let p = self.okwin.pick.step(self.okwin.focus, by, large);
        self.set_pick(p, cx);
    }

    /// Chooses the value `by` places on, going round.
    pub(crate) fn color_focus_by(&mut self, by: usize, cx: &mut Context<Self>) {
        self.okwin.focus = (self.okwin.focus + by) % 4;
        cx.notify();
    }

    /// Puts the chosen value back to its default.
    pub(crate) fn color_reset(&mut self, cx: &mut Context<Self>) {
        let i = self.okwin.focus;
        let p = self.okwin.pick.with_value(i, DEFAULTS[i]);
        self.set_pick(p, cx);
    }

    /// Starts typing value `i` of the window.
    fn type_color_value(&mut self, i: usize, cx: &mut Context<Self>) {
        self.okwin.focus = i;
        let v = self.okwin.pick.value(i).to_string();
        self.open_field(Target::OkValue(i as u8), &v, cx);
    }

    /// The typed text of value `i`.
    pub(crate) fn color_value_typed(&mut self, i: u8, text: &str, cx: &mut Context<Self>) {
        match text.trim().trim_end_matches(['%', '°']).parse::<f32>() {
            Ok(v) if v.is_finite() => {
                let p = self.okwin.pick.with_value(usize::from(i), v);
                self.set_pick(p, cx);
            }
            _ => self.notice = Some(tr("not a number").to_owned().into()),
        }
    }

    fn pressable_part(&self, part: Part, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .relative()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&s.okwin_keys);
                    s.okwin.focus = match part {
                        Part::Wheel => s.okwin.focus.min(1),
                        Part::Lightness => 2,
                        Part::Alpha => 3,
                    };
                    s.drag = Some(Drag::ColorWheel(part));
                    s.color_window_at(part, e.position, cx);
                }),
            )
            .child(place(&self.okwin.places, part))
    }

    /// The window, when open.
    pub(crate) fn color_window(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let w = self.prefs.colorwin;
        if !w.open {
            return None;
        }
        let pick = self.okwin.pick;
        let side = f32::from(w.size);
        let device = (side * self.dpr).round().max(1.0) as u32;
        let (img, retired) = self.okwin.textures.borrow_mut().get(device, pick.hsl.l);
        let ring = if pick.hsl.l > 0.6 {
            gpui::black()
        } else {
            gpui::white()
        };
        let wheel = self.pressable_part(Part::Wheel, cx).size(px(side)).child(
            wheel::wheel(img, retired, wheel::spot(pick.hsl.h, pick.hsl.s), ring).size_full(),
        );
        let marker = |f: f32| {
            div()
                .absolute()
                .left(gpui::relative(f))
                .top_0()
                .ml(px(-2.0))
                .w(px(4.0))
                .h_full()
                .rounded(px(1.0))
                .border_1()
                .border_color(t.text)
        };
        // A gradient takes two stops, so the lightness bar is a row of short ones.
        let steps = 10;
        let light = self
            .pressable_part(Part::Lightness, cx)
            .h(px(12.0))
            .w(px(side))
            .flex()
            .children((0..steps).map(|i| {
                let at = |k: usize| {
                    ok::bytes(ok::okhsl_to_srgb(Hsl {
                        l: k as f32 / steps as f32,
                        ..pick.hsl
                    }))
                };
                div().h_full().flex_1().bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgba(at(i), 1.0), 0.0),
                    linear_color_stop(rgba(at(i + 1), 1.0), 1.0),
                ))
            }))
            .child(marker(pick.hsl.l));
        let check = t.checker;
        let alpha = self
            .pressable_part(Part::Alpha, cx)
            .h(px(12.0))
            .w(px(side))
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .flex_col()
                    .children((0..2).map(|row| {
                        div()
                            .h(px(6.0))
                            .flex()
                            .children((0..(w.size / 6 + 1)).map(move |i| {
                                let c = check[usize::from((i + row) % 2 == 1)];
                                div().size(px(6.0)).flex_none().bg(c)
                            }))
                    })),
            )
            .child(div().absolute().size_full().bg(linear_gradient(
                90.0,
                linear_color_stop(rgba(pick.rgb, 0.0), 0.0),
                linear_color_stop(rgba(pick.rgb, 1.0), 1.0),
            )))
            .child(marker(f32::from(pick.alpha) / 255.0));
        // Letters, the same in every language here.
        let names = ["H", "S", "L", "A"];
        let values = div().flex().gap_2().font(theme::number_font()).children(
            names.into_iter().enumerate().map(|(i, n)| {
                let shown = self
                    .field_view(Target::OkValue(i as u8), t)
                    .unwrap_or_else(|| {
                        div()
                            .id(("okwin-value", i))
                            .px_1()
                            .rounded(px(3.0))
                            .text_color(t.text)
                            .hover(|d| d.bg(t.elevated))
                            .on_click(cx.listener(move |s, _, _, cx| s.type_color_value(i, cx)))
                            .child(pick.value(i).to_string())
                            .into_any_element()
                    });
                let chosen = self.okwin.focus == i;
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .border_b_1()
                    .border_color(if chosen { t.accent } else { t.panel })
                    .child(div().text_color(t.muted).child(n))
                    .child(shown)
            }),
        );
        let result = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .size(px(22.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(t.border)
                    .bg(form::rgba(pick.rgba())),
            )
            .child(
                div()
                    .font(theme::number_font())
                    .text_color(t.text)
                    .child(super::picker::hex(pick.rgb)),
            );
        let buttons = div().flex().flex_wrap().gap_1().children(
            Button::ALL
                .into_iter()
                .filter(|&b| w.shows(b))
                .enumerate()
                .map(|(i, b)| {
                    form::button(("okwin-button", i), tr(b.label()).to_owned(), t)
                        .on_click(cx.listener(move |s, _, _, cx| s.color_window_button(b, cx)))
                }),
        );
        let (x, y) = w.at;
        Some(
            div()
                .id("color-window")
                .key_context(super::keys::WINDOW_CONTEXT)
                .track_focus(&self.okwin_keys)
                .absolute()
                .top(px(f32::from(y)))
                .left(px(f32::from(x)))
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, window, cx| {
                        window.focus(&s.okwin_keys);
                        cx.stop_propagation();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .id("color-window-grip")
                                .flex_1()
                                .h(px(14.0))
                                .rounded(px(2.0))
                                .text_color(t.muted)
                                .hover(|d| d.bg(t.elevated))
                                .tooltip(Tooltip::text(tr("drag to move the window"), None, t))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let at = s.local(e.position);
                                        let (x, y) = s.prefs.colorwin.at;
                                        let grip = (at.0 - f32::from(x), at.1 - f32::from(y));
                                        s.drag = Some(Drag::ColorWindow(grip));
                                    }),
                                )
                                .child(tr(mark("color")).to_owned()),
                        )
                        .child(
                            div()
                                .id("color-window-close")
                                .px_1()
                                .rounded(px(3.0))
                                .text_color(t.muted)
                                .hover(|d| d.text_color(t.text))
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_color_window(cx)))
                                .child("x"),
                        ),
                )
                .child(wheel)
                .child(light)
                .child(alpha)
                .child(values)
                .child(result)
                .child(buttons)
                .child(
                    div().flex().justify_end().child(
                        div()
                            .id("color-window-size")
                            .size(px(10.0))
                            .rounded(px(2.0))
                            .bg(t.border)
                            .hover(|d| d.bg(t.muted))
                            .tooltip(Tooltip::text(tr("drag to resize the wheel"), None, t))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let from = f32::from(e.position.x);
                                    s.drag =
                                        Some(Drag::ColorWindowSize(from, s.prefs.colorwin.size));
                                }),
                            ),
                    ),
                )
                .into_any_element(),
        )
    }

    /// Follows a drag of the window's grip or its size handle.
    pub(crate) fn color_window_drag(&mut self, d: Drag, p: Point<Pixels>) {
        match d {
            Drag::ColorWindow(grip) => {
                let at = self.local(p);
                let b = self.canvas_bounds.get();
                let view = (f32::from(b.size.width), f32::from(b.size.height));
                self.prefs.colorwin.at = super::toolbar::place(at, grip, view);
            }
            Drag::ColorWindowSize(from, start) => {
                let grown = f32::from(start) + f32::from(p.x) - from;
                self.prefs.colorwin.size =
                    (grown.round() as i32).clamp(i32::from(SIZES.0), i32::from(SIZES.1)) as u16;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_round_trips_and_keeps_its_size_in_range() {
        let mut w = Window {
            open: true,
            at: (-20, 300),
            size: 250,
            buttons: 0,
        };
        w.show(Button::Palette, true);
        assert!(w.shows(Button::Palette) && !w.shows(Button::Foreground));
        assert_eq!(Window::decode(&w.encode()), Some(w));
        let mut b = w.encode();
        b[5..7].copy_from_slice(&9000u16.to_le_bytes());
        assert_eq!(Window::decode(&b).unwrap().size, SIZES.1);
        assert_eq!(Window::decode(&b[..5]), None);
    }

    #[test]
    fn a_gray_keeps_its_hue_while_lightness_moves() {
        let p = Pick::new(
            Hsl {
                h: 0.3,
                s: 0.8,
                l: 0.5,
            },
            255,
        );
        let white = p.with_value(2, 100.0);
        assert_eq!(white.rgb, [255, 255, 255]);
        let back = white.follow(white.rgba()).with_value(2, 50.0);
        assert_eq!(back.rgb, p.rgb, "the hue and saturation came back");
        let other = p.follow([10, 200, 30, 128]);
        assert_eq!((other.rgb, other.alpha), ([10, 200, 30], 128));
    }

    #[test]
    fn steps_go_round_the_hue_and_stop_at_the_ends() {
        let p = Pick::new(
            Hsl {
                h: 0.0,
                s: 0.95,
                l: 0.5,
            },
            250,
        );
        assert_eq!(p.step(0, -1.0, false).value(0), 359);
        assert_eq!(p.step(0, 1.0, true).value(0), 15);
        assert_eq!(p.step(1, 1.0, true).value(1), 100);
        assert_eq!(p.step(3, 1.0, true).alpha, 255);
        assert_eq!(p.step(2, -1.0, true).value(2), 40);
        assert_eq!(p.with_value(2, DEFAULTS[2]).value(2), 50);
    }

    #[test]
    fn values_are_shown_in_their_units_and_brought_into_range() {
        let p = Pick::new(
            Hsl {
                h: 0.5,
                s: 0.25,
                l: 0.75,
            },
            200,
        );
        assert_eq!([0, 1, 2, 3].map(|i| p.value(i)), [180, 25, 75, 200]);
        assert_eq!(p.with_value(0, 450.0).value(0), 90);
        assert_eq!(p.with_value(1, 140.0).value(1), 100);
        assert_eq!(p.with_value(3, -4.0).alpha, 0);
    }
}
