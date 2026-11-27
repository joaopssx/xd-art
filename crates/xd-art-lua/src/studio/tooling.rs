//! Tools written as scripts.
//!
//! A tool script registers its tools with `app.tool{ name, icon, group, options,
//! press, drag, release }` and is then kept running on a thread of its own, like a
//! listener. While the user draws with one of its tools, every pointer event reaches
//! the matching handler as a table (`x`, `y` in sprite pixels, `shift`, `alt`, `size`
//! the brush size, `color` the tool color, `options` the tool's option values), and the
//! handler says what to draw on the `canvas`:
//!
//! - `canvas:stamp(x, y, opts)`: the brush once at `(x, y)`; `opts.brush` (`"circle"`,
//!   `"square"`, `"line"`), `opts.size`, `opts.angle` (for the line brush), `opts.color`
//! - `canvas:line(x0, y0, x1, y1, opts)`: the brush along a line
//! - `canvas:pixel(x, y, opts)`: one pixel, without the brush
//!
//! Studio draws the marks itself, through the same engine as its own tools, on the
//! active layer and inside the selection; a whole gesture, from press to release, is one
//! undo step. A handler gets [`EVENT_LIMIT`] (or the header's `limit`, if shorter); one
//! that runs longer or fails switches its tool off with a message, and Studio goes back
//! to the pencil.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use mlua::{Function, Table, Value};
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;

use super::color::{color_of, number};
use super::{Rules, Start, fail, message, prepare};

/// The longest one pointer event may take a tool's handler.
pub const EVENT_LIMIT: Duration = Duration::from_millis(500);

/// A tool a script registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolSpec {
    /// Its name, shown on its button and in the command palette.
    pub name: String,
    /// Its icon's name, when it gives one.
    pub icon: Option<String>,
    /// The tool group it goes with, like `"pencil"`.
    pub group: Option<String>,
    /// Its options: id, widget type and starting value, as text.
    pub options: Vec<(String, String, String)>,
}

/// Where a pointer event is in a gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The button went down.
    Press,
    /// The pointer moved with the button down.
    Drag,
    /// The button came up.
    Release,
}

impl Phase {
    const fn handler(self) -> &'static str {
        match self {
            Self::Press => "press",
            Self::Drag => "drag",
            Self::Release => "release",
        }
    }
}

/// A pointer event for a script tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Pointer {
    /// Press, drag or release.
    pub phase: Phase,
    /// Where, in sprite pixels.
    pub at: (f32, f32),
    /// Shift held.
    pub shift: bool,
    /// Alt held.
    pub alt: bool,
    /// The brush size.
    pub size: u32,
    /// The tool color.
    pub color: [u8; 4],
    /// The tool's option values by id, as text.
    pub options: Vec<(String, String)>,
}

/// Something a handler drew.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mark {
    /// The brush once.
    Stamp {
        /// Where.
        at: (i32, i32),
        /// `"circle"`, `"square"` or `"line"`.
        brush: String,
        /// Its size.
        size: u32,
        /// Its angle in degrees, for the line brush.
        angle: u16,
        /// Its color, or the tool color.
        color: Option<[u8; 4]>,
    },
    /// The brush along a line.
    Line {
        /// From.
        a: (i32, i32),
        /// To.
        b: (i32, i32),
        /// `"circle"`, `"square"` or `"line"`.
        brush: String,
        /// Its size.
        size: u32,
        /// Its color, or the tool color.
        color: Option<[u8; 4]>,
    },
    /// One pixel.
    Pixel {
        /// Where.
        at: (i32, i32),
        /// Its color, or the tool color.
        color: Option<[u8; 4]>,
    },
}

/// What a tool script answers an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// What to draw.
    Marks(Vec<Mark>),
    /// The tool was switched off: its handler failed or ran too long.
    Disabled(String),
}

enum Message {
    Event(usize, Pointer, Option<Box<Sprite>>),
    Stop,
}

/// A running tool script.
pub struct ToolScript {
    /// The script's name.
    pub name: String,
    /// Its tools, in the order it registered them.
    pub tools: Vec<ToolSpec>,
    /// Its answers, one per event sent, in order.
    pub answers: Receiver<Answer>,
    tx: Sender<Message>,
}

impl std::fmt::Debug for ToolScript {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolScript")
            .field("name", &self.name)
            .field("tools", &self.tools)
            .finish_non_exhaustive()
    }
}

fn opt<T: mlua::FromLua>(o: Option<&Table>, k: &str) -> mlua::Result<Option<T>> {
    o.map_or(Ok(None), |t| t.get::<Option<T>>(k))
}

/// The brush, size, angle and color in `o`.
fn brush_of(o: Option<&Table>) -> mlua::Result<(String, u32, u16, Option<[u8; 4]>)> {
    let brush = opt::<String>(o, "brush")?.unwrap_or_else(|| "circle".into());
    if !matches!(brush.as_str(), "circle" | "square" | "line") {
        return Err(fail(format!("{brush}: circle, square or line")));
    }
    let size = opt::<u32>(o, "size")?.unwrap_or(0);
    let angle = u16::try_from(opt::<i64>(o, "angle")?.unwrap_or(0).rem_euclid(180)).unwrap_or(0);
    let color = opt::<i64>(o, "color")?.map(color_of).transpose()?;
    Ok((brush, size, angle, color))
}

impl ToolScript {
    /// Starts `code` called `name` under `rules` and waits for the tools it registers.
    ///
    /// # Errors
    ///
    /// Its top level fails, or it registers no tool.
    pub fn start(code: String, name: String, rules: Rules) -> Result<Self, String> {
        let (tx, rx) = channel();
        let (atx, answers) = channel();
        let (stx, specs) = channel();
        let label = name.clone();
        std::thread::Builder::new()
            .name(format!("tool {name}"))
            .spawn(move || serve(&code, &label, &rules, &rx, &atx, &stx))
            .map_err(|e| e.to_string())?;
        let tools = specs
            .recv()
            .map_err(|_| format!("{name} ended before registering a tool"))??;
        if tools.is_empty() {
            return Err(format!("{name} registers no tool; call app.tool"));
        }
        Ok(Self {
            name,
            tools,
            answers,
            tx,
        })
    }

    /// Sends tool `tool` a pointer event; a press also gets the document as it is then.
    /// One [`Answer`] comes back for each.
    pub fn send(&self, tool: usize, e: Pointer, sprite: Option<&Sprite>) {
        let s = sprite.map(|s| Box::new(s.clone()));
        let _ = self.tx.send(Message::Event(tool, e, s));
    }
}

impl Drop for ToolScript {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Stop);
    }
}

type Specs = Result<Vec<ToolSpec>, String>;

/// The tool script's thread.
fn serve(
    code: &str,
    name: &str,
    rules: &Rules,
    rx: &Receiver<Message>,
    out: &Sender<Answer>,
    specs: &Sender<Specs>,
) {
    let blank = Sprite::new(1, 1, ColorMode::Rgba).unwrap_or_else(|_| unreachable!("1x1 fits"));
    let mut rules = rules.clone();
    rules.limit = rules.limit.min(EVENT_LIMIT);
    let p = match prepare(blank, Start::default(), code, name, &rules) {
        Ok(p) => p,
        Err(f) => {
            let _ = specs.send(Err(f.message));
            return;
        }
    };
    let registered: Rc<RefCell<Vec<(ToolSpec, Table)>>> = Rc::new(RefCell::new(Vec::new()));
    let marks: Rc<RefCell<Vec<Mark>>> = Rc::new(RefCell::new(Vec::new()));
    let setup = || -> mlua::Result<()> {
        let lua = &p.lua;
        let app: Table = lua.globals().get("app")?;
        let r = registered.clone();
        app.set(
            "tool",
            lua.create_function(move |_, t: Table| {
                let name: String = t
                    .get::<Option<String>>("name")?
                    .ok_or_else(|| fail("a tool needs a name"))?;
                let mut options = Vec::new();
                if let Some(list) = t.get::<Option<Table>>("options")? {
                    for w in list.sequence_values::<Table>() {
                        let w = w?;
                        let id: String = w
                            .get::<Option<String>>("id")?
                            .ok_or_else(|| fail("every tool option needs an id"))?;
                        let kind = w
                            .get::<Option<String>>("type")?
                            .unwrap_or_else(|| "number".into());
                        let value = match w.get::<Value>("value")? {
                            Value::Nil => String::new(),
                            v => v.to_string()?,
                        };
                        options.push((id, kind, value));
                    }
                }
                let spec = ToolSpec {
                    name,
                    icon: t.get("icon")?,
                    group: t.get("group")?,
                    options,
                };
                r.borrow_mut().push((spec, t));
                Ok(())
            })?,
        )?;
        let canvas = lua.create_table()?;
        let m = marks.clone();
        canvas.set(
            "stamp",
            lua.create_function(move |_, (_, x, y, o): (Value, f64, f64, Option<Table>)| {
                let (brush, size, angle, color) = brush_of(o.as_ref())?;
                m.borrow_mut().push(Mark::Stamp {
                    at: (x.floor() as i32, y.floor() as i32),
                    brush,
                    size,
                    angle,
                    color,
                });
                Ok(())
            })?,
        )?;
        let m = marks.clone();
        canvas.set(
            "line",
            lua.create_function(
                move |_, (_, x0, y0, x1, y1, o): (Value, f64, f64, f64, f64, Option<Table>)| {
                    let (brush, size, _, color) = brush_of(o.as_ref())?;
                    m.borrow_mut().push(Mark::Line {
                        a: (x0.floor() as i32, y0.floor() as i32),
                        b: (x1.floor() as i32, y1.floor() as i32),
                        brush,
                        size,
                        color,
                    });
                    Ok(())
                },
            )?,
        )?;
        let m = marks.clone();
        canvas.set(
            "pixel",
            lua.create_function(move |_, (_, x, y, o): (Value, f64, f64, Option<Table>)| {
                let color = opt::<i64>(o.as_ref(), "color")?.map(color_of).transpose()?;
                m.borrow_mut().push(Mark::Pixel {
                    at: (x.floor() as i32, y.floor() as i32),
                    color,
                });
                Ok(())
            })?,
        )?;
        lua.globals().set("canvas", canvas)?;
        lua.load(code).set_name(format!("@{name}")).exec()
    };
    if let Err(e) = setup() {
        let _ = specs.send(Err(message(&e, name)));
        return;
    }
    let tools: Vec<ToolSpec> = registered.borrow().iter().map(|(s, _)| s.clone()).collect();
    let _ = specs.send(Ok(tools));
    let mut off = vec![false; registered.borrow().len()];
    while let Ok(m) = rx.recv() {
        let (tool, e, sprite) = match m {
            Message::Stop => break,
            Message::Event(t, e, s) => (t, e, s),
        };
        if let Some(s) = sprite {
            p.ctx.borrow_mut().sprite = *s;
        }
        if off.get(tool).copied().unwrap_or(true) {
            let _ = out.send(Answer::Marks(Vec::new()));
            continue;
        }
        let handler = registered.borrow()[tool]
            .1
            .get::<Option<Function>>(e.phase.handler())
            .ok()
            .flatten();
        let Some(f) = handler else {
            let _ = out.send(Answer::Marks(Vec::new()));
            continue;
        };
        p.paused.set(p.start.elapsed());
        marks.borrow_mut().clear();
        let r = event_table(&p.lua, &e).and_then(|t| f.call::<()>(t));
        p.ctx.borrow_mut().log.clear();
        match r {
            Ok(()) => {
                let _ = out.send(Answer::Marks(std::mem::take(&mut *marks.borrow_mut())));
            }
            Err(err) => {
                off[tool] = true;
                let _ = out.send(Answer::Disabled(message(&err, name)));
            }
        }
    }
}

/// The table a handler gets.
fn event_table(lua: &mlua::Lua, e: &Pointer) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("x", f64::from(e.at.0))?;
    t.set("y", f64::from(e.at.1))?;
    t.set("shift", e.shift)?;
    t.set("alt", e.alt)?;
    t.set("size", e.size)?;
    t.set("color", number(e.color))?;
    let o = lua.create_table()?;
    for (k, v) in &e.options {
        let value = if let Ok(n) = v.parse::<i64>() {
            Value::Integer(n)
        } else if let Ok(f) = v.parse::<f64>() {
            Value::Number(f)
        } else if v == "true" || v == "false" {
            Value::Boolean(v == "true")
        } else {
            Value::String(lua.create_string(v)?)
        };
        o.set(k.as_str(), value)?;
    }
    t.set("options", o)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pointer(phase: Phase, x: f32, y: f32) -> Pointer {
        Pointer {
            phase,
            at: (x, y),
            shift: false,
            alt: false,
            size: 2,
            color: [255, 0, 0, 255],
            options: vec![("spacing".into(), "5".into())],
        }
    }

    fn marks(t: &ToolScript) -> Vec<Mark> {
        match t.answers.recv_timeout(Duration::from_secs(5)).unwrap() {
            Answer::Marks(m) => m,
            Answer::Disabled(e) => panic!("{e}"),
        }
    }

    const DOTS: &str = r"
        app.tool{
          name = 'dots', icon = 'pencil', group = 'pencil',
          options = { { type = 'number', id = 'spacing', value = 4 } },
          press = function(e) canvas:pixel(e.x, e.y) end,
          drag = function(e)
            canvas:stamp(e.x, e.y, { brush = 'line', angle = 45, size = e.size })
            canvas:line(0, 0, e.x, e.y, { color = color.rgba(0, 0, 255) })
          end,
          release = function(e) if e.options.spacing ~= 5 then error('options') end end,
        }
        app.tool{ name = 'broken', press = function() error('no') end }
        app.tool{ name = 'slow', press = function() while true do end end }
    ";

    #[test]
    fn a_tool_script_registers_tools_and_answers_with_marks() {
        let t = ToolScript::start(DOTS.into(), "dots.lua".into(), Rules::default()).unwrap();
        assert_eq!(t.tools.len(), 3);
        assert_eq!(t.tools[0].name, "dots");
        assert_eq!(t.tools[0].group.as_deref(), Some("pencil"));
        assert_eq!(
            t.tools[0].options,
            [("spacing".into(), "number".into(), "4".into())]
        );
        let s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        t.send(0, pointer(Phase::Press, 1.5, 2.9), Some(&s));
        assert_eq!(
            marks(&t),
            [Mark::Pixel {
                at: (1, 2),
                color: None
            }]
        );
        t.send(0, pointer(Phase::Drag, 4.0, 3.0), None);
        let m = marks(&t);
        assert_eq!(m.len(), 2);
        assert!(matches!(&m[0], Mark::Stamp { brush, angle: 45, size: 2, .. } if brush == "line"));
        assert!(matches!(
            &m[1],
            Mark::Line {
                b: (4, 3),
                color: Some([0, 0, 255, 255]),
                ..
            }
        ));
        t.send(0, pointer(Phase::Release, 4.0, 3.0), None);
        assert!(marks(&t).is_empty());
    }

    #[test]
    fn a_failing_or_slow_tool_is_switched_off() {
        let t = ToolScript::start(DOTS.into(), "dots.lua".into(), Rules::default()).unwrap();
        t.send(1, pointer(Phase::Press, 0.0, 0.0), None);
        let Answer::Disabled(e) = t.answers.recv().unwrap() else {
            panic!()
        };
        assert!(e.contains("dots.lua:12") && e.contains("no"), "{e}");
        t.send(1, pointer(Phase::Press, 0.0, 0.0), None);
        assert_eq!(
            t.answers.recv().unwrap(),
            Answer::Marks(Vec::new()),
            "off for good"
        );
        let start = std::time::Instant::now();
        t.send(2, pointer(Phase::Press, 0.0, 0.0), None);
        let Answer::Disabled(e) = t.answers.recv().unwrap() else {
            panic!()
        };
        assert!(e.contains("longer than"), "{e}");
        assert!(start.elapsed() < Duration::from_secs(3));
        // The other tools still work.
        t.send(0, pointer(Phase::Press, 3.0, 3.0), None);
        assert_eq!(marks(&t).len(), 1);
    }

    #[test]
    fn the_stamp_example_spaces_and_turns_its_stamps() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code = std::fs::read_to_string(root.join("examples/studio/stamp-tool.lua")).unwrap();
        let t = ToolScript::start(code, "stamp-tool.lua".into(), Rules::default()).unwrap();
        assert_eq!(t.tools[0].name, "stamp");
        let opts = |e: &mut Pointer| {
            e.options = vec![("spacing".into(), "6".into()), ("turn".into(), "30".into())]
        };
        let mut e = pointer(Phase::Press, 0.0, 0.0);
        opts(&mut e);
        t.send(0, e, Some(&Sprite::new(32, 8, ColorMode::Rgba).unwrap()));
        let mut all = marks(&t);
        // Two moves, 10 and 10 pixels: stamps at 6, 12 and 18 along the way.
        for x in [10.0, 20.0] {
            let mut e = pointer(Phase::Drag, x, 0.0);
            opts(&mut e);
            t.send(0, e, None);
            all.extend(marks(&t));
        }
        let at: Vec<(i32, u16)> = all
            .iter()
            .map(|m| match m {
                Mark::Stamp { at, angle, .. } => (at.0, *angle),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(at, [(0, 0), (6, 30), (12, 60), (18, 90)]);
    }

    #[test]
    fn a_script_without_tools_is_refused() {
        let e = ToolScript::start("print(1)".into(), "x.lua".into(), Rules::default()).unwrap_err();
        assert!(e.contains("registers no tool"), "{e}");
        let e =
            ToolScript::start("app.tool{}".into(), "x.lua".into(), Rules::default()).unwrap_err();
        assert!(e.contains("needs a name"), "{e}");
    }
}
