//! Dialogs a script describes as a table.
//!
//! `app.dialog(desc)` makes a dialog from a description: `title`, and in its list part
//! the widgets, each a table with a `type` and the fields that type takes. `dlg:show()`
//! opens it and waits until the user closes it with OK (it returns `true`) or Cancel
//! (`false`); while it is open, a widget's `onchange` (or a button's `onclick`) runs in
//! the script as the user works, and can read and change the other widgets with
//! `dlg:get(id)` and `dlg:set(id, value)`. `dlg.values` holds every widget's value by
//! id.
//!
//! The dialog is only described here; the host shows it ([`Host`]). Studio draws it
//! with its own widgets and theme, as a panel over the canvas that leaves the rest of
//! the window, footer included, as it is. The script waits while it is open; the
//! interface does not, and its time limit does not run meanwhile. Without a host, as on
//! the command line, `show()` opens nothing and returns `true` with every value as the
//! description gave it, so a script with a dialog still runs there on its defaults.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use mlua::{Function, Lua, Table, UserData, UserDataFields, UserDataMethods, Value as LValue};

use super::color::{color_of, number};
use super::{Control, STOPPED, Shared, fail};

/// A widget's value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// Text.
    Text(String),
    /// A number, for number fields and sliders.
    Number(f64),
    /// On or off.
    Bool(bool),
    /// A color, for color pickers and palette lists.
    Color([u8; 4]),
    /// The place of the chosen option of a list, from 0.
    Choice(usize),
}

/// What a widget is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A line of text.
    Label(String),
    /// A push button with its text.
    Button(String),
    /// A one-line text field.
    Text,
    /// A number field with its range and step.
    Number {
        /// Smallest.
        min: f64,
        /// Largest.
        max: f64,
        /// How much minus and plus change it.
        step: f64,
    },
    /// A slider over a range.
    Slider {
        /// Smallest.
        min: f64,
        /// Largest.
        max: f64,
    },
    /// A check box with its text.
    Check(String),
    /// A list of options, one chosen.
    Choice(Vec<String>),
    /// A color picker.
    Color,
    /// A row of colors, one chosen.
    Palette(Vec<[u8; 4]>),
    /// An image, `w` by `h`, its colors row by row.
    Image(u32, u32, Vec<[u8; 4]>),
    /// A line between parts.
    Separator,
    /// Widgets side by side.
    Row(Vec<Widget>),
    /// Widgets one under the other.
    Column(Vec<Widget>),
}

/// One widget of a dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    /// The name the script reads and changes it by.
    pub id: Option<String>,
    /// Text shown before it.
    pub label: Option<String>,
    /// What it is.
    pub kind: Kind,
}

/// A dialog to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    /// Its title.
    pub title: String,
    /// Its widgets, one under the other.
    pub widgets: Vec<Widget>,
    /// Every widget's value when it opens, by id.
    pub values: BTreeMap<String, Value>,
}

/// What the user did in an open dialog.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Widget `id` took a new value.
    Changed(String, Value),
    /// Button `id` was pressed.
    Clicked(String),
    /// The dialog was closed, with OK (`true`) or Cancel.
    Closed(bool),
}

/// A change the script makes to an open dialog: widget `id` shows `value`.
#[derive(Clone, Debug, PartialEq)]
pub struct Update(pub String, pub Value);

/// The two ends of an open dialog, as the script holds them.
#[derive(Debug)]
pub struct Link {
    /// What the user does, in order.
    pub events: Receiver<Event>,
    /// Changes for the dialog to show.
    pub updates: Sender<Update>,
}

/// What shows dialogs for scripts.
pub trait Host: Send + Sync {
    /// Shows `d` and returns its link, or `None` when it cannot be shown.
    fn open(&self, d: Dialog) -> Option<Link>;
}

/// A host to hand a script, in [`super::Rules::dialogs`].
#[derive(Clone)]
pub struct Dialogs(pub Arc<dyn Host>);

impl std::fmt::Debug for Dialogs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Dialogs")
    }
}

/// A dialog in a script.
pub struct LDialog {
    spec: Dialog,
    values: BTreeMap<String, Value>,
    handlers: BTreeMap<String, Function>,
    open: Option<Sender<Update>>,
    host: Option<Dialogs>,
    control: Control,
    paused: Rc<Cell<Duration>>,
}

fn kind_name(k: &Kind) -> &'static str {
    match k {
        Kind::Label(_) => "label",
        Kind::Button(_) => "button",
        Kind::Text => "text",
        Kind::Number { .. } => "number",
        Kind::Slider { .. } => "slider",
        Kind::Check(_) => "check",
        Kind::Choice(_) => "choice",
        Kind::Color => "color",
        Kind::Palette(_) => "palette",
        Kind::Image(..) => "image",
        Kind::Separator => "separator",
        Kind::Row(_) => "row",
        Kind::Column(_) => "column",
    }
}

/// Reads the widgets in the list part of `t`.
fn widgets(
    ctx: &Shared,
    t: &Table,
    values: &mut BTreeMap<String, Value>,
    handlers: &mut BTreeMap<String, Function>,
) -> mlua::Result<Vec<Widget>> {
    let mut out = Vec::new();
    for (n, w) in t.sequence_values::<Table>().enumerate() {
        let w = w.map_err(|_| fail(format!("widget {} is not a table", n + 1)))?;
        out.push(widget(ctx, &w, values, handlers)?);
    }
    Ok(out)
}

fn widget(
    ctx: &Shared,
    w: &Table,
    values: &mut BTreeMap<String, Value>,
    handlers: &mut BTreeMap<String, Function>,
) -> mlua::Result<Widget> {
    let ty: String = w
        .get::<Option<String>>("type")?
        .ok_or_else(|| fail("every widget needs a type"))?;
    let id: Option<String> = w.get("id")?;
    let label: Option<String> = w.get("label")?;
    let text =
        || -> mlua::Result<String> { Ok(w.get::<Option<String>>("text")?.unwrap_or_default()) };
    let num = |k: &str, d: f64| -> mlua::Result<f64> { Ok(w.get::<Option<f64>>(k)?.unwrap_or(d)) };
    let (kind, value) = match ty.as_str() {
        "label" => (Kind::Label(text()?), None),
        "button" => (Kind::Button(text()?), None),
        "separator" => (Kind::Separator, None),
        "text" => (
            Kind::Text,
            Some(Value::Text(
                w.get::<Option<String>>("value")?.unwrap_or_default(),
            )),
        ),
        "number" => {
            let (min, max) = (num("min", f64::MIN)?, num("max", f64::MAX)?);
            let v = num("value", 0.0f64.clamp(min, max))?;
            (
                Kind::Number {
                    min,
                    max,
                    step: num("step", 1.0)?,
                },
                Some(Value::Number(v.clamp(min, max))),
            )
        }
        "slider" => {
            let (min, max) = (num("min", 0.0)?, num("max", 100.0)?);
            if max <= min {
                return Err(fail("a slider's max must be above its min"));
            }
            let v = num("value", min)?;
            (
                Kind::Slider { min, max },
                Some(Value::Number(v.clamp(min, max))),
            )
        }
        "check" => (
            Kind::Check(text()?),
            Some(Value::Bool(
                w.get::<Option<bool>>("value")?.unwrap_or(false),
            )),
        ),
        "choice" => {
            let options: Vec<String> = w
                .get::<Option<Vec<String>>>("options")?
                .filter(|o| !o.is_empty())
                .ok_or_else(|| fail("a choice needs a list of options"))?;
            let at = match w.get::<Option<String>>("value")? {
                Some(v) => options
                    .iter()
                    .position(|o| *o == v)
                    .ok_or_else(|| fail(format!("{v} is not one of the options")))?,
                None => 0,
            };
            (Kind::Choice(options), Some(Value::Choice(at)))
        }
        "color" => {
            let c = match w.get::<Option<i64>>("value")? {
                Some(v) => color_of(v)?,
                None => ctx.borrow().fg,
            };
            (Kind::Color, Some(Value::Color(c)))
        }
        "palette" => {
            let colors: Vec<[u8; 4]> = match w.get::<Option<Vec<i64>>>("colors")? {
                Some(v) => v.into_iter().map(color_of).collect::<mlua::Result<_>>()?,
                None => {
                    let c = ctx.borrow();
                    let p = c.sprite.palette();
                    (0..p.len()).map(|i| p.get(i)).collect()
                }
            };
            if colors.is_empty() {
                return Err(fail("a palette list needs colors"));
            }
            let v = match w.get::<Option<i64>>("value")? {
                Some(v) => color_of(v)?,
                None => colors[0],
            };
            (Kind::Palette(colors), Some(Value::Color(v)))
        }
        "image" => {
            let img: super::image::LImage = w
                .get::<Option<super::image::LImage>>("image")?
                .ok_or_else(|| fail("an image widget needs an image"))?;
            let i = img.1.borrow();
            let c = ctx.borrow();
            let px = i
                .pixels()
                .map(|v| xd_art_doc::sprite::to_rgba(i.mode(), c.sprite.palette(), v))
                .collect();
            (Kind::Image(i.width(), i.height(), px), None)
        }
        "row" | "column" => {
            let kids = widgets(ctx, w, values, handlers)?;
            (
                if ty == "row" {
                    Kind::Row(kids)
                } else {
                    Kind::Column(kids)
                },
                None,
            )
        }
        other => {
            return Err(fail(format!(
                "{other} is not a widget; label, button, text, number, slider, check, choice, color, palette, image, separator, row or column"
            )));
        }
    };
    let needs_id = value.is_some() || matches!(kind, Kind::Button(_));
    match (&id, needs_id) {
        (None, true) => return Err(fail(format!("a {} widget needs an id", kind_name(&kind)))),
        (Some(i), _) if values.contains_key(i) || handlers.contains_key(i) => {
            return Err(fail(format!("two widgets have the id {i}")));
        }
        _ => {}
    }
    if let (Some(i), Some(v)) = (&id, value) {
        values.insert(i.clone(), v);
    }
    let handler: Option<Function> = match w.get::<Option<Function>>("onchange")? {
        Some(f) => Some(f),
        None => w.get("onclick")?,
    };
    if let (Some(i), Some(f)) = (&id, handler) {
        handlers.insert(i.clone(), f);
    }
    Ok(Widget { id, label, kind })
}

/// The kind of the widget called `id`.
fn find<'a>(ws: &'a [Widget], id: &str) -> Option<&'a Kind> {
    ws.iter().find_map(|w| match &w.kind {
        Kind::Row(k) | Kind::Column(k) => find(k, id),
        k if w.id.as_deref() == Some(id) => Some(k),
        _ => None,
    })
}

impl LDialog {
    /// `v` as Lua sees it.
    fn to_lua(&self, lua: &Lua, id: &str, v: &Value) -> mlua::Result<LValue> {
        Ok(match v {
            Value::Text(s) => LValue::String(lua.create_string(s)?),
            // Whole numbers reach Lua as integers, so `size + 1` stays whole.
            Value::Number(n) if n.fract() == 0.0 && n.abs() < 9.0e15 => LValue::Integer(*n as i64),
            Value::Number(n) => LValue::Number(*n),
            Value::Bool(b) => LValue::Boolean(*b),
            Value::Color(c) => LValue::Integer(number(*c)),
            Value::Choice(i) => match find(&self.spec.widgets, id) {
                Some(Kind::Choice(o)) => LValue::String(lua.create_string(&o[*i])?),
                _ => LValue::Nil,
            },
        })
    }

    /// A Lua value for widget `id`, checked against its kind.
    fn value_of(&self, id: &str, v: LValue) -> mlua::Result<Value> {
        let kind = find(&self.spec.widgets, id).ok_or_else(|| fail(format!("no widget {id}")))?;
        let bad = || {
            fail(format!(
                "that is not a value for the {} widget {id}",
                kind_name(kind)
            ))
        };
        match (kind, v) {
            (Kind::Text, LValue::String(s)) => Ok(Value::Text(s.to_str()?.to_owned())),
            (Kind::Number { min, max, .. } | Kind::Slider { min, max }, LValue::Integer(n)) => {
                Ok(Value::Number((n as f64).clamp(*min, *max)))
            }
            (Kind::Number { min, max, .. } | Kind::Slider { min, max }, LValue::Number(n)) => {
                Ok(Value::Number(n.clamp(*min, *max)))
            }
            (Kind::Check(_), LValue::Boolean(b)) => Ok(Value::Bool(b)),
            (Kind::Choice(o), LValue::String(s)) => {
                let s = s.to_str()?;
                o.iter()
                    .position(|x| *x == *s)
                    .map(Value::Choice)
                    .ok_or_else(bad)
            }
            (Kind::Color | Kind::Palette(_), LValue::Integer(n)) => Ok(Value::Color(color_of(n)?)),
            _ => Err(bad()),
        }
    }
}

/// Runs widget `id`'s handler, if it has one, with the dialog and `arg`.
fn handle(lua: &Lua, me: &mlua::AnyUserData, id: &str, arg: LValue) -> mlua::Result<()> {
    let f = me.borrow::<LDialog>()?.handlers.get(id).cloned();
    if let Some(f) = f {
        let _ = lua;
        f.call::<()>((me.clone(), arg))?;
    }
    Ok(())
}

impl UserData for LDialog {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("values", |lua, d| {
            let t = lua.create_table()?;
            for (k, v) in &d.values {
                t.set(k.as_str(), d.to_lua(lua, k, v)?)?;
            }
            Ok(t)
        });
        f.add_field_method_get("title", |_, d| Ok(d.spec.title.clone()));
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("get", |lua, d, id: String| match d.values.get(&id) {
            Some(v) => d.to_lua(lua, &id, v),
            None => Err(fail(format!("no widget {id} with a value"))),
        });
        m.add_method_mut("set", |_, d, (id, v): (String, LValue)| {
            let v = d.value_of(&id, v)?;
            if let Some(tx) = &d.open {
                let _ = tx.send(Update(id.clone(), v.clone()));
            }
            d.values.insert(id, v);
            Ok(())
        });
        m.add_function("show", |lua, me: mlua::AnyUserData| {
            let (host, mut spec, control, paused) = {
                let d = me.borrow::<LDialog>()?;
                if d.open.is_some() {
                    return Err(fail("this dialog is already open"));
                }
                (
                    d.host.clone(),
                    d.spec.clone(),
                    d.control.clone(),
                    d.paused.clone(),
                )
            };
            let Some(host) = host else {
                return Ok(true);
            };
            spec.values = me.borrow::<LDialog>()?.values.clone();
            let Some(link) = host.0.open(spec) else {
                return Ok(true);
            };
            me.borrow_mut::<LDialog>()?.open = Some(link.updates.clone());
            let waited = Instant::now();
            let result = loop {
                if control.cancel.load(Ordering::Relaxed) {
                    break Err(mlua::Error::runtime(STOPPED));
                }
                match link.events.recv_timeout(Duration::from_millis(50)) {
                    Ok(Event::Closed(ok)) => break Ok(ok),
                    Ok(Event::Changed(id, v)) => {
                        let arg = {
                            let mut d = me.borrow_mut::<LDialog>()?;
                            d.values.insert(id.clone(), v.clone());
                            d.to_lua(lua, &id, &v)?
                        };
                        if let Err(e) = handle(lua, &me, &id, arg) {
                            break Err(e);
                        }
                    }
                    Ok(Event::Clicked(id)) => {
                        if let Err(e) = handle(lua, &me, &id, LValue::Nil) {
                            break Err(e);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break Ok(false),
                }
            };
            // The time the user spent in the dialog does not count against the limit.
            paused.set(paused.get() + waited.elapsed());
            me.borrow_mut::<LDialog>()?.open = None;
            result
        });
    }
}

/// Puts `app.dialog` in `lua`.
pub fn install(
    lua: &Lua,
    ctx: &Shared,
    host: Option<Dialogs>,
    control: &Control,
    paused: &Rc<Cell<Duration>>,
) -> mlua::Result<()> {
    let app: Table = lua.globals().get("app")?;
    let (c, ctl, p) = (ctx.clone(), control.clone(), paused.clone());
    let host = Rc::new(RefCell::new(host));
    app.set(
        "dialog",
        lua.create_function(move |_, desc: Table| {
            let title = desc.get::<Option<String>>("title")?.unwrap_or_default();
            let mut values = BTreeMap::new();
            let mut handlers = BTreeMap::new();
            let ws = widgets(&c, &desc, &mut values, &mut handlers)?;
            Ok(LDialog {
                spec: Dialog {
                    title,
                    widgets: ws,
                    values: BTreeMap::new(),
                },
                values,
                handlers,
                open: None,
                host: host.borrow().clone(),
                control: ctl.clone(),
                paused: p.clone(),
            })
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{go, sprite};
    use super::super::{Rules, Start, run};
    use super::*;
    use std::sync::mpsc::channel;

    /// A host that plays back `events` and keeps what it was shown and sent.
    struct Script {
        events: Vec<Event>,
        shown: std::sync::Mutex<Vec<Dialog>>,
        updates: std::sync::Mutex<Option<Receiver<Update>>>,
    }

    impl Host for Script {
        fn open(&self, d: Dialog) -> Option<Link> {
            self.shown.lock().unwrap().push(d);
            let (etx, erx) = channel();
            for e in &self.events {
                etx.send(e.clone()).unwrap();
            }
            let (utx, urx) = channel();
            *self.updates.lock().unwrap() = Some(urx);
            Some(Link {
                events: erx,
                updates: utx,
            })
        }
    }

    const GALLERY: &str = r"
        local d = app.dialog{
          title = 'All widgets',
          { type = 'label', text = 'hello' },
          { type = 'row',
            { type = 'number', id = 'size', label = 'size', value = 3, min = 1, max = 9 },
            { type = 'slider', id = 'amount', value = 50 },
          },
          { type = 'text', id = 'name', value = 'ship' },
          { type = 'check', id = 'outline', text = 'outline', value = true },
          { type = 'choice', id = 'shape', options = { 'round', 'square' } },
          { type = 'color', id = 'tint', value = color.rgba(1, 2, 3) },
          { type = 'separator' },
          { type = 'button', id = 'more', text = 'bigger',
            onclick = function(d) d:set('size', d:get('size') + 1) end },
          { type = 'number', id = 'twice',
            onchange = function(d, v) d:set('amount', v * 2) end },
        }
        local ok = d:show()
        local v = d.values
        print(ok, v.size, v.amount, v.name, v.outline, v.shape, v.tint == color.rgba(1, 2, 3))
    ";

    #[test]
    fn without_a_host_a_dialog_gives_its_defaults() {
        let o = go(GALLERY).unwrap();
        assert_eq!(o.log, ["true\t3\t50\tship\ttrue\tround\ttrue"]);
    }

    #[test]
    fn callbacks_run_as_the_user_works_and_can_change_other_widgets() {
        let host = Arc::new(Script {
            events: vec![
                Event::Clicked("more".into()),
                Event::Changed("twice".into(), Value::Number(20.0)),
                Event::Changed("shape".into(), Value::Choice(1)),
                Event::Closed(true),
            ],
            shown: std::sync::Mutex::new(Vec::new()),
            updates: std::sync::Mutex::new(None),
        });
        let rules = Rules {
            dialogs: Some(Dialogs(host.clone())),
            ..Rules::default()
        };
        let o = run(sprite(), Start::default(), GALLERY, "g.lua", &rules).unwrap();
        assert_eq!(o.log, ["true\t4\t40\tship\ttrue\tsquare\ttrue"]);
        let shown = host.shown.lock().unwrap();
        assert_eq!(shown[0].title, "All widgets");
        assert_eq!(shown[0].values["size"], Value::Number(3.0));
        let sent: Vec<Update> = host
            .updates
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .try_iter()
            .collect();
        assert_eq!(
            sent,
            [
                Update("size".into(), Value::Number(4.0)),
                Update("amount".into(), Value::Number(40.0)),
            ]
        );
    }

    /// The gallery example holds every kind of widget and runs its callbacks.
    #[test]
    fn the_widget_gallery_has_every_widget() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code =
            std::fs::read_to_string(root.join("examples/scripts/widget-gallery.lua")).unwrap();
        let host = Arc::new(Script {
            events: vec![
                Event::Changed("count".into(), Value::Number(5.0)),
                Event::Clicked("reset".into()),
                Event::Changed("count".into(), Value::Number(7.0)),
                Event::Closed(true),
            ],
            shown: std::sync::Mutex::new(Vec::new()),
            updates: std::sync::Mutex::new(None),
        });
        let rules = Rules {
            dialogs: Some(Dialogs(host.clone())),
            ..Rules::default()
        };
        let o = run(
            sprite(),
            Start::default(),
            &code,
            "widget-gallery.lua",
            &rules,
        )
        .unwrap();
        assert_eq!(o.log, ["ok	7	56	gallery	false	circle"]);
        fn kinds(ws: &[Widget], out: &mut std::collections::BTreeSet<&'static str>) {
            for w in ws {
                out.insert(kind_name(&w.kind));
                if let Kind::Row(k) | Kind::Column(k) = &w.kind {
                    kinds(k, out);
                }
            }
        }
        let mut seen = std::collections::BTreeSet::new();
        kinds(&host.shown.lock().unwrap()[0].widgets, &mut seen);
        assert_eq!(seen.len(), 13, "{seen:?}");
    }

    #[test]
    fn bad_descriptions_are_clear_errors() {
        for (code, says) in [
            ("app.dialog{ { type = 'knob' } }", "not a widget"),
            ("app.dialog{ { type = 'number' } }", "needs an id"),
            (
                "app.dialog{ { type = 'text', id = 'a' }, { type = 'check', id = 'a' } }",
                "two widgets",
            ),
            (
                "app.dialog{ { type = 'choice', id = 'c' } }",
                "list of options",
            ),
            (
                "app.dialog{ { type = 'text', id = 'a' } }:set('a', 5)",
                "not a value",
            ),
            (
                "app.dialog{ { type = 'slider', id = 's', min = 5, max = 1 } }",
                "above its min",
            ),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }
}
