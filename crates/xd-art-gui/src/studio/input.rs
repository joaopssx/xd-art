//! From pointer events to edits.
//!
//! The view converts each pointer event to sprite coordinates and hands it here; this
//! module knows nothing about gpui, so tools are tested without a window. A press
//! starts a session on the model (a stroke, a shape being dragged, a selection), moves
//! feed it, and the release finishes it, which closes its undo step. Every call returns
//! the sprite area it changed, for the canvas to redraw.

use xd_art_doc::color::Rgba;
use xd_art_doc::image::Rect;
use xd_art_paint::brush::Brush;
use xd_art_paint::ink::Ink;
use xd_art_paint::stroke::{Options, Stroke};
use xd_art_paint::symmetry::Symmetry;
use xd_art_paint::tiled::Wrap;

use super::inks::InkSettings;
use super::moving::{Moving, Outline};
use super::multi::{Curve, Poly, Press, outline_commit};
use super::selecting::{Making, apply, op, wand_at};
use super::session::Session;
use super::shapes::{Drag, Kind};
use super::tool::Tool;
use xd_art_core::settings::DitherMode;
use xd_art_doc::selection::Op;
use xd_art_paint::fill::{Area, fill};
use xd_art_paint::gradient::{self, Gradient, Shape as GradientShape};
use xd_art_paint::select;
use xd_art_paint::smudge::Smudge;
use xd_art_paint::spray::Spray;

/// Which button drew. The secondary one draws with the background color.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Button {
    /// Left, usually.
    #[default]
    Primary,
    /// Right, usually.
    Secondary,
}

/// One pointer event in sprite coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    /// Position in sprite pixels, with fractions.
    pub at: (f32, f32),
    /// The button held.
    pub button: Button,
    /// Shift held.
    pub shift: bool,
    /// Alt held.
    pub alt: bool,
    /// Space held: a shape being drawn moves instead of changing size.
    pub space: bool,
    /// How many sprite pixels away still counts as on a point, for picking up corners.
    pub reach: i32,
}

impl Pointer {
    /// The sprite pixel under the pointer.
    pub fn pixel(&self) -> (i32, i32) {
        (self.at.0.floor() as i32, self.at.1.floor() as i32)
    }
}

/// How moved pixels go down, as chosen in the option bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PasteMode {
    /// Clear pixels let what is below show.
    #[default]
    Transparent,
    /// Every pixel replaces what is below.
    Opaque,
    /// The background color lets what is below show too.
    KeyBackground,
}

/// What the second (right) button does with a drawing tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Right {
    /// Draws with the background color.
    #[default]
    Background,
    /// Erases, with the tool's brush.
    Erase,
    /// Picks the color under the pointer into the background color.
    Pick,
}

impl Right {
    /// The next one, for the switch in the option bar.
    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Background => Self::Erase,
            Self::Erase => Self::Pick,
            Self::Pick => Self::Background,
        }
    }

    /// Its name in the option bar.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Background => xd_art_text::mark("right: background color"),
            Self::Erase => xd_art_text::mark("right: erase"),
            Self::Pick => xd_art_text::mark("right: pick"),
        }
    }
}

/// Everything the tools draw with.
#[derive(Clone, Debug, PartialEq)]
pub struct Tools {
    /// The tool in hand.
    pub tool: Tool,
    /// Foreground color.
    pub fg: Rgba,
    /// Background color.
    pub bg: Rgba,
    /// The brush.
    pub brush: Brush,
    /// The ink and its settings.
    pub inks: InkSettings,
    /// Pixel perfect freehand lines.
    pub pixel_perfect: bool,
    /// Mirrors.
    pub symmetry: Symmetry,
    /// Drawing wraps around the edges.
    pub wrap: Wrap,
    /// The eraser works on every visible layer, not only the active one.
    pub erase_all: bool,
    /// The eraser takes away only pixels of the current color.
    pub erase_only: bool,
    /// The move tool brings pixels past an edge back in from the opposite one.
    pub move_wrap: bool,
    /// How moved pixels go down.
    pub paste: PasteMode,
    /// The box selection takes whole cells of this size, 0 for none.
    pub select_cells: u32,
    /// The move tool works on the layer seen under the press.
    pub move_pick: bool,
    /// What the right button does, for tools set apart from the default.
    pub right: std::collections::HashMap<Tool, Right>,
    /// What the right button does in every other tool.
    pub right_default: Right,
    /// How freehand strokes follow the pointer.
    pub steady: xd_art_paint::stabilize::Mode,
    /// Where a colored brush's picture is anchored.
    pub align: xd_art_paint::brush::Align,
    /// How filled polygons that cross themselves are filled.
    pub fill_rule: xd_art_paint::polygon::Rule,
    /// Pencil and eraser strokes get thinner the faster they go, a pressure made from
    /// speed for mouse users. Off unless turned on.
    pub speed_pressure: bool,
    /// Freehand strokes take their color from a ramp as they go (see the ramp brush
    /// dialog); `None` when off.
    pub ramp_brush: Option<xd_art_paint::rampbrush::RampBrush>,
    /// The angles Shift locks lines to, degrees from 0 to 90 (see `line::snap_to`).
    pub line_angles: Vec<f64>,
    /// Which pixels the picker reads.
    pub pick_from: xd_art_paint::pick::Source,
    /// What the picker takes from them.
    pub pick_channel: xd_art_paint::pick::Channel,
    /// The side of the square the picker averages: 1, 3 or 5.
    pub pick_size: u8,
    /// Where the bucket spreads.
    pub fill: Area,
    /// Rectangles and ellipses are filled.
    pub filled: bool,
    /// Rectangle corner radius.
    pub radius: u32,
    /// Gradient shape.
    pub gradient: GradientShape,
    /// Gradient bands.
    pub steps: u32,
    /// Dither between gradient bands.
    pub dither: DitherMode,
    /// The gradient fill dialog is open: a gradient drag places its points instead
    /// of drawing.
    pub keyed: bool,
    /// A palette range to use as the gradient's colors instead of foreground to
    /// background.
    pub ramp: Option<(u8, u8)>,
    /// Spray radius.
    pub spray_radius: u32,
    /// Spray dots per dab.
    pub spray_density: u32,
    /// Fixed spray seed, for repeatable dots.
    pub spray_seed: Option<u64>,
    /// Spray dabs per second while the pointer rests, 0 for none.
    pub spray_speed: u32,
    /// Smudge strength, 0 to 255.
    pub smudge: u8,
    /// What the smudge tool does instead of smudging: blur or jumble.
    pub retouch: Option<xd_art_paint::retouch::Kind>,
    /// What a new selection does without modifier keys.
    pub select_op: Op,
    /// The lasso takes corners by clicks instead of freehand.
    pub lasso_clicks: bool,
    /// Where the magic wand spreads.
    pub wand: Area,
    /// The move tool moves the selection outline, not the pixels.
    pub move_outline: bool,
    /// Where the symmetry axes are, doubled (see `xd_art_paint::symmetry`); `None`
    /// keeps them through the middle of the sprite.
    pub axis: Option<(i32, i32)>,
    /// The brush each brush tool had when it was last left, so every tool keeps its
    /// own size and shape.
    pub kept: std::collections::HashMap<Tool, Brush>,
    /// Each tool keeps its own ink, instead of one ink for all.
    pub own_inks: bool,
    /// The ink each tool had when it was last left, with `own_inks`.
    pub kept_inks: std::collections::HashMap<Tool, InkSettings>,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            tool: Tool::Pencil,
            fg: [0, 0, 0, 255],
            bg: [255, 255, 255, 255],
            brush: Brush::default(),
            inks: InkSettings::default(),
            pixel_perfect: false,
            symmetry: Symmetry::default(),
            wrap: Wrap::Off,
            erase_all: false,
            erase_only: false,
            move_wrap: false,
            paste: PasteMode::Transparent,
            select_cells: 0,
            move_pick: false,
            right: std::collections::HashMap::new(),
            right_default: Right::Background,
            steady: xd_art_paint::stabilize::Mode::Off,
            align: xd_art_paint::brush::Align::Dab,
            fill_rule: xd_art_paint::polygon::Rule::EvenOdd,
            speed_pressure: false,
            ramp_brush: None,
            line_angles: xd_art_paint::line::ANGLES.to_vec(),
            pick_from: xd_art_paint::pick::Source::Seen,
            pick_channel: xd_art_paint::pick::Channel::Both,
            pick_size: 1,
            fill: Area {
                contiguous: true,
                ..Area::default()
            },
            filled: false,
            radius: 0,
            gradient: GradientShape::Linear,
            steps: 4,
            dither: DitherMode::Bayer4,
            keyed: false,
            ramp: None,
            spray_radius: 6,
            spray_density: 12,
            spray_seed: None,
            spray_speed: 20,
            smudge: 160,
            retouch: None,
            select_op: Op::Replace,
            lasso_clicks: false,
            wand: Area {
                contiguous: true,
                ..Area::default()
            },
            move_outline: false,
            axis: None,
            kept: std::collections::HashMap::new(),
            own_inks: false,
            kept_inks: std::collections::HashMap::new(),
        }
    }
}

impl Tools {
    /// Exchanges the foreground and background colors.
    pub fn swap_colors(&mut self) {
        std::mem::swap(&mut self.fg, &mut self.bg);
    }

    /// The paste mode for `doc`, with the background color's value there for the key.
    #[must_use]
    pub fn paste_for(&self, doc: &Session) -> xd_art_paint::transform::Paste {
        use xd_art_paint::transform::Paste;
        match self.paste {
            PasteMode::Transparent => Paste::Transparent,
            PasteMode::Opaque => Paste::Opaque,
            PasteMode::KeyBackground => Paste::Key(doc.sprite.value(self.bg)),
        }
    }

    /// What the right button does in tool `t`.
    #[must_use]
    pub fn right_for(&self, t: Tool) -> Right {
        self.right.get(&t).copied().unwrap_or(self.right_default)
    }

    /// Switches to tool `t`. A tool that draws with the brush keeps its own brush:
    /// leaving it remembers the brush, coming back brings it back.
    pub fn select(&mut self, t: Tool) {
        if t == self.tool {
            return;
        }
        if self.tool.uses_brush() {
            self.kept.insert(self.tool, self.brush.clone());
        }
        if t.uses_brush() {
            self.brush = self.kept.get(&t).cloned().unwrap_or_default();
        }
        if self.own_inks {
            self.kept_inks.insert(self.tool, self.inks);
            self.inks = self.kept_inks.get(&t).copied().unwrap_or_default();
        }
        self.tool = t;
    }

    /// Gives every tool its own ink, or one ink for all again (the one in hand).
    pub fn set_own_inks(&mut self, on: bool) {
        self.own_inks = on;
        self.kept_inks.clear();
    }

    /// Puts the current tool's own options back as they are at first. Colors, inks,
    /// symmetry and the other tools' options stay.
    pub fn reset_tool(&mut self) {
        let d = Self::default();
        self.right.remove(&self.tool);
        if self.tool.uses_brush() {
            self.brush = d.brush.clone();
            self.kept.remove(&self.tool);
        }
        match self.tool {
            Tool::Pencil => {
                self.pixel_perfect = d.pixel_perfect;
                self.steady = d.steady;
            }
            Tool::Eraser => {
                self.steady = d.steady;
                self.erase_all = d.erase_all;
                self.erase_only = d.erase_only;
            }
            Tool::Spray => {
                self.spray_radius = d.spray_radius;
                self.spray_density = d.spray_density;
                self.spray_seed = d.spray_seed;
                self.spray_speed = d.spray_speed;
            }
            Tool::Smudge => {
                self.smudge = d.smudge;
                self.retouch = d.retouch;
            }
            Tool::Picker => {
                self.pick_from = d.pick_from;
                self.pick_channel = d.pick_channel;
                self.pick_size = d.pick_size;
            }
            Tool::Bucket => self.fill = d.fill,
            Tool::Gradient => {
                self.gradient = d.gradient;
                self.steps = d.steps;
                self.dither = d.dither;
            }
            Tool::Rect | Tool::Ellipse | Tool::Polygon => {
                self.filled = d.filled;
                self.radius = d.radius;
                self.fill_rule = d.fill_rule;
            }
            Tool::SelectRect | Tool::SelectEllipse | Tool::Lasso => {
                self.select_op = d.select_op;
                self.lasso_clicks = d.lasso_clicks;
                self.select_cells = d.select_cells;
            }
            Tool::Wand => {
                self.select_op = d.select_op;
                self.wand = d.wand;
            }
            Tool::Move => {
                self.move_outline = d.move_outline;
                self.move_wrap = d.move_wrap;
                self.move_pick = d.move_pick;
                self.paste = d.paste;
            }
            Tool::Line | Tool::Contour | Tool::Curve => {}
        }
    }

    /// Stroke options for drawing on `doc` with `button`.
    pub fn options(&self, doc: &Session, button: Button) -> Options {
        let (fg, bg) = (doc.sprite.value(self.fg), doc.sprite.value(self.bg));
        Options {
            brush: self.brush.clone(),
            color: if button == Button::Primary { fg } else { bg },
            bg,
            ink: if self.tool == Tool::Eraser {
                if self.erase_only {
                    Ink::EraseOnly
                } else {
                    Ink::Erase
                }
            } else {
                self.inks.ink(doc, bg)
            },
            pixel_perfect: self.pixel_perfect,
            symmetry: self.symmetry_for(doc),
            wrap: self.wrap,
            align: self.align,
        }
    }

    /// The symmetry with its axes placed for `doc`.
    pub fn symmetry_for(&self, doc: &Session) -> Symmetry {
        let (w, h) = doc.sprite.size();
        Symmetry {
            mode: self.symmetry.mode,
            axis: self.axis.unwrap_or((w as i32, h as i32)),
        }
    }
}

/// What a press started.
#[derive(Debug, Default)]
pub enum Active {
    /// Nothing.
    #[default]
    Idle,
    /// A freehand stroke.
    Stroke(Box<Stroke>),
    /// A shape being dragged, not drawn yet.
    Shape(Box<Drag>),
    /// A polygon taking corners.
    Poly(Box<Poly>),
    /// A freehand outline being drawn, and how to draw it.
    Outline(Vec<(i32, i32)>, Box<Options>),
    /// A curve taking its ends and controls.
    Curve(Box<Curve>),
    /// A gradient being dragged: start, end.
    Gradient((i32, i32), (i32, i32)),
    /// Spraying.
    Spray(Box<Stroke>, Spray),
    /// Smudging.
    Smudge(Box<Smudge>),
    /// Blurring or jumbling.
    Retouch(Box<xd_art_paint::retouch::Retouch>),
    /// A selection being dragged.
    Select(Making, Op),
    /// A selection polygon taking corners.
    SelectPoly(Box<Poly>, Op),
    /// Pixels being moved, scaled or turned.
    Move(Box<Moving>),
    /// The selection outline being moved.
    MoveOutline(Outline),
}

/// The input state of one canvas.
#[derive(Debug, Default)]
pub struct Input {
    /// What is in progress.
    pub active: Active,
    /// The points of the last gradient drag made for the gradient fill dialog.
    pub placed: Option<((i32, i32), (i32, i32))>,
    /// Where the last stroke ended, for Shift lines.
    pub last: Option<(i32, i32)>,
    /// What went wrong last, to show in the status bar.
    pub error: Option<String>,
    /// The brush's place in a stabilized freehand stroke.
    pub steady: Option<xd_art_paint::stabilize::Stabilizer>,
    /// Pressure from speed in a freehand stroke: the speed so far, when the stroke
    /// began, and the brush it varies.
    pub speed: Option<(
        xd_art_paint::pressure::Speed,
        std::time::Instant,
        xd_art_paint::brush::Brush,
    )>,
    /// The ramp brush in a freehand stroke, and when the stroke began.
    pub follow: Option<(xd_art_paint::rampbrush::Follow, std::time::Instant)>,
}

/// The value palette index `i` draws with in `s`.
fn ramp_value(s: &xd_art_doc::sprite::Sprite, i: u8) -> u32 {
    if s.mode() == xd_art_doc::color::ColorMode::Indexed {
        u32::from(i)
    } else {
        s.value(s.palette().get(usize::from(i)))
    }
}

/// The whole sprite pixel at `p`.
fn floor(p: (f32, f32)) -> (i32, i32) {
    (p.0.floor() as i32, p.1.floor() as i32)
}

impl Input {
    /// A press.
    pub fn down(&mut self, doc: &mut Session, tools: &mut Tools, p: Pointer) -> Rect {
        let reach = p.reach.max(1);
        match &mut self.active {
            Active::Poly(poly) if tools.tool == Tool::Polygon => {
                if poly.press(p.pixel(), reach) == Press::Close {
                    return self.finish(doc);
                }
                return Rect::default();
            }
            Active::SelectPoly(poly, _) if tools.tool == Tool::Lasso => {
                if poly.press(p.pixel(), reach) == Press::Close {
                    return self.finish(doc);
                }
                return Rect::default();
            }
            Active::Curve(c) if tools.tool == Tool::Curve && c.shaping => {
                c.press(p.pixel(), reach);
                if c.moving.is_none() {
                    return self.finish(doc);
                }
                return Rect::default();
            }
            _ => {}
        }
        self.cancel(doc);
        if let Some(r) = self.select_down(doc, tools, p) {
            return r;
        }
        if tools.tool == Tool::Move {
            if tools.move_outline {
                self.active = Active::MoveOutline(Outline::new(p.pixel()));
                return Rect::default();
            }
            // With "pick the layer", the press works on the layer seen under it.
            if tools.move_pick
                && let Some(l) = super::layers::layer_at(&doc.sprite, doc.frame, p.pixel())
            {
                doc.layer = Some(l);
            }
            return match Moving::start(doc, p.pixel(), reach, p.alt) {
                Ok(mut m) => {
                    m.wrap = tools.move_wrap;
                    m.paste = tools.paste_for(doc);
                    let r = m.floating.rect();
                    self.active = Active::Move(Box::new(m));
                    r
                }
                Err(e) => {
                    self.error = Some(e);
                    Rect::default()
                }
            };
        }
        let Some(layer) = doc.layer else {
            self.error = Some("no layer to draw on".into());
            return Rect::default();
        };
        // Alt while drawing picks a color without changing the tool.
        let right = if p.button == Button::Secondary && tools.tool.picks_with_alt() {
            tools.right_for(tools.tool)
        } else {
            Right::Background
        };
        let tool = match tools.tool {
            t if p.alt && t.picks_with_alt() => Tool::Picker,
            _ if right == Right::Pick => Tool::Picker,
            Tool::Pencil if right == Right::Erase => Tool::Eraser,
            t => t,
        };
        if tool == Tool::Picker {
            pick(doc, tools, p);
            return Rect::default();
        }
        let mut opts = tools.options(doc, p.button);
        if right == Right::Erase {
            opts.ink = xd_art_paint::ink::Ink::Erase;
        }
        let shape = match tool {
            Tool::Line => Some(Kind::Line),
            Tool::Rect => Some(Kind::Rect),
            Tool::Ellipse => Some(Kind::Ellipse),
            _ => None,
        };
        if let Some(kind) = shape {
            let mut d = Drag::new(kind, p, tools.filled, tools.radius, opts);
            d.angles.clone_from(&tools.line_angles);
            d.perspective = doc
                .sprite
                .perspective()
                .filter(|p| p.snap && kind == super::shapes::Kind::Line);
            self.active = Active::Shape(Box::new(d));
            return Rect::default();
        }
        match tool {
            Tool::Polygon => {
                let mut poly = Poly::new(tools.filled, opts);
                poly.rule = tools.fill_rule;
                poly.press(p.pixel(), reach);
                self.active = Active::Poly(Box::new(poly));
                return Rect::default();
            }
            Tool::Contour => {
                self.active = Active::Outline(vec![p.pixel()], Box::new(opts));
                return Rect::default();
            }
            Tool::Curve => {
                self.active = Active::Curve(Box::new(Curve::new(p.pixel(), opts)));
                return Rect::default();
            }
            Tool::Gradient => {
                self.active = Active::Gradient(p.pixel(), p.pixel());
                return Rect::default();
            }
            Tool::Spray => {
                let mut spray =
                    Spray::new(tools.spray_radius, tools.spray_density, tools.spray_seed)
                        .with_speed(tools.spray_speed);
                return match Stroke::begin(&mut doc.sprite, layer, doc.frame, &opts, tool.name()) {
                    Ok(mut st) => {
                        st.pixels(&mut doc.sprite, &spray.to(p.pixel()));
                        let r = st.take_dirty();
                        self.active = Active::Spray(Box::new(st), spray);
                        r
                    }
                    Err(e) => {
                        self.error = Some(e.to_string());
                        Rect::default()
                    }
                };
            }
            Tool::Smudge if tools.retouch.is_some() => {
                let kind = tools.retouch.unwrap_or_default();
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(1, |d| d.as_nanos() as u64);
                return match xd_art_paint::retouch::Retouch::begin(
                    &mut doc.sprite,
                    layer,
                    doc.frame,
                    &tools.brush,
                    kind,
                    seed,
                ) {
                    Ok(mut r) => {
                        r.to(&mut doc.sprite, p.pixel());
                        let dirty = r.take_dirty();
                        self.active = Active::Retouch(Box::new(r));
                        dirty
                    }
                    Err(e) => {
                        self.error = Some(e.to_string());
                        Rect::default()
                    }
                };
            }
            Tool::Smudge => {
                return match Smudge::begin(
                    &mut doc.sprite,
                    layer,
                    doc.frame,
                    &tools.brush,
                    tools.smudge,
                ) {
                    Ok(mut sm) => {
                        sm.to(&mut doc.sprite, p.pixel());
                        let r = sm.take_dirty();
                        self.active = Active::Smudge(Box::new(sm));
                        r
                    }
                    Err(e) => {
                        self.error = Some(e.to_string());
                        Rect::default()
                    }
                };
            }
            _ => {}
        }
        if tool == Tool::Bucket {
            return match fill(
                &mut doc.sprite,
                layer,
                doc.frame,
                p.pixel(),
                tools.fill,
                &opts,
            ) {
                Ok(r) => r,
                Err(e) => {
                    self.error = Some(e.to_string());
                    Rect::default()
                }
            };
        }
        if !matches!(tool, Tool::Pencil | Tool::Eraser) {
            return Rect::default();
        }
        let started = if tool == Tool::Eraser && tools.erase_all {
            Stroke::begin_visible(&mut doc.sprite, doc.frame, &opts, tool.name())
        } else {
            Stroke::begin(&mut doc.sprite, layer, doc.frame, &opts, tool.name())
        };
        match started {
            Ok(mut st) => {
                let mut steady = xd_art_paint::stabilize::Stabilizer::new(tools.steady);
                let at = floor(steady.follow(p.at));
                self.steady = Some(steady);
                self.speed = tools.speed_pressure.then(|| {
                    let mut sp = xd_art_paint::pressure::Speed::new(2.0, 0.2);
                    sp.next(at, 0.0);
                    (sp, std::time::Instant::now(), tools.brush.clone())
                });
                self.follow = tools
                    .ramp_brush
                    .clone()
                    .filter(|_| tool != Tool::Eraser)
                    .map(|b| {
                        let mut f = xd_art_paint::rampbrush::Follow::new(b);
                        if let Some(i) = f.next(at, 0.0, None) {
                            st.set_color(ramp_value(&doc.sprite, i));
                        }
                        (f, std::time::Instant::now())
                    });
                match (p.shift, self.last) {
                    (true, Some(from)) => st.line(&mut doc.sprite, from, at),
                    _ => st.to(&mut doc.sprite, at),
                }
                let r = st.take_dirty();
                self.active = Active::Stroke(Box::new(st));
                self.error = None;
                r
            }
            Err(e) => {
                self.error = Some(e.to_string());
                Rect::default()
            }
        }
    }

    /// What the shape being dragged measures, for the status bar.
    #[must_use]
    pub fn line_ends(&self) -> Option<((i32, i32), (i32, i32))> {
        match &self.active {
            Active::Shape(d) => d.line_ends(),
            _ => None,
        }
    }

    /// What the gesture in progress measures, for the status bar.
    pub fn measure(&self) -> Option<String> {
        match &self.active {
            Active::Shape(d) => Some(d.measure()),
            _ => None,
        }
    }

    /// Whether the spray is down.
    #[must_use]
    pub fn spraying(&self) -> bool {
        matches!(self.active, Active::Spray(..))
    }

    /// Sprays where the pointer rests, for `ms` milliseconds of holding.
    pub fn hold(&mut self, doc: &mut Session, ms: u32) -> Rect {
        let Active::Spray(st, spray) = &mut self.active else {
            return Rect::default();
        };
        let dots = spray.hold(ms);
        if dots.is_empty() {
            return Rect::default();
        }
        st.pixels(&mut doc.sprite, &dots);
        st.take_dirty()
    }

    /// A move with the button held.
    pub fn moved(&mut self, doc: &mut Session, _: &mut Tools, p: Pointer) -> Rect {
        match &mut self.active {
            Active::Stroke(st) => {
                let q = match &mut self.steady {
                    Some(s) => s.follow(p.at),
                    None => p.at,
                };
                if let Some((sp, start, brush)) = &mut self.speed {
                    let t = start.elapsed().as_secs_f64() * 1000.0;
                    let pressure = sp.next(floor(q), t);
                    let size = xd_art_paint::pressure::Response::default()
                        .size_at(brush.size, Some(pressure));
                    st.set_brush(&xd_art_paint::brush::Brush {
                        size,
                        ..brush.clone()
                    });
                }
                if let Some((f, start)) = &mut self.follow {
                    let t = start.elapsed().as_secs_f64() * 1000.0;
                    if let Some(i) = f.next(floor(q), t, None) {
                        st.set_color(ramp_value(&doc.sprite, i));
                    }
                }
                st.to(&mut doc.sprite, floor(q));
                st.take_dirty()
            }
            Active::Shape(s) => {
                if p.space {
                    let (x, y) = p.pixel();
                    s.shift(x - s.end.0, y - s.end.1);
                } else {
                    s.update(p);
                }
                Rect::default()
            }
            Active::Poly(poly) => {
                poly.moved(p.pixel());
                Rect::default()
            }
            Active::Outline(path, _) => {
                if path.last() != Some(&p.pixel()) {
                    path.push(p.pixel());
                }
                Rect::default()
            }
            Active::Curve(c) => {
                c.moved(p.pixel());
                Rect::default()
            }
            Active::Gradient(_, end) => {
                *end = p.pixel();
                Rect::default()
            }
            Active::Spray(st, spray) => {
                st.pixels(&mut doc.sprite, &spray.to(p.pixel()));
                st.take_dirty()
            }
            Active::Retouch(r) => {
                r.to(&mut doc.sprite, p.pixel());
                r.take_dirty()
            }
            Active::Smudge(sm) => {
                sm.to(&mut doc.sprite, p.pixel());
                sm.take_dirty()
            }
            Active::Select(m, _) => {
                m.moved(p.pixel());
                Rect::default()
            }
            Active::Move(m) => {
                m.moved(p.pixel());
                Rect::default()
            }
            Active::MoveOutline(o) => {
                o.moved(doc, p.pixel());
                Rect::default()
            }
            Active::SelectPoly(poly, _) => {
                poly.moved(p.pixel());
                Rect::default()
            }
            Active::Idle => Rect::default(),
        }
    }

    /// Starts a selection tool, or `None` when the tool does not select.
    fn select_down(&mut self, doc: &mut Session, tools: &Tools, p: Pointer) -> Option<Rect> {
        let o = op(&p, tools.select_op);
        let at = p.pixel();
        self.active = match tools.tool {
            Tool::SelectRect => Active::Select(Making::Rect(at, at), o),
            Tool::SelectEllipse => Active::Select(Making::Ellipse(at, at), o),
            Tool::Lasso if tools.lasso_clicks => {
                let mut poly = Poly::new(false, tools.options(doc, Button::Primary));
                poly.press(at, p.reach.max(1));
                Active::SelectPoly(Box::new(poly), o)
            }
            Tool::Lasso => Active::Select(Making::Lasso(vec![at]), o),
            Tool::Wand => {
                let layer = doc.layer?;
                return Some(wand_at(doc, layer, tools.wand, at, o));
            }
            _ => return None,
        };
        Some(Rect::default())
    }

    /// The pointer moved with no button held.
    pub fn hover(&mut self, doc: &mut Session, tools: &mut Tools, p: Pointer) -> Rect {
        match &mut self.active {
            Active::Poly(poly) | Active::SelectPoly(poly, _) => {
                poly.moved(p.pixel());
                Rect::default()
            }
            Active::Curve(_) | Active::Idle => Rect::default(), // A press session without a button: the release was missed.
            _ => self.up(doc, tools, p),
        }
    }

    /// Backspace: takes back the last corner of a polygon being placed, dropping it when
    /// none are left. Returns whether there was one to take.
    pub fn back(&mut self) -> bool {
        let left = match &mut self.active {
            Active::Poly(p) | Active::SelectPoly(p, _) => p.back(),
            _ => return false,
        };
        if !left {
            self.active = Active::default();
        }
        true
    }

    /// Enter: draws a polygon or curve in progress.
    pub fn finish(&mut self, doc: &mut Session) -> Rect {
        let done = match std::mem::take(&mut self.active) {
            Active::Poly(poly) if poly.corners.len() >= 2 => poly.commit(doc, "polygon"),
            Active::SelectPoly(poly, o) => {
                let m = select::polygon(&doc.sprite, &poly.corners);
                Ok(apply(doc, &m, o))
            }
            Active::Curve(c) => c.commit(doc),
            other => {
                self.active = other;
                return Rect::default();
            }
        };
        done.unwrap_or_else(|e| {
            self.error = Some(e);
            Rect::default()
        })
    }

    /// The release: finishes what the press started as one undo step.
    pub fn up(&mut self, doc: &mut Session, tools: &mut Tools, p: Pointer) -> Rect {
        match std::mem::take(&mut self.active) {
            Active::Stroke(mut st) => {
                // A smoothed stroke catches up to where the pointer was let go.
                if let Some(mut s) = self.steady.take() {
                    for q in s.finish(p.at) {
                        st.to(&mut doc.sprite, floor(q));
                    }
                }
                self.last = st.last();
                st.end(&mut doc.sprite)
            }
            Active::Shape(s) => match s.commit(doc, s.kind.label()) {
                Ok(r) => r,
                Err(e) => {
                    self.error = Some(e);
                    Rect::default()
                }
            },
            Active::Outline(path, opts) => outline_commit(doc, &opts, &path).unwrap_or_else(|e| {
                self.error = Some(e);
                Rect::default()
            }),
            Active::Poly(mut poly) => {
                poly.moving = None;
                self.active = Active::Poly(poly);
                Rect::default()
            }
            Active::Curve(mut c) => {
                c.released();
                self.active = Active::Curve(c);
                Rect::default()
            }
            Active::Gradient(start, end) if tools.keyed => {
                self.placed = Some((start, end));
                Rect::default()
            }
            Active::Gradient(start, end) => self.gradient(doc, tools, start, end),
            Active::Select(m, o) => {
                let mask = match m {
                    Making::Rect(a, b) if tools.select_cells > 0 => {
                        let n = tools.select_cells;
                        xd_art_paint::select::cells(&doc.sprite, a, b, (n, n))
                    }
                    m => m.mask(doc),
                };
                apply(doc, &mask, o)
            }
            Active::Move(m) => m.finish(doc).unwrap_or_else(|e| {
                self.error = Some(e);
                Rect::default()
            }),
            Active::MoveOutline(_) => Rect::default(),
            Active::SelectPoly(mut poly, o) => {
                poly.moving = None;
                self.active = Active::SelectPoly(poly, o);
                Rect::default()
            }
            Active::Spray(st, _) => st.end(&mut doc.sprite),
            Active::Smudge(sm) => sm.end(&mut doc.sprite),
            Active::Retouch(r) => r.end(&mut doc.sprite),
            Active::Idle => Rect::default(),
        }
    }

    fn gradient(
        &mut self,
        doc: &mut Session,
        tools: &Tools,
        start: (i32, i32),
        end: (i32, i32),
    ) -> Rect {
        let Some(layer) = doc.layer else {
            return Rect::default();
        };
        let colors: Vec<u32> = match tools.ramp {
            Some((a, b)) => {
                let (lo, hi) = (a.min(b), a.max(b));
                let ids: Vec<u32> = (lo..=hi).map(u32::from).collect();
                if a <= b {
                    ids
                } else {
                    ids.into_iter().rev().collect()
                }
            }
            None => vec![doc.sprite.value(tools.fg), doc.sprite.value(tools.bg)],
        };
        let steps = if tools.ramp.is_some() {
            colors.len() as u32
        } else {
            tools.steps
        };
        let g = Gradient {
            shape: tools.gradient,
            start,
            end,
            colors,
            steps,
            dither: tools.dither,
        };
        let opts = tools.options(doc, Button::Primary);
        gradient::draw(&mut doc.sprite, layer, doc.frame, &g, &opts).unwrap_or_else(|e| {
            self.error = Some(e.to_string());
            Rect::default()
        })
    }

    /// The points of a gradient drag in progress.
    #[must_use]
    pub fn gradient_points(&self) -> Option<((i32, i32), (i32, i32))> {
        match self.active {
            Active::Gradient(a, b) => Some((a, b)),
            _ => None,
        }
    }

    /// The pixels to show over the canvas for what is in progress.
    pub fn preview(&self) -> Vec<(i32, i32)> {
        match &self.active {
            Active::Shape(s) => s.preview(),
            Active::Poly(p) => p.preview(),
            Active::Curve(c) => c.preview(),
            Active::Outline(path, _) => xd_art_paint::polygon::polygon(path, false),
            Active::Gradient(a, b) => xd_art_paint::line::line(*a, *b),
            Active::Select(m, _) => m.preview(),
            Active::SelectPoly(p, _) => p.preview(),
            _ => Vec::new(),
        }
    }

    /// Throws away what is in progress (Escape, losing focus).
    pub fn cancel(&mut self, doc: &mut Session) {
        match std::mem::take(&mut self.active) {
            Active::Stroke(st) | Active::Spray(st, _) => st.cancel(&mut doc.sprite),
            Active::Smudge(sm) => sm.cancel(&mut doc.sprite),
            Active::Retouch(r) => r.cancel(&mut doc.sprite),
            Active::Move(m) => m.cancel(doc),
            _ => {}
        }
    }

    /// Lifted pixels with their colors, for the overlay.
    pub fn floating(&self, doc: &Session) -> Vec<(i32, i32, i32, Rgba)> {
        match &self.active {
            Active::Move(m) => m.preview(doc),
            _ => Vec::new(),
        }
    }

    /// Whether a press is in progress.
    pub fn busy(&self) -> bool {
        !matches!(self.active, Active::Idle)
    }
}

/// The picker: the color under `p`, read and averaged as the picker's options say,
/// goes to the foreground (primary button) or the background color.
fn pick(doc: &Session, tools: &mut Tools, p: Pointer) {
    use xd_art_paint::pick::{sample, take};
    let Some(c) = sample(
        &doc.sprite,
        doc.layer,
        doc.frame,
        p.pixel(),
        tools.pick_from,
        tools.pick_size,
    ) else {
        return;
    };
    let to = match p.button {
        Button::Primary => &mut tools.fg,
        Button::Secondary => &mut tools.bg,
    };
    *to = take(tools.pick_channel, c, *to);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    /// A blank 16x16 RGBA document.
    pub fn doc() -> Session {
        Session::blank(16, 16, ColorMode::Rgba, 1).unwrap()
    }

    pub fn at(x: f32, y: f32) -> Pointer {
        Pointer {
            at: (x, y),
            ..Pointer::default()
        }
    }

    #[test]
    fn each_brush_tool_keeps_its_brush_and_resets_alone() {
        let mut t = Tools::default();
        t.brush.size = 1;
        t.select(Tool::Eraser);
        assert_eq!(
            t.brush.size, 1,
            "a tool not used yet starts from the default"
        );
        t.brush.size = 8;
        t.select(Tool::Bucket);
        t.select(Tool::Pencil);
        assert_eq!(t.brush.size, 1);
        t.select(Tool::Eraser);
        assert_eq!(t.brush.size, 8);
        // Resetting the eraser leaves the pencil's brush and other tools alone.
        t.erase_only = true;
        t.spray_radius = 20;
        t.reset_tool();
        assert_eq!((t.brush.size, t.erase_only), (1, false));
        assert_eq!(t.spray_radius, 20);
        t.select(Tool::Pencil);
        assert_eq!(t.brush.size, 1);
    }

    #[test]
    fn a_rope_keeps_small_wobbles_off_the_canvas() {
        use xd_art_paint::stabilize::Mode;
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            steady: Mode::Rope(3),
            ..Tools::default()
        };
        i.down(&mut d, &mut t, at(8.5, 8.5));
        for p in [(9.5, 9.5), (7.5, 9.5), (10.0, 8.0)] {
            i.moved(&mut d, &mut t, at(p.0, p.1));
        }
        i.up(&mut d, &mut t, at(10.0, 8.0));
        let drawn = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .filter(|&(x, y)| color(&d, x, y)[3] != 0)
            .count();
        assert_eq!(drawn, 1, "only the first dab");
        // Smoothing still ends the stroke where the pointer is let go.
        t.steady = Mode::Smooth(90);
        i.down(&mut d, &mut t, at(1.5, 1.5));
        i.moved(&mut d, &mut t, at(1.5, 12.5));
        i.up(&mut d, &mut t, at(1.5, 12.5));
        assert_eq!(color(&d, 1, 12)[3], 255);
        assert!(
            (1..=12).all(|y| color(&d, 1, y)[3] == 255),
            "no gap on the way"
        );
    }

    #[test]
    fn the_right_button_draws_erases_or_picks_per_tool() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            bg: [9, 9, 9, 255],
            ..Tools::default()
        };
        let right = |x: f32, y: f32| Pointer {
            button: Button::Secondary,
            ..at(x, y)
        };
        // By default the right button draws with the background color.
        i.down(&mut d, &mut t, right(2.0, 2.0));
        i.up(&mut d, &mut t, right(2.0, 2.0));
        assert_eq!(color(&d, 2, 2), [9, 9, 9, 255]);
        // Set to erase for the pencil only: it erases there, the spray still paints.
        t.right.insert(Tool::Pencil, Right::Erase);
        i.down(&mut d, &mut t, right(2.0, 2.0));
        i.up(&mut d, &mut t, right(2.0, 2.0));
        assert_eq!(color(&d, 2, 2)[3], 0);
        assert_eq!(t.right_for(Tool::Spray), Right::Background);
        // A default of picking applies to the tools not set apart.
        t.right_default = Right::Pick;
        assert_eq!(t.right_for(Tool::Bucket), Right::Pick);
        assert_eq!(t.right_for(Tool::Pencil), Right::Erase);
        assert_eq!(Right::Background.next().next().next(), Right::Background);
    }

    #[test]
    fn the_move_tool_can_pick_the_layer_under_the_press() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools::default();
        let bottom = d.layer.unwrap();
        let top = d.sprite.add_layer("top", None, 1).unwrap();
        d.layer = Some(top);
        i.down(&mut d, &mut t, at(5.0, 5.0));
        i.up(&mut d, &mut t, at(5.0, 5.0));
        d.layer = Some(bottom);
        t.tool = Tool::Move;
        t.move_pick = true;
        i.down(&mut d, &mut t, at(5.0, 5.0));
        assert_eq!(d.layer, Some(top), "the layer seen there");
        i.moved(&mut d, &mut t, at(7.0, 5.0));
        i.up(&mut d, &mut t, at(7.0, 5.0));
        assert_eq!(color(&d, 7, 5), [0, 0, 0, 255], "moved on the top layer");
        assert_eq!(color(&d, 5, 5)[3], 0);
        // Off any drawing, the active layer stays.
        i.down(&mut d, &mut t, at(1.0, 1.0));
        i.cancel(&mut d);
        assert_eq!(d.layer, Some(top));
    }

    #[test]
    fn inks_are_shared_or_kept_per_tool() {
        use super::super::inks::Kind;
        let mut t = Tools::default();
        t.inks.kind = Kind::Pattern;
        t.select(Tool::Bucket);
        assert_eq!(t.inks.kind, Kind::Pattern, "shared by default");
        t.set_own_inks(true);
        t.inks.kind = Kind::Shade;
        t.select(Tool::Pencil);
        assert_eq!(
            t.inks.kind,
            Kind::Simple,
            "a tool not used since starts plain"
        );
        t.inks.kind = Kind::LockAlpha;
        t.select(Tool::Bucket);
        assert_eq!(t.inks.kind, Kind::Shade, "the bucket's ink comes back");
        t.select(Tool::Pencil);
        assert_eq!(t.inks.kind, Kind::LockAlpha, "and the pencil's");
        // Back to one ink for all: the one in hand stays, for every tool.
        t.set_own_inks(false);
        t.select(Tool::Bucket);
        assert_eq!(t.inks.kind, Kind::LockAlpha);
    }

    #[test]
    fn the_box_selection_can_take_whole_cells() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            tool: Tool::SelectRect,
            select_cells: 4,
            ..Tools::default()
        };
        i.down(&mut d, &mut t, at(5.0, 1.0));
        i.moved(&mut d, &mut t, at(6.0, 6.0));
        i.up(&mut d, &mut t, at(6.0, 6.0));
        let b = d
            .sprite
            .selection()
            .and_then(xd_art_doc::selection::Mask::bounds);
        assert_eq!(b, Some(Rect::new(4, 0, 4, 8)), "the two cells touched");
    }

    #[test]
    fn cancelling_any_stroke_leaves_no_trace() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools::default();
        i.down(&mut d, &mut t, at(4.0, 4.0));
        i.up(&mut d, &mut t, at(4.0, 4.0));
        let steps = d.sprite.history().done().count();
        let before = color(&d, 4, 4);
        for (tool, touch) in [
            (Tool::Spray, None),
            (Tool::Smudge, None),
            (Tool::Smudge, Some(xd_art_paint::retouch::Kind::Blur)),
            (Tool::Smudge, Some(xd_art_paint::retouch::Kind::Jumble)),
        ] {
            t.tool = tool;
            t.retouch = touch;
            i.down(&mut d, &mut t, at(3.0, 4.0));
            i.moved(&mut d, &mut t, at(6.0, 4.0));
            i.cancel(&mut d);
            assert_eq!(color(&d, 4, 4), before, "{tool:?} {touch:?}");
            assert_eq!(
                d.sprite.history().done().count(),
                steps,
                "{tool:?} {touch:?}"
            );
        }
        // The history is still usable: a new stroke is one more step.
        t.tool = Tool::Pencil;
        i.down(&mut d, &mut t, at(1.0, 1.0));
        i.up(&mut d, &mut t, at(1.0, 1.0));
        assert_eq!(d.sprite.history().done().count(), steps + 1);
    }

    #[test]
    fn alt_picks_with_painting_tools_only() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            fg: [9, 9, 9, 255],
            ..Tools::default()
        };
        i.down(&mut d, &mut t, at(2.0, 2.0));
        i.up(&mut d, &mut t, at(2.0, 2.0));
        d.view
            .invalidate(xd_art_doc::image::Rect::new(0, 0, 16, 16));
        d.view.update(&d.sprite);
        for tool in [Tool::Spray, Tool::Bucket, Tool::Eraser] {
            t.tool = tool;
            t.fg = [1, 1, 1, 255];
            let alt = Pointer {
                alt: true,
                ..at(2.0, 2.0)
            };
            i.down(&mut d, &mut t, alt);
            i.up(&mut d, &mut t, alt);
            assert_eq!(t.fg, [9, 9, 9, 255], "{tool:?} picked");
            assert_eq!(color(&d, 2, 2), [9, 9, 9, 255], "{tool:?} left the pixel");
        }
        assert!(!Tool::Rect.picks_with_alt(), "Alt centers shapes");
        assert!(
            !Tool::SelectRect.picks_with_alt(),
            "Alt takes from selections"
        );
    }

    /// The color of sprite pixel `(x, y)` in frame 0 of the active layer.
    pub fn color(d: &Session, x: i32, y: i32) -> Rgba {
        let l = d.layer.unwrap();
        let v = d
            .sprite
            .cel(l, 0)
            .zip(d.sprite.cel_image(l, 0))
            .and_then(|(c, i)| i.get(x - c.x, y - c.y))
            .unwrap_or(0);
        d.sprite.rgba(v)
    }

    #[test]
    fn a_drag_is_one_stroke_and_one_undo_step() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools::default();
        let r = i.down(&mut d, &mut t, at(1.5, 1.5));
        assert_eq!(r, Rect::new(1, 1, 1, 1));
        assert!(i.busy());
        i.moved(&mut d, &mut t, at(9.2, 1.9));
        i.up(&mut d, &mut t, at(9.2, 1.9));
        assert!(!i.busy());
        for x in 1..=9 {
            assert_eq!(color(&d, x, 1), [0, 0, 0, 255], "no gap at {x}");
        }
        assert_eq!(d.sprite.history().done().count(), 1);
        d.sprite.undo();
        assert_eq!(color(&d, 5, 1), [0, 0, 0, 0]);
    }

    #[test]
    fn shift_draws_a_line_from_the_last_stroke() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools::default();
        i.down(&mut d, &mut t, at(0.5, 0.5));
        i.up(&mut d, &mut t, at(0.5, 0.5));
        let shift = Pointer {
            shift: true,
            ..at(4.5, 4.5)
        };
        i.down(&mut d, &mut t, shift);
        i.up(&mut d, &mut t, shift);
        for k in 0..=4 {
            assert_eq!(color(&d, k, k), [0, 0, 0, 255]);
        }
    }

    #[test]
    fn the_secondary_button_draws_the_background_color() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools::default();
        let p = Pointer {
            button: Button::Secondary,
            ..at(3.0, 3.0)
        };
        i.down(&mut d, &mut t, p);
        i.up(&mut d, &mut t, p);
        assert_eq!(color(&d, 3, 3), [255, 255, 255, 255]);
    }

    #[test]
    fn erasing_and_picking() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools::default();
        i.down(&mut d, &mut t, at(2.0, 2.0));
        i.moved(&mut d, &mut t, at(5.0, 2.0));
        i.up(&mut d, &mut t, at(5.0, 2.0));
        t.tool = Tool::Eraser;
        i.down(&mut d, &mut t, at(3.0, 2.0));
        i.up(&mut d, &mut t, at(3.0, 2.0));
        assert_eq!(color(&d, 3, 2), [0, 0, 0, 0]);
        assert_eq!(color(&d, 4, 2), [0, 0, 0, 255]);
        // Only this color: the black stroke stays under a red eraser.
        t.erase_only = true;
        t.fg = [255, 0, 0, 255];
        i.down(&mut d, &mut t, at(4.0, 2.0));
        i.up(&mut d, &mut t, at(4.0, 2.0));
        assert_eq!(color(&d, 4, 2), [0, 0, 0, 255]);
        t.erase_only = false;
        t.fg = [0, 0, 0, 255];
        // The picker reads what is seen, which needs the composited view.
        d.view
            .invalidate(xd_art_doc::image::Rect::new(0, 0, 16, 16));
        d.view.update(&d.sprite);
        t.tool = Tool::Pencil;
        t.fg = [9, 9, 9, 255];
        let alt = Pointer {
            alt: true,
            ..at(4.0, 2.0)
        };
        i.down(&mut d, &mut t, alt);
        assert_eq!(t.fg, [0, 0, 0, 255], "Alt picks with the pencil in hand");
        assert_eq!(t.tool, Tool::Pencil);
        t.tool = Tool::Picker;
        let right = Pointer {
            button: Button::Secondary,
            ..at(3.0, 2.0)
        };
        i.down(&mut d, &mut t, right);
        assert_eq!(t.bg, [0, 0, 0, 0]);
    }

    #[test]
    fn shapes_and_the_bucket() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            tool: Tool::Rect,
            ..Tools::default()
        };
        i.down(&mut d, &mut t, at(2.0, 2.0));
        i.moved(&mut d, &mut t, at(8.0, 8.0));
        assert!(!i.preview().is_empty());
        assert_eq!(
            color(&d, 2, 2),
            [0, 0, 0, 0],
            "nothing drawn while dragging"
        );
        let space = Pointer {
            space: true,
            ..at(9.0, 9.0)
        };
        i.moved(&mut d, &mut t, space);
        i.up(&mut d, &mut t, space);
        assert_eq!(color(&d, 3, 3), [0, 0, 0, 255], "moved by one with Space");
        assert_eq!(color(&d, 2, 2), [0, 0, 0, 0]);
        t.tool = Tool::Bucket;
        t.fg = [255, 0, 0, 255];
        i.down(&mut d, &mut t, at(5.0, 5.0));
        assert_eq!(color(&d, 5, 5), [255, 0, 0, 255]);
        assert_eq!(color(&d, 0, 0), [0, 0, 0, 0], "the outline stops the fill");
        assert_eq!(d.sprite.history().done().count(), 2);
    }

    #[test]
    fn gradients_spray_and_smudge() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            tool: Tool::Gradient,
            dither: DitherMode::None,
            steps: 2,
            ..Tools::default()
        };
        i.down(&mut d, &mut t, at(0.0, 0.0));
        i.moved(&mut d, &mut t, at(15.0, 0.0));
        i.up(&mut d, &mut t, at(15.0, 0.0));
        assert_eq!(color(&d, 0, 5), [0, 0, 0, 255]);
        assert_eq!(color(&d, 15, 5), [255, 255, 255, 255]);
        t.tool = Tool::Spray;
        t.spray_seed = Some(3);
        t.fg = [255, 0, 0, 255];
        i.down(&mut d, &mut t, at(8.0, 8.0));
        i.up(&mut d, &mut t, at(8.0, 8.0));
        let red = (0..16)
            .flat_map(|y| (0..16).map(move |x| (x, y)))
            .filter(|&(x, y)| color(&d, x, y) == [255, 0, 0, 255])
            .count();
        assert!(red > 3, "{red}");
        t.tool = Tool::Smudge;
        i.down(&mut d, &mut t, at(0.0, 3.0));
        i.moved(&mut d, &mut t, at(12.0, 3.0));
        i.up(&mut d, &mut t, at(12.0, 3.0));
        assert_eq!(d.sprite.history().done().count(), 3);
    }

    #[test]
    fn selection_tools_select() {
        let mut d = doc();
        let mut i = Input::default();
        let mut t = Tools {
            tool: Tool::SelectRect,
            ..Tools::default()
        };
        i.down(&mut d, &mut t, at(1.0, 1.0));
        i.moved(&mut d, &mut t, at(4.0, 4.0));
        i.up(&mut d, &mut t, at(4.0, 4.0));
        assert_eq!(d.sprite.selection().unwrap().count(), 16);
        let shift = Pointer {
            shift: true,
            ..at(10.0, 10.0)
        };
        i.down(&mut d, &mut t, shift);
        i.up(&mut d, &mut t, shift);
        assert_eq!(d.sprite.selection().unwrap().count(), 17, "Shift adds");
        t.tool = Tool::Wand;
        i.down(&mut d, &mut t, at(8.0, 8.0));
        assert_eq!(
            d.sprite.selection().unwrap().count(),
            256,
            "the empty layer is one region"
        );
        t.tool = Tool::Lasso;
        t.lasso_clicks = true;
        for c in [(0.0, 0.0), (5.0, 0.0), (5.0, 5.0)] {
            i.down(&mut d, &mut t, at(c.0, c.1));
            i.up(&mut d, &mut t, at(c.0, c.1));
        }
        i.finish(&mut d);
        assert!(d.sprite.selection().unwrap().contains(4, 1));
        assert!(!d.sprite.selection().unwrap().contains(1, 4));
    }

    #[test]
    fn a_locked_layer_reports_instead_of_drawing() {
        let mut d = doc();
        let l = d.layer.unwrap();
        d.sprite.set_layer(l, None, Some(true), None, None).unwrap();
        let mut i = Input::default();
        i.down(&mut d, &mut Tools::default(), at(1.0, 1.0));
        assert!(i.error.is_some());
        assert!(!i.busy());
    }
}
