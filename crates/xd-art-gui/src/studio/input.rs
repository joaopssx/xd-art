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

use super::multi::{Curve, Poly, Press, outline_commit};
use super::session::Session;
use super::shapes::{Drag, Kind};
use super::tool::Tool;
use xd_art_paint::fill::{Area, fill};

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
    /// The ink.
    pub ink: Ink,
    /// Pixel perfect freehand lines.
    pub pixel_perfect: bool,
    /// Mirrors.
    pub symmetry: Symmetry,
    /// Drawing wraps around the edges.
    pub wrap: Wrap,
    /// The eraser works on every visible layer, not only the active one.
    pub erase_all: bool,
    /// The picker reads what is seen, not only the active layer.
    pub pick_seen: bool,
    /// Where the bucket spreads.
    pub fill: Area,
    /// Rectangles and ellipses are filled.
    pub filled: bool,
    /// Rectangle corner radius.
    pub radius: u32,
}

impl Default for Tools {
    fn default() -> Self {
        Self {
            tool: Tool::Pencil,
            fg: [0, 0, 0, 255],
            bg: [255, 255, 255, 255],
            brush: Brush::default(),
            ink: Ink::Simple,
            pixel_perfect: false,
            symmetry: Symmetry::default(),
            wrap: Wrap::Off,
            erase_all: false,
            pick_seen: true,
            fill: Area {
                contiguous: true,
                ..Area::default()
            },
            filled: false,
            radius: 0,
        }
    }
}

impl Tools {
    /// Stroke options for drawing on `doc` with `button`.
    pub fn options(&self, doc: &Session, button: Button) -> Options {
        let (fg, bg) = (doc.sprite.value(self.fg), doc.sprite.value(self.bg));
        Options {
            brush: self.brush.clone(),
            color: if button == Button::Primary { fg } else { bg },
            bg,
            ink: if self.tool == Tool::Eraser {
                Ink::Erase
            } else {
                self.ink.clone()
            },
            pixel_perfect: self.pixel_perfect,
            symmetry: self.symmetry,
            wrap: self.wrap,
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
}

/// The input state of one canvas.
#[derive(Debug, Default)]
pub struct Input {
    /// What is in progress.
    pub active: Active,
    /// Where the last stroke ended, for Shift lines.
    pub last: Option<(i32, i32)>,
    /// What went wrong last, to show in the status bar.
    pub error: Option<String>,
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
        let Some(layer) = doc.layer else {
            self.error = Some("no layer to draw on".into());
            return Rect::default();
        };
        // Alt while drawing picks a color without changing the tool.
        let tool = match tools.tool {
            Tool::Pencil | Tool::Eraser if p.alt => Tool::Picker,
            t => t,
        };
        if tool == Tool::Picker {
            pick(doc, tools, p);
            return Rect::default();
        }
        let opts = tools.options(doc, p.button);
        let shape = match tool {
            Tool::Line => Some(Kind::Line),
            Tool::Rect => Some(Kind::Rect),
            Tool::Ellipse => Some(Kind::Ellipse),
            _ => None,
        };
        if let Some(kind) = shape {
            self.active = Active::Shape(Box::new(Drag::new(
                kind,
                p,
                tools.filled,
                tools.radius,
                opts,
            )));
            return Rect::default();
        }
        match tool {
            Tool::Polygon => {
                let mut poly = Poly::new(tools.filled, opts);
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
                let at = p.pixel();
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

    /// A move with the button held.
    pub fn moved(&mut self, doc: &mut Session, _: &mut Tools, p: Pointer) -> Rect {
        match &mut self.active {
            Active::Stroke(st) => {
                st.to(&mut doc.sprite, p.pixel());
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
            Active::Idle => Rect::default(),
        }
    }

    /// The pointer moved with no button held.
    pub fn hover(&mut self, doc: &mut Session, tools: &mut Tools, p: Pointer) -> Rect {
        match &mut self.active {
            Active::Poly(poly) => {
                poly.moved(p.pixel());
                Rect::default()
            }
            Active::Curve(_) | Active::Idle => Rect::default(),
            // A press session without a button: the release was missed.
            _ => self.up(doc, tools, p),
        }
    }

    /// Enter: draws a polygon or curve in progress.
    pub fn finish(&mut self, doc: &mut Session) -> Rect {
        let done = match std::mem::take(&mut self.active) {
            Active::Poly(poly) if poly.corners.len() >= 2 => poly.commit(doc, "polygon"),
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
    pub fn up(&mut self, doc: &mut Session, _: &mut Tools, _: Pointer) -> Rect {
        match std::mem::take(&mut self.active) {
            Active::Stroke(st) => {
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
            Active::Idle => Rect::default(),
        }
    }

    /// The pixels to show over the canvas for what is in progress.
    pub fn preview(&self) -> Vec<(i32, i32)> {
        match &self.active {
            Active::Shape(s) => s.preview(),
            Active::Poly(p) => p.preview(),
            Active::Curve(c) => c.preview(),
            Active::Outline(path, _) => xd_art_paint::polygon::polygon(path, false),
            _ => Vec::new(),
        }
    }

    /// Throws away what is in progress (Escape, losing focus).
    pub fn cancel(&mut self, doc: &mut Session) {
        if let Active::Stroke(st) = std::mem::take(&mut self.active) {
            st.cancel(&mut doc.sprite);
        }
    }

    /// Whether a press is in progress.
    pub fn busy(&self) -> bool {
        !matches!(self.active, Active::Idle)
    }
}

/// The picker: the color under `p` becomes the foreground (primary button) or the
/// background color.
fn pick(doc: &Session, tools: &mut Tools, p: Pointer) {
    let (x, y) = p.pixel();
    let c = if tools.pick_seen {
        doc.view.image().get(x, y).map(xd_art_doc::color::unpack)
    } else {
        let s = &doc.sprite;
        doc.layer.and_then(|l| {
            let c = s.cel(l, doc.frame)?;
            let v = s.cel_image(l, doc.frame)?.get(x - c.x, y - c.y)?;
            Some(s.rgba(v))
        })
    };
    if let Some(c) = c {
        match p.button {
            Button::Primary => tools.fg = c,
            Button::Secondary => tools.bg = c,
        }
    }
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
