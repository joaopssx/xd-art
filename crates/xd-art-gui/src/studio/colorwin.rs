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
use xd_art_core::cielab;
use xd_art_core::harmony::{self, Scheme};
use xd_art_core::ok::{self, Hsl};
use xd_art_core::ramp::{self, Curve, HueMode, Path, Ramp};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::sliders::{self, Axis};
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
    /// Shows or hides the ramps and wheels.
    Ramps,
}

impl Button {
    /// Every button, in the order of the row.
    pub const ALL: [Self; 5] = [
        Self::Foreground,
        Self::Background,
        Self::Palette,
        Self::Eyedropper,
        Self::Ramps,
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
            Self::Ramps => mark("ramps"),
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
    /// Sliders for RGB, HSL, HSV and Oklab instead of the wheel.
    pub sliders: bool,
    /// The CIE LCH wheel instead of the Okhsl one.
    pub lch: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            sliders: false,
            lch: false,
            open: false,
            at: (40, 40),
            size: 180,
            buttons: 0b1_1111,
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

    /// `flags, x, y, size, buttons`: flags bit 0 open, bit 1 sliders, bit 2 LCH; x, y
    /// and size
    /// little endian.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::BYTES] {
        let [x0, x1] = self.at.0.to_le_bytes();
        let [y0, y1] = self.at.1.to_le_bytes();
        let [s0, s1] = self.size.to_le_bytes();
        let flags = u8::from(self.open) | u8::from(self.sliders) << 1 | u8::from(self.lch) << 2;
        [flags, x0, x1, y0, y1, s0, s1, self.buttons]
    }

    /// The window from [`Window::encode`]'s bytes, its size brought into range.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b = b.get(..Self::BYTES)?;
        Some(Self {
            open: b[0] & 1 != 0,
            sliders: b[0] & 2 != 0,
            lch: b[0] & 4 != 0 && b[0] & 2 == 0,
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

/// What a ramp or a wheel is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RampUse {
    /// Added at the end of the palette.
    Add,
    /// Written over the palette's marked range.
    Range,
    /// As the whole palette.
    Replace,
}

/// Writes `colors` over palette entries `a` to `b` (either order), as one undo step:
/// the colors are spread over the range, so a ramp of any length fills it from end to
/// end. Returns how many entries changed.
pub fn fill_range(s: &mut xd_art_doc::sprite::Sprite, a: u8, b: u8, colors: &[[u8; 4]]) -> usize {
    let (lo, hi) = (usize::from(a.min(b)), usize::from(a.max(b)));
    if colors.is_empty() || hi >= s.palette().len() {
        return 0;
    }
    let span = hi - lo;
    s.begin("ramp into range");
    for k in lo..=hi {
        let i = ((k - lo) * (colors.len() - 1) + span / 2)
            .checked_div(span)
            .unwrap_or(0);
        s.set_palette_color(k, colors[i]);
    }
    s.commit();
    span + 1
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
    /// A harmony marker on the wheel, dragged to widen or narrow its scheme.
    Spread,
    /// The LCH wheel.
    LchWheel,
    /// The LCH lightness bar.
    LchLightness,
    /// A bar of the sliders.
    Bar(Axis),
}

/// Every bar of the sliders, in order; a bar's typed value is kept under its place
/// here.
pub fn axes() -> impl Iterator<Item = Axis> {
    sliders::GROUPS
        .into_iter()
        .flat_map(|(_, a)| a.iter().copied())
}

/// A scheme's name in the window, marked for translation.
fn scheme_label(s: Scheme) -> &'static str {
    match s {
        Scheme::Complementary => mark("complementary"),
        Scheme::Analogous => mark("analogous"),
        Scheme::Triad => mark("triad"),
        Scheme::Rectangle => mark("rectangle"),
        Scheme::Square => mark("square"),
        Scheme::SplitComplementary => mark("split complementary"),
        Scheme::Monochromatic => mark("monochromatic"),
    }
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
    /// The color as CIE LCH, for the LCH wheel; its lightness stays where it was put
    /// while the hue and chroma are picked.
    pub lch: cielab::Lch,
    /// The LCH point is a color sRGB cannot show; the window shows the nearest one.
    pub lch_out: bool,
    /// The harmony shown on the wheel, if any.
    pub scheme: Option<Scheme>,
    /// Its spread, a turn, for the schemes that have one.
    pub spread: f32,
    /// The ramps and wheels shown.
    pub ramps: bool,
    /// How ramps and wheels walk the hue circle; harmonies turn on the same wheel.
    pub ramp: Ramp,
    /// How many colors a ramp or a wheel has.
    pub count: usize,
}

/// Fewest and most colors in a ramp or a wheel.
pub const COUNTS: (usize, usize) = (2, 32);

impl State {
    /// The colors of the harmony shown, base first, or none.
    #[must_use]
    pub fn harmony(&self) -> Vec<Pick> {
        let Some(s) = self.scheme else {
            return Vec::new();
        };
        let mode = self.ramp.mode;
        if mode == HueMode::Oklab {
            return harmony::colors(s, self.pick.hsl, self.spread)
                .into_iter()
                .map(|hsl| Pick::new(hsl, self.pick.alpha))
                .collect();
        }
        // On another wheel the harmony turns that wheel's places and keeps HSL's
        // saturation and lightness.
        let [t, sat, l] = ramp::place(mode, self.pick.rgb);
        harmony::colors(s, Hsl { h: t, s: sat, l }, self.spread)
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                if i == 0 {
                    return self.pick;
                }
                let [r, g, b] = ramp::color(mode, c.h, c.s, c.l);
                self.pick.follow([r, g, b, self.pick.alpha])
            })
            .collect()
    }

    /// The count, or its default before one was chosen.
    #[must_use]
    pub fn count(&self) -> usize {
        if self.count == 0 { 8 } else { self.count }
    }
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
            self.okwin.lch = cielab::lch(cielab::from_srgb(cielab::unit([fg[0], fg[1], fg[2]])));
            self.okwin.lch_out = false;
        }
    }

    /// Sets the window's color from an LCH point, remembering it as it was given.
    fn set_lch(&mut self, lch: cielab::Lch, cx: &mut Context<Self>) {
        let (rgb, fits) = wheel::Map::Lch.color(
            (lch.h / 360.0) as f32,
            (lch.c / wheel::MAX_CHROMA) as f32,
            (lch.l / 100.0) as f32,
        );
        self.okwin.lch = lch;
        self.okwin.lch_out = !fits;
        let p = self
            .okwin
            .pick
            .follow([rgb[0], rgb[1], rgb[2], self.okwin.pick.alpha]);
        self.set_pick(p, cx);
    }

    /// Shows the Okhsl wheel, the sliders or the LCH wheel.
    fn set_face(&mut self, sliders: bool, lch: bool, cx: &mut Context<Self>) {
        let w = &mut self.prefs.colorwin;
        w.sliders = sliders;
        w.lch = lch;
        if lch {
            let c = self.okwin.pick.rgb;
            self.okwin.lch = cielab::lch(cielab::from_srgb(cielab::unit(c)));
            self.okwin.lch_out = false;
        }
        self.store(cx);
    }

    /// Sets the window's color.
    pub(crate) fn set_pick(&mut self, p: Pick, cx: &mut Context<Self>) {
        self.okwin.pick = p;
        cx.notify();
    }

    /// Follows a press or drag over `part` at window position `p`.
    pub(crate) fn color_window_at(&mut self, part: Part, p: Point<Pixels>, cx: &mut Context<Self>) {
        let on = if part == Part::Spread {
            Part::Wheel
        } else {
            part
        };
        let Some(b) = self.okwin.places.borrow().get(&on).copied() else {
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
            Part::LchWheel => {
                let (h, s) = wheel::at(x, y);
                let lch = cielab::Lch {
                    h: f64::from(h) * 360.0,
                    c: f64::from(s) * wheel::MAX_CHROMA,
                    ..self.okwin.lch
                };
                self.set_lch(lch, cx);
                return;
            }
            Part::LchLightness => {
                let lch = cielab::Lch {
                    l: f64::from(x.clamp(0.0, 1.0)) * 100.0,
                    ..self.okwin.lch
                };
                self.set_lch(lch, cx);
                return;
            }
            Part::Alpha => pick.with_value(3, x * 255.0),
            Part::Bar(axis) => {
                let c = axis.set(pick.rgba(), x, pick.hsl.h);
                pick.follow(c)
            }
            Part::Spread => {
                if let Some(s) = self.okwin.scheme.filter(|s| s.spreads()) {
                    let mode = self.okwin.ramp.mode;
                    let at = wheel::at(x, y).0;
                    let (base, at) = if mode == HueMode::Oklab {
                        (pick.hsl.h, at)
                    } else {
                        let under = Pick::new(Hsl { h: at, ..pick.hsl }, pick.alpha);
                        (
                            ramp::place(mode, pick.rgb)[0],
                            ramp::place(mode, under.rgb)[0],
                        )
                    };
                    self.okwin.spread = harmony::spread_at(s, base, at);
                }
                cx.notify();
                return;
            }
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
            Button::Ramps => self.okwin.ramps = !self.okwin.ramps,
        }
        cx.notify();
    }

    /// Shows `scheme` on the wheel, or none, starting at its own spread.
    fn show_scheme(&mut self, scheme: Option<Scheme>, cx: &mut Context<Self>) {
        self.okwin.scheme = scheme;
        if let Some(s) = scheme {
            self.okwin.spread = s.default_spread();
        }
        cx.notify();
    }

    /// Makes harmony color `c` the foreground, or the background with `bg`.
    fn apply_harmony(&mut self, c: [u8; 4], bg: bool, cx: &mut Context<Self>) {
        if bg {
            self.tools.bg = c;
        } else {
            self.tools.fg = c;
            self.okwin.seen = Some(c);
        }
        cx.notify();
    }

    /// Adds every color of the harmony shown to the palette, as one undo step.
    fn harmony_to_palette(&mut self, cx: &mut Context<Self>) {
        let colors: Vec<[u8; 3]> = self.okwin.harmony().iter().map(|p| p.rgb).collect();
        let r = match self.docs.get_mut(self.active) {
            Some(doc) => {
                let r = super::genpanel::use_colors(doc, &colors, false);
                doc.refresh();
                r
            }
            None => Err("no sprite is open".into()),
        };
        if let Err(e) = r {
            self.notice = Some(tr(&e).to_owned().into());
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

    /// Sets the window's color from text in any form `colortext` reads.
    pub(crate) fn color_text(&mut self, text: &str, cx: &mut Context<Self>) {
        match xd_art_ui::colortext::parse(text) {
            Ok(c) => {
                let p = self.okwin.pick.follow(c);
                self.set_pick(p, cx);
            }
            Err(e) => {
                self.notice = Some(tr(e).to_owned().into());
                cx.notify();
            }
        }
    }

    /// Sets the window's color from the clipboard's text.
    fn paste_color(&mut self, cx: &mut Context<Self>) {
        match cx.read_from_clipboard().and_then(|i| i.text()) {
            Some(t) => self.color_text(&t, cx),
            None => {
                self.notice = Some(tr("there is no text to paste").to_owned().into());
                cx.notify();
            }
        }
    }

    /// The ramp from the foreground to the background, as the window's settings ask.
    fn current_ramp(&self) -> Vec<[u8; 4]> {
        ramp::ramp(
            self.okwin.ramp,
            self.tools.fg,
            self.tools.bg,
            self.okwin.count(),
        )
    }

    /// The wheel of colors with the window's saturation and lightness.
    fn current_wheel(&self) -> Vec<[u8; 3]> {
        let p = self.okwin.pick;
        let (s, l) = if self.okwin.ramp.mode == HueMode::Oklab {
            (p.hsl.s, p.hsl.l)
        } else {
            let [_, s, l] = ramp::place(self.okwin.ramp.mode, p.rgb);
            (s, l)
        };
        ramp::wheel(self.okwin.ramp.mode, self.okwin.count(), s, l)
    }

    /// Puts `colors` to use: added to the palette, written over the palette's marked
    /// range (stretched or cut to fit), or as the whole palette.
    fn use_ramp(&mut self, colors: &[[u8; 4]], how: RampUse, cx: &mut Context<Self>) {
        let rgb: Vec<[u8; 3]> = colors.iter().map(|c| [c[0], c[1], c[2]]).collect();
        let range = self.tools.ramp;
        let r = match self.docs.get_mut(self.active) {
            None => Err("no sprite is open".into()),
            Some(doc) => {
                let r = match how {
                    RampUse::Add => super::genpanel::use_colors(doc, &rgb, false),
                    RampUse::Replace => super::genpanel::use_colors(doc, &rgb, true),
                    RampUse::Range => match range {
                        Some((a, b)) => {
                            fill_range(&mut doc.sprite, a, b, colors);
                            Ok(())
                        }
                        None => Err("mark a range of the palette first".into()),
                    },
                };
                doc.refresh();
                r
            }
        };
        if let Err(e) = r {
            self.notice = Some(tr(&e).to_owned().into());
        }
        cx.notify();
    }

    /// The ramps and wheels: the hue mode, curve, path and count, the ramp from the
    /// foreground to the background and a whole wheel, each with what can be done
    /// with it.
    fn ramp_view(&self, t: Palette, cx: &mut Context<Self>) -> gpui::Div {
        let r = self.okwin.ramp;
        let chips = div().flex().flex_wrap().gap_1();
        let modes = chips.children(HueMode::ALL.into_iter().enumerate().map(|(i, m)| {
            form::chip(("okwin-hue-mode", i), m.name(), r.mode == m, t).on_click(cx.listener(
                move |s, _, _, cx| {
                    s.okwin.ramp.mode = m;
                    cx.notify();
                },
            ))
        }));
        let set = div().flex().flex_wrap().gap_1();
        let options = set
            .child(
                form::chip(
                    "okwin-curve-linear",
                    tr("even").to_owned(),
                    r.curve == Curve::Linear,
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.okwin.ramp.curve = Curve::Linear;
                    cx.notify();
                })),
            )
            .child(
                form::chip(
                    "okwin-curve-smooth",
                    tr("smooth").to_owned(),
                    r.curve == Curve::Smooth,
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.okwin.ramp.curve = Curve::Smooth;
                    cx.notify();
                })),
            )
            .child(
                form::chip(
                    "okwin-path-short",
                    tr("short way").to_owned(),
                    r.path == Path::Short,
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.okwin.ramp.path = Path::Short;
                    cx.notify();
                })),
            )
            .child(
                form::chip(
                    "okwin-path-long",
                    tr("long way").to_owned(),
                    r.path == Path::Long,
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.okwin.ramp.path = Path::Long;
                    cx.notify();
                })),
            );
        let (minus, value, plus) = form::stepper("okwin-count", self.okwin.count().to_string(), t);
        let step = |by: isize| {
            cx.listener(
                move |s: &mut Studio, _: &gpui::ClickEvent, _, cx: &mut Context<Studio>| {
                    let n = s.okwin.count().saturating_add_signed(by);
                    s.okwin.count = n.clamp(COUNTS.0, COUNTS.1);
                    cx.notify();
                },
            )
        };
        let count = div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().text_color(t.muted).child(tr("colors").to_owned()))
            .child(minus.on_click(step(-1)))
            .child(value)
            .child(plus.on_click(step(1)));
        let strip = |id: &'static str, colors: Vec<[u8; 4]>| {
            div()
                .flex()
                .children(colors.into_iter().enumerate().map(move |(i, c)| {
                    div()
                        .id((id, i))
                        .h(px(16.0))
                        .flex_1()
                        .bg(form::rgba(c))
                        .tooltip(Tooltip::text(xd_art_ui::colortext::hex_of(c), None, t))
                }))
        };
        let ramp_colors = self.current_ramp();
        let wheel_colors: Vec<[u8; 4]> = self
            .current_wheel()
            .into_iter()
            .map(|c| [c[0], c[1], c[2], 255])
            .collect();
        let uses = |id: &'static str, colors: Vec<[u8; 4]>, range: bool| {
            let act = |how: RampUse, colors: Vec<[u8; 4]>| {
                cx.listener(
                    move |s: &mut Studio, _: &gpui::ClickEvent, _, cx: &mut Context<Studio>| {
                        s.use_ramp(&colors, how, cx);
                    },
                )
            };
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(
                    form::button((id, 0usize), tr("add to palette").to_owned(), t)
                        .on_click(act(RampUse::Add, colors.clone())),
                )
                .when(range, |d| {
                    d.child(
                        form::button((id, 1usize), tr("over the marked range").to_owned(), t)
                            .on_click(act(RampUse::Range, colors.clone())),
                    )
                })
                .child(
                    form::button((id, 2usize), tr("as a new palette").to_owned(), t)
                        .on_click(act(RampUse::Replace, colors.clone())),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(form::separator(t))
            .child(div().text_color(t.muted).child(tr("hue wheel").to_owned()))
            .child(modes)
            .child(options)
            .child(count)
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("foreground to background").to_owned()),
            )
            .child(strip("okwin-ramp", ramp_colors.clone()))
            .child(uses("okwin-ramp-use", ramp_colors, true))
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("whole wheel").to_owned()),
            )
            .child(strip("okwin-wheel", wheel_colors.clone()))
            .child(uses("okwin-wheel-use", wheel_colors, false))
    }

    /// The LCH wheel, its lightness bar and its values.
    fn lch_view(&self, side: f32, t: Palette, cx: &mut Context<Self>) -> gpui::Div {
        let lch = self.okwin.lch;
        let device = (side * self.dpr).round().max(1.0) as u32;
        let (img, retired) = self.okwin.textures.borrow_mut().get_for(
            wheel::Map::Lch,
            device,
            (lch.l / 100.0) as f32,
        );
        let ring = if lch.l > 60.0 {
            gpui::black()
        } else {
            gpui::white()
        };
        let mark = wheel::spot(
            (lch.h / 360.0) as f32,
            (lch.c / wheel::MAX_CHROMA).min(1.0) as f32,
        );
        let disc = self
            .pressable_part(Part::LchWheel, cx)
            .size(px(side))
            .child(wheel::wheel(img, retired, mark, ring).size_full());
        let steps = 10;
        let bar = self
            .pressable_part(Part::LchLightness, cx)
            .h(px(12.0))
            .w(px(side))
            .flex()
            .children((0..steps).map(|i| {
                let at = |k: usize| {
                    wheel::Map::Lch
                        .color(
                            (lch.h / 360.0) as f32,
                            (lch.c / wheel::MAX_CHROMA) as f32,
                            k as f32 / steps as f32,
                        )
                        .0
                };
                div().h_full().flex_1().bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgba(at(i), 1.0), 0.0),
                    linear_color_stop(rgba(at(i + 1), 1.0), 1.0),
                ))
            }))
            .child(
                div()
                    .absolute()
                    .left(gpui::relative((lch.l / 100.0) as f32))
                    .top_0()
                    .ml(px(-2.0))
                    .w(px(4.0))
                    .h_full()
                    .rounded(px(1.0))
                    .border_1()
                    .border_color(t.text),
            );
        let values = div()
            .flex()
            .gap_2()
            .font(theme::number_font())
            .text_color(t.text)
            .child(format!("L {:.0}", lch.l))
            .child(format!("C {:.0}", lch.c))
            .child(format!("H {:.0}", lch.h));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(disc)
            .child(bar)
            .child(values)
            .when(self.okwin.lch_out, |d| {
                d.child(
                    div().text_color(t.danger).child(
                        tr("outside sRGB: the nearest color it can show is used").to_owned(),
                    ),
                )
            })
    }

    /// The typed text of bar `i` of [`axes`].
    pub(crate) fn color_axis_typed(&mut self, i: u8, text: &str, cx: &mut Context<Self>) {
        let Some(axis) = axes().nth(usize::from(i)) else {
            return;
        };
        match text.trim().trim_end_matches(['%', '°']).parse::<f32>() {
            Ok(v) if v.is_finite() => {
                let pick = self.okwin.pick;
                let c = axis.set(pick.rgba(), axis.from_shown(v), pick.hsl.h);
                self.set_pick(pick.follow(c), cx);
            }
            _ => self.notice = Some(tr("not a number").to_owned().into()),
        }
    }

    /// The sliders: a labeled group of bars per space, each with its gradient, the
    /// place of the color on it and its value.
    fn slider_view(&self, width: f32, t: Palette, cx: &mut Context<Self>) -> gpui::Div {
        let pick = self.okwin.pick;
        let c = pick.rgba();
        let mut index = 0u8;
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(sliders::GROUPS.into_iter().map(|(name, group)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(div().text_color(t.muted).child(name))
                    .children(group.iter().map(|&axis| {
                        let i = index;
                        index += 1;
                        let f = axis.get(c);
                        let stops = axis.stops(c, 9, pick.hsl.h);
                        let bar = self
                            .pressable_part(Part::Bar(axis), cx)
                            .h(px(10.0))
                            .w(px(width - 70.0))
                            .flex()
                            .children(stops.windows(2).map(|w| {
                                div().h_full().flex_1().bg(linear_gradient(
                                    90.0,
                                    linear_color_stop(rgba([w[0][0], w[0][1], w[0][2]], 1.0), 0.0),
                                    linear_color_stop(rgba([w[1][0], w[1][1], w[1][2]], 1.0), 1.0),
                                ))
                            }))
                            .child(
                                div()
                                    .absolute()
                                    .left(gpui::relative(f))
                                    .top_0()
                                    .ml(px(-2.0))
                                    .w(px(4.0))
                                    .h_full()
                                    .rounded(px(1.0))
                                    .border_1()
                                    .border_color(t.text),
                            );
                        let shown = self.field_view(Target::OkAxis(i), t).unwrap_or_else(|| {
                            let text = axis.shown(f);
                            div()
                                .id(("okwin-axis", usize::from(i)))
                                .w(px(44.0))
                                .px_1()
                                .rounded(px(3.0))
                                .font(theme::number_font())
                                .text_color(t.text)
                                .hover(|d| d.bg(t.elevated))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    s.open_field(Target::OkAxis(i), &text, cx);
                                }))
                                .child(axis.shown(f))
                                .into_any_element()
                        });
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(div().w(px(10.0)).text_color(t.muted).child(axis.label()))
                            .child(bar)
                            .child(shown)
                    }))
            }))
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
                        Part::Wheel | Part::Spread => s.okwin.focus.min(1),
                        Part::Lightness
                        | Part::LchLightness
                        | Part::Bar(Axis::HslLightness | Axis::LabL) => 2,
                        Part::LchWheel => s.okwin.focus.min(1),
                        Part::Alpha | Part::Bar(Axis::Alpha) => 3,
                        Part::Bar(Axis::HslHue | Axis::HsvHue) => 0,
                        Part::Bar(_) => 1,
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
        let harmony = self.okwin.harmony();
        let spreads = self.okwin.scheme.is_some_and(Scheme::spreads);
        // The monochromatic colors share the base's place on the wheel.
        let dots = if self.okwin.scheme == Some(Scheme::Monochromatic) {
            &[][..]
        } else {
            harmony.get(1..).unwrap_or_default()
        };
        let wheel = self
            .pressable_part(Part::Wheel, cx)
            .size(px(side))
            .child(
                wheel::wheel(img, retired, wheel::spot(pick.hsl.h, pick.hsl.s), ring).size_full(),
            )
            .children(dots.iter().enumerate().map(|(i, p)| {
                let (x, y) = wheel::spot(p.hsl.h, p.hsl.s);
                div()
                    .id(("okwin-dot", i))
                    .absolute()
                    .left(gpui::relative(x))
                    .top(gpui::relative(y))
                    .ml(px(-5.0))
                    .mt(px(-5.0))
                    .size(px(10.0))
                    .rounded_full()
                    .border_1()
                    .border_color(ring)
                    .bg(rgba(p.rgb, 1.0))
                    .when(spreads, |d| {
                        d.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                s.drag = Some(Drag::ColorWheel(Part::Spread));
                                s.color_window_at(Part::Spread, e.position, cx);
                            }),
                        )
                    })
            }));
        let schemes = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(
                form::chip(
                    "okwin-scheme-off",
                    tr("no harmony").to_owned(),
                    self.okwin.scheme.is_none(),
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| s.show_scheme(None, cx))),
            )
            .children(Scheme::ALL.into_iter().enumerate().map(|(i, sc)| {
                form::chip(
                    ("okwin-scheme", i),
                    tr(scheme_label(sc)).to_owned(),
                    self.okwin.scheme == Some(sc),
                    t,
                )
                .on_click(cx.listener(move |s, _, _, cx| s.show_scheme(Some(sc), cx)))
            }));
        let swatches = (!harmony.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .children(harmony.iter().enumerate().map(|(i, p)| {
                    let c = p.rgba();
                    div()
                        .id(("okwin-harmony", i))
                        .size(px(18.0))
                        .rounded(px(2.0))
                        .border_1()
                        .border_color(t.border)
                        .bg(form::rgba(c))
                        .tooltip(Tooltip::text(
                            format!(
                                "{} {}",
                                super::picker::hex(p.rgb),
                                tr("click for the foreground, shift and click for the background")
                            ),
                            None,
                            t,
                        ))
                        .on_click(cx.listener(move |s, e: &gpui::ClickEvent, _, cx| {
                            s.apply_harmony(c, e.modifiers().shift, cx);
                        }))
                }))
                .child(
                    form::button("okwin-harmony-all", tr("add all to palette").to_owned(), t)
                        .on_click(cx.listener(|s, _, _, cx| s.harmony_to_palette(cx))),
                )
        });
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
            .child(self.field_view(Target::OkHex, t).unwrap_or_else(|| {
                let text = xd_art_ui::colortext::hex_of(pick.rgba());
                div()
                    .id("okwin-hex")
                    .px_1()
                    .rounded(px(3.0))
                    .font(theme::number_font())
                    .text_color(t.text)
                    .hover(|d| d.bg(t.elevated))
                    .tooltip(Tooltip::text(
                        tr("type or paste a color: hex, rgb() or hsl()"),
                        None,
                        t,
                    ))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.open_field(Target::OkHex, &text, cx);
                    }))
                    .child(xd_art_ui::colortext::hex_of(pick.rgba()))
                    .into_any_element()
            }))
            .child(
                form::button("okwin-paste", tr("paste").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.paste_color(cx))),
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
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            form::chip(
                                "okwin-mode-wheel",
                                tr("wheel").to_owned(),
                                !w.sliders && !w.lch,
                                t,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.set_face(false, false, cx))),
                        )
                        .child(
                            form::chip(
                                "okwin-mode-sliders",
                                tr("sliders").to_owned(),
                                w.sliders,
                                t,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.set_face(true, false, cx))),
                        )
                        .child(
                            form::chip("okwin-mode-lch", tr("LCH").to_owned(), w.lch, t)
                                .on_click(cx.listener(|s, _, _, cx| s.set_face(false, true, cx))),
                        ),
                )
                .when(w.lch, |d| d.child(self.lch_view(side, t, cx)))
                .when(!w.sliders && !w.lch, |d| {
                    d.child(wheel)
                        .child(schemes)
                        .children(swatches)
                        .child(light)
                        .child(alpha)
                        .child(values)
                })
                .when(w.sliders, |d| {
                    d.child(self.slider_view(side.max(220.0), t, cx))
                })
                .child(result)
                .when(self.okwin.ramps, |d| d.child(self.ramp_view(t, cx)))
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
            sliders: false,
            lch: false,
        };
        w.show(Button::Palette, true);
        assert!(w.shows(Button::Palette) && !w.shows(Button::Foreground));
        assert_eq!(Window::decode(&w.encode()), Some(w));
        let mut b = w.encode();
        b[5..7].copy_from_slice(&9000u16.to_le_bytes());
        assert_eq!(Window::decode(&b).unwrap().size, SIZES.1);
        assert_eq!(Window::decode(&b[..5]), None);
        let s = Window {
            sliders: true,
            open: false,
            ..w
        };
        assert_eq!(Window::decode(&s.encode()), Some(s));
        let l = Window {
            lch: true,
            sliders: false,
            ..w
        };
        assert_eq!(Window::decode(&l.encode()), Some(l));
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
    fn the_harmony_shown_follows_the_color_and_keeps_alpha() {
        let mut st = State {
            pick: Pick::new(
                Hsl {
                    h: 0.1,
                    s: 0.8,
                    l: 0.6,
                },
                90,
            ),
            ..State::default()
        };
        assert!(st.harmony().is_empty());
        st.scheme = Some(Scheme::Triad);
        let h = st.harmony();
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].rgb, st.pick.rgb, "the base comes first");
        assert!(h.iter().all(|p| p.alpha == 90));
        assert!((h[1].hsl.h - (0.1 + 1.0 / 3.0)).abs() < 1e-5);
    }

    #[test]
    fn a_ramp_fills_the_marked_range_from_end_to_end() {
        use xd_art_doc::color::ColorMode;
        use xd_art_doc::palette::Palette as Pal;
        let mut s = xd_art_doc::sprite::Sprite::new(4, 4, ColorMode::Indexed).unwrap();
        s.set_palette(Pal::new([[0, 0, 0, 255]; 8])).unwrap();
        let colors = [[10, 0, 0, 255], [20, 0, 0, 255], [30, 0, 0, 255]];
        assert_eq!(fill_range(&mut s, 6, 2, &colors), 5);
        let got: Vec<u8> = (0..8).map(|k| s.palette().get(k)[0]).collect();
        assert_eq!(got, [0, 0, 10, 20, 20, 30, 30, 0]);
        assert_eq!(fill_range(&mut s, 2, 9, &colors), 0, "past the palette");
    }

    #[test]
    fn harmonies_turn_on_the_chosen_wheel() {
        let mut st = State {
            pick: Pick::new(
                Hsl {
                    h: 0.0,
                    s: 0.0,
                    l: 0.0,
                },
                255,
            )
            .follow([255, 0, 0, 255]),
            scheme: Some(Scheme::Complementary),
            ..State::default()
        };
        st.ramp.mode = HueMode::Ryb;
        assert_eq!(st.harmony()[1].rgb, [0, 255, 0], "green across from red");
        st.ramp.mode = HueMode::Rgb;
        assert_eq!(
            st.harmony()[1].rgb,
            [0, 255, 255],
            "cyan on the light wheel"
        );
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
