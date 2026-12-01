//! The noise generator dialog: every setting of a noise picture, a small preview that
//! follows the changes, and the size, frames and colors of what will be made.
//!
//! The preview waits 150 ms after the last change, so dragging through values does
//! not start a picture for each one, and is made in the background at a reduced size:
//! the scale is reduced by the same ratio, so it shows the same picture, smaller. The
//! settings live in [`Settings`], plain data with its own tests.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, RenderImage, Task, div, prelude::*, px};
use image::{Frame, RgbaImage};
use serde_json::{Value, json};
use xd_art_core::cancel::Cancel;
use xd_art_gen::noise::field::{Field, Kind, Motion, histogram, mix_linear};
use xd_art_gen::noise::fractal::Compose;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;

/// The preview's longer side, in pixels of the picture.
pub const PREVIEW: u32 = 96;

/// Bars of the histogram under the preview.
pub const BARS: usize = 16;

/// How long the preview waits after a change.
const SETTLE: Duration = Duration::from_millis(150);

/// Still or moving.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// One picture.
    #[default]
    Still,
    /// A loop of frames.
    Animated,
}

/// Where the picture goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// A new sprite of the dialog's size.
    #[default]
    NewSprite,
    /// A new layer of the active sprite, above the active layer.
    NewLayer,
    /// The active layer, inside the selection when there is one.
    ThisLayer,
}

/// Everything the dialog sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The noise.
    pub field: Field,
    /// The frames, when animated.
    pub motion: Motion,
    /// Still or animated.
    pub mode: Mode,
    /// The picture's width and height.
    pub size: (u32, u32),
    /// The colors for the lowest and the highest values.
    pub colors: ([u8; 3], [u8; 3]),
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            field: Field::default(),
            motion: Motion::default(),
            mode: Mode::Still,
            size: (64, 64),
            colors: ([0; 3], [255; 3]),
        }
    }
}

/// One number of the dialog: its label, range and step.
#[derive(Clone, Copy, Debug)]
pub struct Number {
    /// What it is.
    pub label: &'static str,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
    /// One click of minus or plus.
    pub step: f64,
}

const fn num(label: &'static str, min: f64, max: f64, step: f64) -> Number {
    Number {
        label,
        min,
        max,
        step,
    }
}

/// The numbers, in the dialog's order. Their values are [`Settings::get`] and
/// [`Settings::set`] by place here.
pub const NUMBERS: [Number; 20] = [
    num(mark("seed"), 0.0, 4_294_967_295.0, 1.0),
    num(mark("scale"), 1.0, 512.0, 1.0),
    num(mark("radius"), 0.1, 16.0, 0.1),
    num(mark("origin x"), -10_000.0, 10_000.0, 1.0),
    num(mark("origin y"), -10_000.0, 10_000.0, 1.0),
    num(mark("octaves"), 1.0, 16.0, 1.0),
    num(mark("lacunarity"), 1.0, 4.0, 0.1),
    num(mark("persistence"), 0.0, 1.0, 0.05),
    num(mark("levels"), 0.0, 32.0, 1.0),
    num(mark("width"), 1.0, 4096.0, 8.0),
    num(mark("height"), 1.0, 4096.0, 8.0),
    num(mark("frames"), 1.0, 256.0, 1.0),
    num(mark("frames per second"), 1.0, 60.0, 1.0),
    num(mark("speed"), 0.1, 20.0, 0.1),
    num(mark("contrast"), 0.0, 4.0, 0.1),
    num(mark("brightness"), -1.0, 1.0, 0.05),
    num(mark("stretch"), 1.0, 8.0, 0.5),
    num(mark("stretch angle"), 0.0, 180.0, 15.0),
    num(mark("repeat across"), 0.0, 4096.0, 8.0),
    num(mark("repeat down"), 0.0, 4096.0, 8.0),
];

/// The places of the numbers that only matter for an animation.
const MOVING: [usize; 3] = [11, 12, 13];

impl Settings {
    /// Number `i` of [`NUMBERS`].
    #[must_use]
    pub fn get(&self, i: usize) -> f64 {
        let f = &self.field;
        match i {
            0 => f.seed as f64,
            1 => f.scale,
            2 => f.radius,
            3 => f.origin[0],
            4 => f.origin[1],
            5 => f64::from(f.octaves.count),
            6 => f.octaves.lacunarity,
            7 => f.octaves.gain,
            8 => f64::from(f.levels),
            9 => f64::from(self.size.0),
            10 => f64::from(self.size.1),
            11 => f64::from(self.motion.frames),
            12 => self.motion.fps,
            13 => self.motion.speed,
            14 => f.contrast,
            15 => f.brightness,
            16 => f.stretch,
            17 => f.angle,
            18 => f64::from(f.repeat[0]),
            _ => f64::from(f.repeat[1]),
        }
    }

    /// Sets number `i` to `v`, brought into its range (and to a whole number where
    /// it counts something).
    pub fn set(&mut self, i: usize, v: f64) {
        let Some(n) = NUMBERS.get(i) else {
            return;
        };
        let v = if v.is_finite() {
            v.clamp(n.min, n.max)
        } else {
            n.min
        };
        let whole = v.round();
        let f = &mut self.field;
        match i {
            0 => f.seed = whole as u64,
            1 => f.scale = v,
            2 => f.radius = v,
            3 => f.origin[0] = v,
            4 => f.origin[1] = v,
            5 => f.octaves.count = whole as u32,
            6 => f.octaves.lacunarity = v,
            7 => f.octaves.gain = v,
            8 => f.levels = whole as u32,
            9 => self.size.0 = whole as u32,
            10 => self.size.1 = whole as u32,
            11 => self.motion.frames = whole as u32,
            12 => self.motion.fps = v,
            13 => self.motion.speed = v,
            14 => f.contrast = v,
            15 => f.brightness = v,
            16 => f.stretch = v,
            17 => f.angle = v,
            18 => f.repeat[0] = whole as u32,
            _ => f.repeat[1] = whole as u32,
        }
    }

    /// Number `i` as shown.
    #[must_use]
    pub fn shown(&self, i: usize) -> String {
        let v = self.get(i);
        if NUMBERS.get(i).is_some_and(|n| n.step >= 1.0) {
            format!("{}", v.round() as i64)
        } else {
            format!("{v:.2}")
        }
    }

    /// How many frames will be made.
    #[must_use]
    pub fn frame_count(&self) -> u32 {
        match self.mode {
            Mode::Still => 1,
            Mode::Animated => self.motion.frames,
        }
    }

    /// The same picture at a size whose longer side is at most `most`: the scale
    /// shrinks with the size, so the reduced picture shows what the full one does.
    #[must_use]
    pub fn reduced(&self, most: u32) -> (Field, (u32, u32)) {
        let (w, h) = self.size;
        let long = w.max(h).max(1);
        if long <= most {
            return (self.field, self.size);
        }
        let k = f64::from(most) / f64::from(long);
        let size = (
            ((f64::from(w) * k).round() as u32).max(1),
            ((f64::from(h) * k).round() as u32).max(1),
        );
        let field = Field {
            scale: self.field.scale * k,
            ..self.field
        };
        (field, size)
    }

    /// The settings as JSON, for keeping between sessions and in presets.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let f = &self.field;
        json!({
            "seed": f.seed,
            "scale": f.scale,
            "radius": f.radius,
            "origin": f.origin,
            "octaves": f.octaves.count,
            "lacunarity": f.octaves.lacunarity,
            "gain": f.octaves.gain,
            "levels": f.levels,
            "tile": f.tile,
            "animated": self.mode == Mode::Animated,
            "frames": self.motion.frames,
            "fps": self.motion.fps,
            "speed": self.motion.speed,
            "width": self.size.0,
            "height": self.size.1,
            "low": self.colors.0,
            "high": self.colors.1,
            "contrast": f.contrast,
            "brightness": f.brightness,
            "stretch": f.stretch,
            "angle": f.angle,
            "repeat": f.repeat,
            "kind": match f.kind { Kind::Simplex => "simplex", Kind::Perlin => "grid" },
            "compose": f.compose.name(),
            "loop": f.loop_time,
        })
    }

    /// Settings from [`Settings::to_json`]'s JSON; what is missing or wrong keeps the
    /// default, and numbers are brought into range.
    #[must_use]
    pub fn from_json(v: &Value) -> Self {
        let mut s = Self::default();
        let keys = [
            "seed",
            "scale",
            "radius",
            "",
            "",
            "octaves",
            "lacunarity",
            "gain",
            "levels",
            "width",
            "height",
            "frames",
            "fps",
            "speed",
            "contrast",
            "brightness",
            "stretch",
            "angle",
        ];
        for (i, k) in keys.iter().enumerate() {
            if let Some(x) = v.get(k).and_then(Value::as_f64) {
                s.set(i, x);
            }
        }
        if let Some(o) = v.get("origin").and_then(Value::as_array) {
            for (i, x) in o.iter().take(3).enumerate() {
                if let Some(x) = x.as_f64().filter(|x| x.is_finite()) {
                    s.field.origin[i] = x.clamp(-10_000.0, 10_000.0);
                }
            }
        }
        s.field.tile = v.get("tile").and_then(Value::as_bool).unwrap_or(false);
        s.field.loop_time = v.get("loop").and_then(Value::as_bool).unwrap_or(false);
        if let Some(r) = v.get("repeat").and_then(Value::as_array) {
            for (i, x) in r.iter().take(2).enumerate() {
                if let Some(x) = x.as_f64() {
                    s.set(18 + i, x);
                }
            }
        }
        if v.get("kind").and_then(Value::as_str) == Some("grid") {
            s.field.kind = Kind::Perlin;
        }
        let compose = v.get("compose").and_then(Value::as_str);
        s.field.compose = Compose::ALL
            .into_iter()
            .find(|c| Some(c.name()) == compose)
            .unwrap_or_default();
        if v.get("animated").and_then(Value::as_bool) == Some(true) {
            s.mode = Mode::Animated;
        }
        let color = |k: &str| -> Option<[u8; 3]> {
            let a = v.get(k)?.as_array()?;
            let c: Vec<u8> = a
                .iter()
                .filter_map(|x| x.as_u64().and_then(|x| u8::try_from(x).ok()))
                .collect();
            (c.len() == 3).then(|| [c[0], c[1], c[2]])
        };
        s.colors = (
            color("low").unwrap_or(s.colors.0),
            color("high").unwrap_or(s.colors.1),
        );
        s
    }
}

/// A preset: only the look of the noise and its colors. The size, the mode and the
/// frames stay as they are when one is picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    scale: f64,
    octaves: u32,
    lacunarity: f64,
    gain: f64,
    levels: u32,
    tile: bool,
    colors: ([u8; 3], [u8; 3]),
}

/// The presets that come with Studio.
pub const BUILT_IN: [(&str, Look); 4] = [
    (
        mark("clouds"),
        Look {
            scale: 48.0,
            octaves: 5,
            lacunarity: 2.0,
            gain: 0.5,
            levels: 0,
            tile: false,
            colors: ([96, 150, 220], [250, 250, 255]),
        },
    ),
    (
        mark("marble"),
        Look {
            scale: 24.0,
            octaves: 7,
            lacunarity: 2.2,
            gain: 0.65,
            levels: 0,
            tile: false,
            colors: ([70, 64, 60], [236, 232, 224]),
        },
    ),
    (
        mark("terrain"),
        Look {
            scale: 40.0,
            octaves: 6,
            lacunarity: 2.0,
            gain: 0.5,
            levels: 8,
            tile: false,
            colors: ([38, 74, 34], [232, 222, 190]),
        },
    ),
    (
        mark("water"),
        Look {
            scale: 20.0,
            octaves: 3,
            lacunarity: 2.5,
            gain: 0.4,
            levels: 5,
            tile: true,
            colors: ([12, 40, 92], [96, 172, 224]),
        },
    ),
];

impl Settings {
    /// These settings with `look`'s noise and colors.
    #[must_use]
    pub fn with_look(mut self, look: &Look) -> Self {
        let f = &mut self.field;
        f.scale = look.scale;
        f.octaves.count = look.octaves;
        f.octaves.lacunarity = look.lacunarity;
        f.octaves.gain = look.gain;
        f.levels = look.levels;
        f.tile = look.tile;
        self.colors = look.colors;
        self
    }

    /// The look of these settings, as a preset keeps it.
    #[must_use]
    pub fn look(&self) -> Look {
        let f = &self.field;
        Look {
            scale: f.scale,
            octaves: f.octaves.count,
            lacunarity: f.octaves.lacunarity,
            gain: f.octaves.gain,
            levels: f.levels,
            tile: f.tile,
            colors: self.colors,
        }
    }
}

/// The open dialog.
pub struct NoiseDialog {
    /// The settings.
    pub settings: Settings,
    /// The preview shown, with the settings it was made from.
    preview: Option<(Settings, Arc<RenderImage>)>,
    /// Previews to free.
    retired: Vec<Arc<RenderImage>>,
    /// How long the last preview took per pixel, for estimating the real thing.
    per_pixel: Option<Duration>,
    /// How the preview's values spread, in [`BARS`] parts of the range.
    bars: Vec<u32>,
    /// Previews asked for; an older one that arrives late is dropped.
    asked: u64,
    task: Option<Task<()>>,
    /// The presets the user saved.
    pub saved: Vec<(String, Settings)>,
    /// Where the picture goes.
    pub place: Place,
    /// Levels take the palette's colors instead of the two colors.
    pub palette: bool,
    /// The picture being made, which this stops.
    making: Option<(Cancel, Task<()>)>,
}

/// `values` (`0..=1`) painted from `low` to `high`, as BGRA bytes, each cell `cell`
/// pixels square.
fn painted(
    values: &[f32],
    (w, h): (u32, u32),
    (low, high): ([u8; 3], [u8; 3]),
    cell: u32,
) -> RgbaImage {
    let cell = cell.max(1);
    let mut out = RgbaImage::new(w * cell, h * cell);
    for (x, y, p) in out.enumerate_pixels_mut() {
        let v = values[((y / cell) * w + x / cell) as usize];
        let [r, g, b] = mix_linear(low, high, f64::from(v));
        *p = image::Rgba([b, g, r, 255]);
    }
    out
}

impl Studio {
    /// Opens the dialog, with the settings it had last time, or closes it.
    pub(crate) fn toggle_noise_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.noise_dlg.take() {
            if let Some((c, _)) = &d.making {
                c.cancel();
            }
            let mut store = super::noisestore::load();
            store.last = Some(d.settings);
            if let Err(e) = super::noisestore::save(&store) {
                self.notice = Some(e.into());
            }
            cx.notify();
            return;
        }
        let store = super::noisestore::load();
        let mut settings = store.last.unwrap_or_default();
        if settings == Settings::default() {
            let (fg, bg) = (self.tools.fg, self.tools.bg);
            settings.colors = ([bg[0], bg[1], bg[2]], [fg[0], fg[1], fg[2]]);
        }
        self.noise_dlg = Some(NoiseDialog {
            settings,
            preview: None,
            retired: Vec::new(),
            per_pixel: None,
            bars: Vec::new(),
            asked: 0,
            task: None,
            saved: store.presets,
            making: None,
            place: if self.doc().is_some() {
                Place::NewLayer
            } else {
                Place::NewSprite
            },
            palette: false,
        });
        self.preview_noise(cx);
    }

    /// Keeps the current look under `name`, replacing a preset of the same name.
    pub(crate) fn save_noise_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        let Some(d) = self.noise_dlg.as_mut() else {
            return;
        };
        if name.is_empty() {
            return;
        }
        d.saved.retain(|(n, _)| n != name);
        d.saved.push((name.to_owned(), d.settings));
        let mut store = super::noisestore::load();
        store.presets.clone_from(&d.saved);
        if let Err(e) = super::noisestore::save(&store) {
            self.notice = Some(e.into());
        }
        cx.notify();
    }

    /// Forgets the user's preset `i`.
    fn drop_noise_preset(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(d) = self.noise_dlg.as_mut() else {
            return;
        };
        if i < d.saved.len() {
            d.saved.remove(i);
            let mut store = super::noisestore::load();
            store.presets.clone_from(&d.saved);
            if let Err(e) = super::noisestore::save(&store) {
                self.notice = Some(e.into());
            }
        }
        cx.notify();
    }

    /// Makes the picture at the active sprite's size in the background and puts it on a
    /// new layer or the active one, as one undo step.
    fn make_noise_here(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else {
            self.notice = Some(tr("no sprite is open").to_owned().into());
            cx.notify();
            return;
        };
        let size = doc.sprite.size();
        let (layer, frame) = (doc.layer, doc.frame);
        let Some(d) = self.noise_dlg.as_mut() else {
            return;
        };
        let s = d.settings;
        let target = xd_art_gen::noise::sprite::Target {
            layer: if d.place == Place::ThisLayer {
                layer
            } else {
                None
            },
            above: layer,
            frame,
            palette: d.palette,
        };
        if d.place == Place::ThisLayer && layer.is_none() {
            self.notice = Some(tr("no layer is active").to_owned().into());
            cx.notify();
            return;
        }
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let task = cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    match s.mode {
                        Mode::Still => s.field.values(size, &stop).map(|v| vec![v]),
                        Mode::Animated => (0..s.motion.frames.clamp(1, Motion::MOST))
                            .map(|i| {
                                let t = f64::from(i) / f64::from(s.motion.frames.max(1));
                                s.field.values_at(size, Some((t, s.motion.speed)), &stop)
                            })
                            .collect(),
                    }
                })
                .await;
            this.update(cx, |st, cx| {
                if let Some(d) = st.noise_dlg.as_mut() {
                    d.making = None;
                }
                let done = made.and_then(|frames| {
                    let doc = st
                        .docs
                        .get_mut(st.active)
                        .ok_or(xd_art_gen::Error::Invalid("sprite"))?;
                    let l =
                        xd_art_gen::noise::sprite::put(&mut doc.sprite, &frames, s.colors, target)?;
                    if s.mode == Mode::Animated {
                        let last = frame + frames.len() - 1;
                        doc.sprite
                            .set_duration(frame..=last, s.motion.duration_ms().min(65_535) as u16)
                            .ok();
                    }
                    doc.layer = Some(l);
                    doc.refresh();
                    doc.view.invalidate_all(&doc.sprite);
                    Ok(())
                });
                match done {
                    Ok(()) => {}
                    Err(xd_art_gen::Error::Cancelled) => {
                        st.notice = Some(tr("stopped").to_owned().into());
                    }
                    Err(e) => st.notice = Some(e.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        });
        d.making = Some((cancel, task));
        cx.notify();
    }

    /// Makes the picture at its real size in the background, and opens it as a new
    /// sprite when done; a second press stops it.
    fn make_noise(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.noise_dlg.as_mut() else {
            return;
        };
        if let Some((c, _)) = d.making.take() {
            c.cancel();
            cx.notify();
            return;
        }
        let s = d.settings;
        if d.place != Place::NewSprite {
            self.make_noise_here(cx);
            return;
        }
        let cancel = Cancel::new();
        let stop = cancel.clone();
        let task = cx.spawn(async move |this, cx| {
            let made = cx
                .background_executor()
                .spawn(async move {
                    let frames = match s.mode {
                        Mode::Still => vec![s.field.render(s.size, s.colors, &stop)?],
                        Mode::Animated => {
                            s.field.render_frames(s.size, s.colors, &s.motion, &stop)?
                        }
                    };
                    let ms = if s.mode == Mode::Animated {
                        s.motion.duration_ms()
                    } else {
                        100
                    };
                    xd_art_gen::noise::sprite::new_sprite(&frames, ms)
                })
                .await;
            this.update(cx, |st, cx| {
                if let Some(d) = st.noise_dlg.as_mut() {
                    d.making = None;
                }
                match made {
                    Ok(sprite) => {
                        st.untitled += 1;
                        let n = st.untitled;
                        st.add(super::session::Session::new(sprite, n), cx);
                    }
                    Err(xd_art_gen::Error::Cancelled) => {
                        st.notice = Some(tr("stopped").to_owned().into());
                    }
                    Err(e) => st.notice = Some(e.to_string().into()),
                }
                cx.notify();
            })
            .ok();
        });
        d.making = Some((cancel, task));
        cx.notify();
    }

    /// Changes the settings with `f` and asks for a new preview.
    pub(crate) fn tweak_noise(&mut self, f: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        if let Some(d) = self.noise_dlg.as_mut() {
            f(&mut d.settings);
            self.preview_noise(cx);
        }
    }

    /// The typed text of number `i`.
    pub(crate) fn noise_typed(&mut self, i: u8, text: &str, cx: &mut Context<Self>) {
        match text.trim().parse::<f64>() {
            Ok(v) => self.tweak_noise(|s| s.set(usize::from(i), v), cx),
            Err(_) => {
                self.notice = Some(tr("not a number").to_owned().into());
                cx.notify();
            }
        }
    }

    /// Asks for a preview of the current settings, made once they have stayed the
    /// same for [`SETTLE`].
    fn preview_noise(&mut self, cx: &mut Context<Self>) {
        let dpr = self.dpr;
        let Some(d) = self.noise_dlg.as_mut() else {
            return;
        };
        d.asked += 1;
        let n = d.asked;
        let s = d.settings;
        d.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let made = cx
                .background_executor()
                .spawn(async move {
                    let (field, size) = s.reduced(PREVIEW);
                    let started = Instant::now();
                    let time = (s.mode == Mode::Animated).then_some((0.0, s.motion.speed));
                    let values = field.values_at(size, time, &Cancel::new()).ok()?;
                    let took = started.elapsed() / (size.0 * size.1).max(1);
                    // Drawn at whole device pixels so the cells stay sharp.
                    let cell = ((192.0 * dpr) / size.0.max(size.1) as f32).floor().max(1.0) as u32;
                    let img = painted(&values, size, s.colors, cell);
                    let bars = histogram(&values, BARS);
                    Some((
                        Arc::new(RenderImage::new(vec![Frame::new(img)])),
                        took,
                        bars,
                    ))
                })
                .await;
            this.update(cx, |st, cx| {
                if let (Some(d), Some((img, took, bars))) = (st.noise_dlg.as_mut(), made)
                    && d.asked == n
                {
                    if let Some((_, old)) = d.preview.replace((s, img)) {
                        d.retired.push(old);
                    }
                    d.per_pixel = Some(took);
                    d.bars = bars;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// The dialog, when open.
    pub(crate) fn noise_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.noise_dlg.as_ref()?;
        let s = d.settings;
        let animated = s.mode == Mode::Animated;
        let numbers = NUMBERS
            .iter()
            .enumerate()
            .filter(|(i, _)| animated || !MOVING.contains(i));
        let rows =
            numbers.map(|(i, n)| {
                let step = n.step;
                let value = self
                    .field_view(Target::NoiseValue(i as u8), t)
                    .unwrap_or_else(|| {
                        let text = s.shown(i);
                        div()
                            .id(("noise-value", i))
                            .min_w(px(60.0))
                            .px_1()
                            .rounded(px(3.0))
                            .font(theme::number_font())
                            .text_color(t.text)
                            .hover(|d| d.bg(t.elevated))
                            .on_click(cx.listener(move |st, _, _, cx| {
                                st.open_field(Target::NoiseValue(i as u8), &text, cx);
                            }))
                            .child(s.shown(i))
                            .into_any_element()
                    });
                let (minus, _, plus) = form::stepper("noise-step", "", t);
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .w(px(110.0))
                            .text_color(t.muted)
                            .child(tr(n.label).to_owned()),
                    )
                    .child(minus.id(("noise-minus", i)).on_click(cx.listener(
                        move |st, _, _, cx| {
                            st.tweak_noise(|s| s.set(i, s.get(i) - step), cx);
                        },
                    )))
                    .child(value)
                    .child(
                        plus.id(("noise-plus", i))
                            .on_click(cx.listener(move |st, _, _, cx| {
                                st.tweak_noise(|s| s.set(i, s.get(i) + step), cx);
                            })),
                    )
            });
        let chip = |id: &'static str, label: &'static str, on: bool, f: fn(&mut Settings)| {
            form::chip(id, tr(label).to_owned(), on, t)
                .on_click(cx.listener(move |st, _, _, cx| st.tweak_noise(f, cx)))
        };
        let modes = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(chip("noise-still", mark("still"), !animated, |s| {
                s.mode = Mode::Still
            }))
            .child(chip("noise-animated", mark("animated"), animated, |s| {
                s.mode = Mode::Animated;
            }))
            .child(chip("noise-tile", mark("tileable"), s.field.tile, |s| {
                s.field.tile = !s.field.tile;
            }));
        let (fg, bg) = (self.tools.fg, self.tools.bg);
        let colors = div()
            .flex()
            .items_center()
            .gap_1()
            .child(div().text_color(t.muted).child(tr("colors").to_owned()))
            .child(form::swatch(
                "noise-low",
                [s.colors.0[0], s.colors.0[1], s.colors.0[2], 255],
                false,
                t,
            ))
            .child(form::swatch(
                "noise-high",
                [s.colors.1[0], s.colors.1[1], s.colors.1[2], 255],
                false,
                t,
            ))
            .child(
                form::button(
                    "noise-use-colors",
                    tr("background to foreground").to_owned(),
                    t,
                )
                .on_click(cx.listener(move |st, _, _, cx| {
                    st.tweak_noise(
                        |s| s.colors = ([bg[0], bg[1], bg[2]], [fg[0], fg[1], fg[2]]),
                        cx,
                    );
                })),
            )
            .child(
                form::button("noise-swap-colors", tr("swap").to_owned(), t).on_click(cx.listener(
                    |st, _, _, cx| st.tweak_noise(|s| s.colors = (s.colors.1, s.colors.0), cx),
                )),
            );
        let presets = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(div().text_color(t.muted).child(tr("presets").to_owned()))
            .children(BUILT_IN.iter().enumerate().map(|(i, (name, look))| {
                let look = *look;
                form::chip(
                    ("noise-preset", i),
                    tr(name).to_owned(),
                    s.look() == look,
                    t,
                )
                .on_click(cx.listener(move |st, _, _, cx| {
                    st.tweak_noise(|s| *s = s.with_look(&look), cx);
                }))
            }))
            .children(d.saved.iter().enumerate().map(|(i, (name, p))| {
                let look = p.look();
                div()
                    .flex()
                    .child(
                        form::chip(("noise-mine", i), name.clone(), s.look() == look, t).on_click(
                            cx.listener(move |st, _, _, cx| {
                                st.tweak_noise(|s| *s = s.with_look(&look), cx);
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id(("noise-forget", i))
                            .px_1()
                            .text_color(t.muted)
                            .hover(|d| d.text_color(t.text))
                            .on_click(cx.listener(move |st, _, _, cx| st.drop_noise_preset(i, cx)))
                            .child("x"),
                    )
            }))
            .child(self.field_view(Target::NoisePreset, t).unwrap_or_else(|| {
                form::button("noise-save-preset", tr("save as a preset").to_owned(), t)
                    .on_click(
                        cx.listener(|st, _, _, cx| st.open_field(Target::NoisePreset, "", cx)),
                    )
                    .into_any_element()
            }));
        let place = |id: &'static str, label: &'static str, p: Place| {
            form::chip(id, tr(label).to_owned(), d.place == p, t).on_click(cx.listener(
                move |st, _, _, cx| {
                    if let Some(d) = st.noise_dlg.as_mut() {
                        d.place = p;
                    }
                    cx.notify();
                },
            ))
        };
        let has_doc = self.doc().is_some();
        let places = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(div().text_color(t.muted).child(tr("put it on").to_owned()))
            .child(place(
                "noise-new-sprite",
                mark("a new sprite"),
                Place::NewSprite,
            ))
            .when(has_doc, |row| {
                row.child(place(
                    "noise-new-layer",
                    mark("a new layer"),
                    Place::NewLayer,
                ))
                .child(place(
                    "noise-this-layer",
                    mark("this layer"),
                    Place::ThisLayer,
                ))
                .child(
                    form::chip(
                        "noise-palette",
                        tr("palette colors").to_owned(),
                        d.palette,
                        t,
                    )
                    .on_click(cx.listener(|st, _, _, cx| {
                        if let Some(d) = st.noise_dlg.as_mut() {
                            d.palette = !d.palette;
                        }
                        cx.notify();
                    })),
                )
            });
        let picture = d.preview.as_ref().map(|(_, img)| {
            div()
                .size(px(192.0))
                .child(super::anim::picture(img.clone(), d.retired.clone()))
        });
        let stale = d.preview.as_ref().is_none_or(|(p, _)| *p != s);
        let pixels = u64::from(s.size.0) * u64::from(s.size.1) * u64::from(s.frame_count());
        let estimate = d
            .per_pixel
            .map(|p| p * u32::try_from(pixels).unwrap_or(u32::MAX));
        let tallest = d.bars.iter().copied().max().unwrap_or(0).max(1);
        let bars = (!d.bars.is_empty()).then(|| {
            div()
                .h(px(28.0))
                .w(px(192.0))
                .flex()
                .items_end()
                .gap(px(1.0))
                .children(d.bars.iter().map(|&b| {
                    div()
                        .flex_1()
                        .h(gpui::relative(b as f32 / tallest as f32))
                        .bg(t.muted)
                }))
        });
        let kinds = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .child(chip(
                "noise-simplex",
                mark("simplex"),
                s.field.kind == Kind::Simplex,
                |s| {
                    s.field.kind = Kind::Simplex;
                },
            ))
            .child(chip(
                "noise-grid",
                mark("grid"),
                s.field.kind == Kind::Perlin,
                |s| {
                    s.field.kind = Kind::Perlin;
                },
            ))
            .child(chip(
                "noise-sum",
                mark("sum"),
                s.field.compose == Compose::Sum,
                |s| {
                    s.field.compose = Compose::Sum;
                },
            ))
            .child(chip(
                "noise-folded",
                mark("folded"),
                s.field.compose == Compose::Folded,
                |s| {
                    s.field.compose = Compose::Folded;
                },
            ))
            .child(chip(
                "noise-turbulence",
                mark("turbulence"),
                s.field.compose == Compose::Turbulence,
                |s| s.field.compose = Compose::Turbulence,
            ))
            .when(animated && s.field.kind == Kind::Perlin, |row| {
                row.child(chip(
                    "noise-loop",
                    mark("loop in time"),
                    s.field.loop_time,
                    |s| {
                        s.field.loop_time = !s.field.loop_time;
                    },
                ))
            });
        let bent = s.field.scale_used(s.size).map(|[a, b]| {
            fill(
                tr("the grid's scale was rounded to repeat: {0} across, {1} down"),
                &[&format!("{a:.2}"), &format!("{b:.2}")],
            )
        });
        let note = estimate
            .filter(|e| *e >= Duration::from_millis(500))
            .map(|e| {
                fill(
                    tr("about {0} s to make"),
                    &[&format!("{:.1}", e.as_secs_f64())],
                )
            });
        Some(
            div()
                .id("noise-dialog")
                .absolute()
                .top(px(48.0))
                .left(px(12.0))
                .w(px(330.0))
                .max_h(px(640.0))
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
                .child(div().text_color(t.text).child(tr("noise").to_owned()))
                .children(picture)
                .children(stale.then(|| {
                    div()
                        .text_color(t.muted)
                        .child(tr("working on the preview").to_owned())
                }))
                .children(bars)
                .child(modes)
                .child(kinds)
                .children(bent.map(|b| div().text_color(t.muted).child(b)))
                .children(rows)
                .child(colors)
                .child(presets)
                .child(places)
                .children(note.map(|n| div().text_color(t.muted).child(n)))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            form::button(
                                "noise-make",
                                tr(if d.making.is_some() {
                                    mark("stop")
                                } else {
                                    mark("make")
                                })
                                .to_owned(),
                                t,
                            )
                            .on_click(cx.listener(|st, _, _, cx| st.make_noise(cx))),
                        )
                        .child(
                            form::button("noise-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|st, _, _, cx| st.toggle_noise_dialog(cx))),
                        ),
                )
                .children(d.making.is_some().then(|| {
                    div()
                        .text_color(t.muted)
                        .child(tr("making the picture").to_owned())
                }))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_kept_in_range_and_whole_where_they_count() {
        let mut s = Settings::default();
        s.set(5, 40.0);
        assert_eq!(s.field.octaves.count, 16);
        s.set(9, 12.6);
        assert_eq!(s.size.0, 13);
        s.set(7, -3.0);
        assert_eq!(s.field.octaves.gain, 0.0);
        s.set(1, f64::NAN);
        assert_eq!(s.field.scale, 1.0);
        for (i, n) in NUMBERS.iter().enumerate() {
            let v = s.get(i);
            assert!(v >= n.min && v <= n.max, "{}", n.label);
        }
        assert_eq!(s.shown(2), "1.00");
        assert_eq!(s.shown(9), "13");
    }

    #[test]
    fn a_reduced_preview_shows_the_same_picture() {
        let s = Settings {
            size: (384, 192),
            ..Settings::default()
        };
        let (field, size) = s.reduced(96);
        assert_eq!(size, (96, 48));
        let n = xd_art_gen::noise::field::Noises::new(s.field.seed);
        let full = s.field.at(&n, 200.0, 100.0, s.size);
        let small = field.at(&n, 50.0, 25.0, size);
        assert!((full - small).abs() < 1e-9);
        assert_eq!(
            Settings::default().reduced(96).1,
            (64, 64),
            "small enough already"
        );
    }

    #[test]
    fn the_new_settings_round_trip_too() {
        let mut s = Settings::default();
        s.field.kind = Kind::Perlin;
        s.field.compose = Compose::Turbulence;
        s.field.loop_time = true;
        for (i, v) in [
            (14, 1.5),
            (15, -0.25),
            (16, 3.0),
            (17, 45.0),
            (18, 64.0),
            (19, 32.0),
        ] {
            s.set(i, v);
            assert_eq!(s.get(i), v);
        }
        assert_eq!(Settings::from_json(&s.to_json()), s);
    }

    #[test]
    fn settings_round_trip_through_json_and_bad_values_get_defaults() {
        let mut s = Settings {
            mode: Mode::Animated,
            colors: ([1, 2, 3], [250, 240, 230]),
            ..Settings::default()
        };
        s.field.tile = true;
        s.field.origin = [3.0, -4.5, 7.0];
        s.set(0, 123_456.0);
        s.set(13, 4.5);
        assert_eq!(Settings::from_json(&s.to_json()), s);
        let odd = json!({"scale": "big", "octaves": 900, "low": [1, 2], "origin": [1e9]});
        let back = Settings::from_json(&odd);
        assert_eq!(back.field.scale, Settings::default().field.scale);
        assert_eq!(back.field.octaves.count, 16);
        assert_eq!(back.colors.0, Settings::default().colors.0);
        assert_eq!(back.field.origin[0], 10_000.0);
    }

    #[test]
    fn a_preset_changes_the_look_and_keeps_the_size_and_frames() {
        let s = Settings {
            size: (100, 50),
            mode: Mode::Animated,
            ..Settings::default()
        };
        let (_, water) = BUILT_IN[3];
        let w = s.with_look(&water);
        assert_eq!((w.size, w.mode, w.motion), (s.size, s.mode, s.motion));
        assert!(w.field.tile);
        assert_eq!(w.look(), water);
        for (_, look) in BUILT_IN {
            let p = Settings::default().with_look(&look);
            for i in 0..NUMBERS.len() {
                let mut q = p;
                q.set(i, p.get(i));
                assert_eq!(q, p, "a built-in preset is inside every range");
            }
        }
    }

    #[test]
    fn the_preview_is_painted_in_whole_cells() {
        let img = painted(&[0.0, 1.0], (2, 1), ([0, 0, 0], [255, 0, 0]), 3);
        assert_eq!(img.dimensions(), (6, 3));
        assert_eq!(img.get_pixel(0, 0).0, [0, 0, 0, 255]);
        assert_eq!(
            img.get_pixel(5, 2).0,
            [0, 0, 255, 255],
            "red, stored blue first"
        );
    }
}
