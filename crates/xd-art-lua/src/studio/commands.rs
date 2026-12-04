//! Studio's commands, called by name from scripts.
//!
//! `app.command(name, params)` runs a command by its stable name, the one Studio's
//! shortcut table gives it (`SelectAll`, `ChangeColorMode`, ...), with its parameters
//! as a table. `app.commands()` lists every command a script can call, each with a
//! short description and its parameters.
//!
//! Commands that change the document run at once, the same way they run from the menu,
//! through the same document operations; one that normally opens a dialog takes the
//! dialog's values as parameters and runs without it, and fails clearly when a value it
//! needs is missing. Commands that only change the interface (the view, panels) are
//! named by the host that runs the script ([`super::Rules::interface`]); they are queued
//! and run by Studio once the script ends, and refused where there is no interface.

use mlua::{Lua, Table, Value};
use xd_art_doc::selection::{Mask, Op};
use xd_art_paint::filter::{self, Filter, Target};

use super::files;
use super::{Shared, fail};

/// What a parameter holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A whole number.
    Number,
    /// Text.
    Text,
    /// `true` or `false`.
    Bool,
}

impl Kind {
    /// Its name in listings.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Text => "text",
            Self::Bool => "bool",
        }
    }
}

/// One parameter of a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Param {
    /// Its key in the parameter table.
    pub name: &'static str,
    /// What it holds.
    pub kind: Kind,
    /// Whether the command fails without it.
    pub required: bool,
    /// What it means.
    pub about: &'static str,
}

const fn p(name: &'static str, kind: Kind, required: bool, about: &'static str) -> Param {
    Param {
        name,
        kind,
        required,
        about,
    }
}

/// A command a script runs on the document.
#[derive(Clone, Copy)]
pub struct Command {
    /// The stable name, as in Studio's shortcut table.
    pub name: &'static str,
    /// What it does.
    pub about: &'static str,
    /// Its parameters.
    pub params: &'static [Param],
    /// Runs it.
    pub run: fn(&Shared, &Table) -> mlua::Result<()>,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Command")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// A command only the interface runs, as the host describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    /// The stable name.
    pub name: String,
    /// What it does.
    pub about: String,
}

/// A number parameter, or `default`.
fn num(t: &Table, k: &str, default: i64) -> mlua::Result<i64> {
    Ok(t.get::<Option<i64>>(k)?.unwrap_or(default))
}

/// A color parameter written in hex, `rrggbb` or `rrggbbaa`, with or without `#`.
fn hex_color(t: &Table, k: &str) -> mlua::Result<Option<[u8; 4]>> {
    let Some(text) = t.get::<Option<String>>(k)? else {
        return Ok(None);
    };
    let h = text.trim().trim_start_matches('#');
    let bytes: Option<Vec<u8>> = (0..h.len())
        .step_by(2)
        .map(|i| h.get(i..i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
        .collect();
    match bytes.as_deref() {
        Some([r, g, b]) => Ok(Some([*r, *g, *b, 255])),
        Some([r, g, b, a]) => Ok(Some([*r, *g, *b, *a])),
        _ => Err(fail(format!("{k} is a color like ff8800 or ff880080"))),
    }
}

/// Grows, shrinks or borders the selection.
fn reshape(c: &Shared, f: impl FnOnce(&mut Mask)) -> mlua::Result<()> {
    let mut x = c.borrow_mut();
    if x.sprite.selection().is_none() {
        return Err(fail("nothing is selected"));
    }
    x.sprite.reshape_selection(f);
    Ok(())
}

/// A pixel count from 1 to 256.
fn pixels(t: &Table) -> mlua::Result<u32> {
    let n = num(t, "pixels", 1)?;
    u32::try_from(n)
        .ok()
        .filter(|n| (1..=256).contains(n))
        .ok_or_else(|| fail("pixels runs from 1 to 256"))
}

/// Shows frame `to` of `n`, wrapping around.
fn show(c: &Shared, to: i64) {
    let mut x = c.borrow_mut();
    let n = x.sprite.frame_count() as i64;
    x.frame = to.rem_euclid(n) as usize;
}

/// Runs `f` on the active layer in the frame shown.
fn filter_here(c: &Shared, f: &Filter) -> mlua::Result<()> {
    let mut x = c.borrow_mut();
    let layer = x.layer.ok_or_else(|| fail("no layer is active"))?;
    let target = Target {
        layers: vec![layer],
        frames: vec![x.frame],
        channels: filter::Channels::default(),
    };
    f.run(&mut x.sprite, &target)
        .map(|_| ())
        .map_err(|e| fail(format!("{}: {e}", f.name())))
}

/// Steps the active layer up or down among the image layers.
fn step_layer(c: &Shared, up: bool) -> mlua::Result<()> {
    let mut x = c.borrow_mut();
    let all = x.sprite.image_layers();
    let at = x.layer.and_then(|l| all.iter().position(|&i| i == l));
    let next = match at {
        Some(i) if up => all.get(i + 1),
        Some(i) => i.checked_sub(1).and_then(|i| all.get(i)),
        None => all.last(),
    };
    let next = *next.ok_or_else(|| fail("no other layer there"))?;
    x.layer = Some(next);
    Ok(())
}

const NONE: &[Param] = &[];
const PIXELS: &[Param] = &[p("pixels", Kind::Number, false, "how far, 1 by default")];

/// Every command a script runs on the document, by stable name.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "NewSprite",
        about: "a new sprite, shown as a new tab when the script ends",
        params: &[
            p("width", Kind::Number, true, "width in pixels"),
            p("height", Kind::Number, true, "height in pixels"),
            p(
                "mode",
                Kind::Text,
                false,
                "rgba, indexed or gray; rgba by default",
            ),
        ],
        run: |c, t| {
            let (w, h) = (t.get::<u32>("width")?, t.get::<u32>("height")?);
            files::new_sprite(c, w, h, t.get::<Option<String>>("mode")?).map(|_| ())
        },
    },
    Command {
        name: "OpenSprite",
        about: "opens a file, shown as a new tab when the script ends; needs read",
        params: &[p("path", Kind::Text, true, "the file")],
        run: |c, t| files::open(c, &t.get::<String>("path")?).map(|_| ()),
    },
    Command {
        name: "SaveSprite",
        about: "saves the sprite to its file; needs write",
        params: NONE,
        run: |c, _| files::save_here(c),
    },
    Command {
        name: "SaveSpriteAs",
        about: "saves the sprite under a new name, which becomes its file; needs write",
        params: &[p(
            "path",
            Kind::Text,
            true,
            "the file; its extension picks the format",
        )],
        run: |c, t| files::save(c, &t.get::<String>("path")?, None, true),
    },
    Command {
        name: "SaveSpriteCopy",
        about: "saves a copy in any format; needs write",
        params: &[
            p(
                "path",
                Kind::Text,
                true,
                "the file; its extension picks the format",
            ),
            p("scale", Kind::Number, false, "whole number scale, 1 to 16"),
        ],
        run: |c, t| {
            let path = t.get::<String>("path")?;
            let scale = t.get::<Option<u32>>("scale")?;
            files::save_with(c, &path, scale, false)
        },
    },
    Command {
        name: "DuplicateSprite",
        about: "a copy of the sprite, shown as a new tab when the script ends",
        params: NONE,
        run: |c, _| {
            let s = c.borrow().sprite.clone();
            files::adopt(c, s, None);
            Ok(())
        },
    },
    Command {
        name: "SelectAll",
        about: "selects everything",
        params: NONE,
        run: |c, _| {
            let mut x = c.borrow_mut();
            let (w, h) = x.sprite.size();
            x.sprite
                .select(&Mask::full(w, h), Op::Replace)
                .map_err(fail)
        },
    },
    Command {
        name: "Deselect",
        about: "selects nothing",
        params: NONE,
        run: |c, _| {
            c.borrow_mut().sprite.deselect();
            Ok(())
        },
    },
    Command {
        name: "InvertSelection",
        about: "selects what is not selected",
        params: NONE,
        run: |c, _| {
            c.borrow_mut().sprite.invert_selection();
            Ok(())
        },
    },
    Command {
        name: "Reselect",
        about: "brings back the last selection",
        params: NONE,
        run: |c, _| {
            if c.borrow_mut().sprite.reselect() {
                Ok(())
            } else {
                Err(fail("no selection to bring back"))
            }
        },
    },
    Command {
        name: "GrowSelection",
        about: "grows the selection",
        params: PIXELS,
        run: |c, t| {
            let n = pixels(t)?;
            reshape(c, |m| m.expand(n))
        },
    },
    Command {
        name: "ShrinkSelection",
        about: "shrinks the selection",
        params: PIXELS,
        run: |c, t| {
            let n = pixels(t)?;
            reshape(c, |m| m.contract(n))
        },
    },
    Command {
        name: "BorderSelection",
        about: "keeps the selection's border",
        params: PIXELS,
        run: |c, t| {
            let n = pixels(t)?;
            reshape(c, |m| m.border(n))
        },
    },
    Command {
        name: "ChangeColorMode",
        about: "changes the color mode",
        params: &[
            p("mode", Kind::Text, true, "rgba, indexed or gray"),
            p(
                "dither",
                Kind::Number,
                false,
                "0 to 100, when becoming indexed",
            ),
        ],
        run: |c, t| {
            let mode = super::image::mode_of(&t.get::<String>("mode")?)?;
            let d = u8::try_from(num(t, "dither", 0)?.clamp(0, 100)).unwrap_or(0);
            let mut x = c.borrow_mut();
            if d > 0 {
                x.sprite.set_mode_dithered(mode, d)
            } else {
                x.sprite.set_mode(mode)
            }
            .map_err(|e| fail(format!("cannot change to {}: {e}", mode.name())))
        },
    },
    Command {
        name: "RoundDurations",
        about: "rounds every frame's duration",
        params: &[p(
            "step",
            Kind::Number,
            false,
            "milliseconds, 10 by default",
        )],
        run: |c, t| {
            let step = u16::try_from(num(t, "step", 10)?)
                .ok()
                .filter(|&s| s > 0)
                .ok_or_else(|| fail("step runs from 1 to 65535"))?;
            c.borrow_mut().sprite.round_durations(step);
            Ok(())
        },
    },
    Command {
        name: "BakePingPong",
        about: "writes a ping-pong out as plain frames",
        params: &[
            p(
                "from",
                Kind::Number,
                false,
                "first frame, from 1; the first by default",
            ),
            p("to", Kind::Number, false, "last frame; the last by default"),
        ],
        run: |c, t| {
            let n = c.borrow().sprite.frame_count() as i64;
            let (a, b) = (num(t, "from", 1)?, num(t, "to", n)?);
            if a < 1 || b > n || a > b {
                return Err(fail(format!("from and to must lie in 1 to {n}, in order")));
            }
            c.borrow_mut()
                .sprite
                .bake_ping_pong((a - 1) as usize..=(b - 1) as usize)
                .map(|_| ())
                .map_err(fail)
        },
    },
    Command {
        name: "NextFrame",
        about: "shows the next frame",
        params: NONE,
        run: |c, _| {
            let f = c.borrow().frame as i64;
            show(c, f + 1);
            Ok(())
        },
    },
    Command {
        name: "PreviousFrame",
        about: "shows the previous frame",
        params: NONE,
        run: |c, _| {
            let f = c.borrow().frame as i64;
            show(c, f - 1);
            Ok(())
        },
    },
    Command {
        name: "FirstFrame",
        about: "shows the first frame",
        params: NONE,
        run: |c, _| {
            show(c, 0);
            Ok(())
        },
    },
    Command {
        name: "LastFrame",
        about: "shows the last frame",
        params: NONE,
        run: |c, _| {
            show(c, -1);
            Ok(())
        },
    },
    Command {
        name: "GoToFrame",
        about: "shows a frame",
        params: &[p("frame", Kind::Number, true, "the frame, from 1")],
        run: |c, t| {
            let f = t.get::<i64>("frame")?;
            let n = c.borrow().sprite.frame_count() as i64;
            if !(1..=n).contains(&f) {
                return Err(fail(format!("no frame {f} (the sprite has {n})")));
            }
            show(c, f - 1);
            Ok(())
        },
    },
    Command {
        name: "LayerUp",
        about: "makes the image layer above the active one active",
        params: NONE,
        run: |c, _| step_layer(c, true),
    },
    Command {
        name: "LayerDown",
        about: "makes the image layer below the active one active",
        params: NONE,
        run: |c, _| step_layer(c, false),
    },
    Command {
        name: "SwapColors",
        about: "swaps the foreground and background colors",
        params: NONE,
        run: |c, _| {
            let mut x = c.borrow_mut();
            let x = &mut *x;
            std::mem::swap(&mut x.fg, &mut x.bg);
            Ok(())
        },
    },
    Command {
        name: "ResetColors",
        about: "black foreground, white background",
        params: NONE,
        run: |c, _| {
            let mut x = c.borrow_mut();
            x.fg = [0, 0, 0, 255];
            x.bg = [255, 255, 255, 255];
            Ok(())
        },
    },
    Command {
        name: "SetBackgroundColor",
        about: "makes the foreground color the sprite's background color",
        params: NONE,
        run: |c, _| {
            let mut x = c.borrow_mut();
            let fg = x.fg;
            x.sprite.set_background(fg);
            Ok(())
        },
    },
    Command {
        name: "InvertFilter",
        about: "inverts the active layer's colors in the frame shown",
        params: &[p(
            "lightness",
            Kind::Bool,
            false,
            "invert lightness only, keeping hues",
        )],
        run: |c, t| {
            let how = if t.get::<Option<bool>>("lightness")?.unwrap_or(false) {
                filter::invert::Invert::Lightness
            } else {
                filter::invert::Invert::Channels
            };
            filter_here(c, &Filter::Invert(how, filter::invert::Indexed::default()))
        },
    },
    Command {
        name: "DespeckleFilter",
        about: "removes specks from the active layer in the frame shown",
        params: &[
            p("radius", Kind::Number, false, "1 to 8, 1 by default"),
            p("threshold", Kind::Number, false, "0 to 255, 0 by default"),
        ],
        run: |c, t| {
            let radius = u8::try_from(num(t, "radius", 1)?)
                .ok()
                .filter(|r| (1..=8).contains(r))
                .ok_or_else(|| fail("radius runs from 1 to 8"))?;
            let threshold = u8::try_from(num(t, "threshold", 0)?)
                .map_err(|_| fail("threshold runs from 0 to 255"))?;
            let d = filter::median::Despeckle {
                radius,
                threshold,
                ..filter::median::Despeckle::default()
            };
            filter_here(c, &Filter::Despeckle(d))
        },
    },
    Command {
        name: "HueFilter",
        about: "shifts hue, saturation and lightness of the active layer in the frame shown",
        params: &[
            p("hue", Kind::Number, false, "degrees to turn, -180 to 180"),
            p(
                "saturation",
                Kind::Number,
                false,
                "points to add, -100 to 100",
            ),
            p(
                "lightness",
                Kind::Number,
                false,
                "points to add, -100 to 100",
            ),
            p("space", Kind::Text, false, "hsl (the default) or hsv"),
            p(
                "grays",
                Kind::Text,
                false,
                "ignore (the default), cool, warm or desaturate",
            ),
            p(
                "strength",
                Kind::Number,
                false,
                "of cooling or warming, 0 to 100, 50 by default",
            ),
            p("palette", Kind::Bool, false, "change the palette only"),
        ],
        run: |c, t| {
            use filter::hue::{Grays, Scope, Shift, Space};
            let within = |k: &str, lo: i64, hi: i64, d: i64| -> mlua::Result<f32> {
                let v = num(t, k, d)?;
                if (lo..=hi).contains(&v) {
                    Ok(v as f32)
                } else {
                    Err(fail(format!("{k} runs from {lo} to {hi}")))
                }
            };
            let space = match t.get::<Option<String>>("space")?.as_deref() {
                None | Some("hsl") => Space::Hsl,
                Some("hsv") => Space::Hsv,
                Some(_) => return Err(fail("space is hsl or hsv")),
            };
            let grays = match t.get::<Option<String>>("grays")?.as_deref() {
                None | Some("ignore") => Grays::Ignore,
                Some("cool") => Grays::Cool,
                Some("warm") => Grays::Warm,
                Some("desaturate") => Grays::Desaturate,
                Some(_) => return Err(fail("grays is ignore, cool, warm or desaturate")),
            };
            let sh = Shift {
                space,
                hue: within("hue", -180, 180, 0)?,
                saturation: within("saturation", -100, 100, 0)?,
                lightness: within("lightness", -100, 100, 0)?,
                grays,
                strength: within("strength", 0, 100, 50)? / 100.0,
            };
            let scope = if t.get::<Option<bool>>("palette")?.unwrap_or(false) {
                Scope::Palette
            } else {
                Scope::Image
            };
            filter_here(c, &Filter::Hue(sh, scope))
        },
    },
    Command {
        name: "ReplaceColorFilter",
        about: "replaces a color on the active layer in the frame shown, inside the selection",
        params: &[
            p(
                "from",
                Kind::Text,
                true,
                "the color to look for, like ff0000",
            ),
            p("to", Kind::Text, true, "the color it becomes"),
            p("tolerance", Kind::Number, false, "0 to 255, 0 by default"),
            p("distance", Kind::Text, false, "rgb (the default) or lab"),
            p(
                "keepAlpha",
                Kind::Bool,
                false,
                "matching pixels keep their alpha",
            ),
            p(
                "keepLightness",
                Kind::Bool,
                false,
                "matching pixels keep their lightness",
            ),
        ],
        run: |c, t| {
            use filter::replace::{Distance, Replace};
            let need = |k: &str| hex_color(t, k)?.ok_or_else(|| fail(format!("needs {k}")));
            let tolerance = u8::try_from(num(t, "tolerance", 0)?)
                .map_err(|_| fail("tolerance runs from 0 to 255"))?;
            let distance = match t.get::<Option<String>>("distance")?.as_deref() {
                None | Some("rgb") => Distance::Rgb,
                Some("lab") => Distance::Perceptual,
                Some(_) => return Err(fail("distance is rgb or lab")),
            };
            let r = Replace {
                tolerance,
                distance,
                keep_alpha: t.get::<Option<bool>>("keepAlpha")?.unwrap_or(false),
                keep_lightness: t.get::<Option<bool>>("keepLightness")?.unwrap_or(false),
                ..Replace::new(need("from")?, need("to")?)
            };
            filter_here(c, &Filter::Replace(vec![r]))
        },
    },
    Command {
        name: "SelectByColor",
        about: "selects the pixels of the active layer close to a color",
        params: &[
            p("color", Kind::Text, true, "the color, like ff0000"),
            p(
                "tolerance",
                Kind::Number,
                false,
                "0 to 255 (degrees up to 180 by hue), 0 by default",
            ),
            p(
                "by",
                Kind::Text,
                false,
                "channels (the default), hue or lab",
            ),
            p(
                "x",
                Kind::Number,
                false,
                "with y: only the pixels joined to this one",
            ),
            p("y", Kind::Number, false, "with x"),
            p(
                "op",
                Kind::Text,
                false,
                "replace (the default), add, subtract or intersect",
            ),
        ],
        run: |c, t| {
            use xd_art_doc::selection::Op;
            use xd_art_paint::select::{By, contiguous, range};
            let color = hex_color(t, "color")?.ok_or_else(|| fail("needs color"))?;
            let tolerance = u8::try_from(num(t, "tolerance", 0)?)
                .map_err(|_| fail("tolerance runs from 0 to 255"))?;
            let by = match t.get::<Option<String>>("by")?.as_deref() {
                None | Some("channels") => By::Channels,
                Some("hue") => By::Hue,
                Some("lab") => By::Lab,
                Some(_) => return Err(fail("by is channels, hue or lab")),
            };
            let op = match t.get::<Option<String>>("op")?.as_deref() {
                None | Some("replace") => Op::Replace,
                Some("add") => Op::Add,
                Some("subtract") => Op::Subtract,
                Some("intersect") => Op::Intersect,
                Some(_) => return Err(fail("op is replace, add, subtract or intersect")),
            };
            let at = match (t.get::<Option<i32>>("x")?, t.get::<Option<i32>>("y")?) {
                (Some(x), Some(y)) => Some((x, y)),
                (None, None) => None,
                _ => return Err(fail("x and y go together")),
            };
            let mut x = c.borrow_mut();
            let layer = x.layer.ok_or_else(|| fail("no layer is active"))?;
            let frame = x.frame;
            let m = match at {
                Some(at) => contiguous(&x.sprite, layer, frame, at, by, tolerance),
                None => range(&x.sprite, layer, frame, color, by, tolerance),
            };
            x.sprite.select(&m, op).map_err(|e| fail(e.to_string()))
        },
    },
    Command {
        name: "RotateBy",
        about: "turns the active layer by any angle around the canvas center, keeping the canvas",
        params: &[
            p("degrees", Kind::Number, true, "clockwise"),
            p(
                "method",
                Kind::Text,
                false,
                "pixelart (the default, keeps thin lines whole) or nearest",
            ),
            p(
                "all",
                Kind::Bool,
                false,
                "every frame instead of the one shown",
            ),
        ],
        run: |c, t| {
            let degrees: f64 = t.get("degrees")?;
            if !degrees.is_finite() {
                return Err(fail("degrees must be a number"));
            }
            let clean = match t.get::<Option<String>>("method")?.as_deref() {
                None | Some("pixelart") => true,
                Some("nearest") => false,
                Some(_) => return Err(fail("method is pixelart or nearest")),
            };
            let mut x = c.borrow_mut();
            let layer = x.layer.ok_or_else(|| fail("no layer is active"))?;
            let frames: Vec<usize> = if t.get::<Option<bool>>("all")?.unwrap_or(false) {
                (0..x.sprite.frame_count()).collect()
            } else {
                vec![x.frame]
            };
            let target = xd_art_paint::filter::Target {
                layers: vec![layer],
                frames,
                ..xd_art_paint::filter::Target::default()
            };
            xd_art_paint::filter::apply(&mut x.sprite, "rotate", &target, |img| {
                xd_art_paint::scale::rotate_same_size(img, degrees, clean, 0)
                    .unwrap_or_else(|_| img.clone())
            })
            .map_err(|e| fail(format!("rotate: {e}")))?;
            Ok(())
        },
    },
    Command {
        name: "NormalMap",
        about: "makes the active layer's normal map on a new layer above it",
        params: &[
            p("strength", Kind::Number, false, "0 to 16, 2 by default"),
            p(
                "height",
                Kind::Text,
                false,
                "lightness (the default), red or alpha",
            ),
            p(
                "edges",
                Kind::Text,
                false,
                "clamp (the default), wrap or mirror",
            ),
            p("flip", Kind::Bool, false, "green points down"),
            p(
                "all",
                Kind::Bool,
                false,
                "every frame instead of the one shown",
            ),
            p(
                "smooth",
                Kind::Number,
                false,
                "0 to 4 pixels of smoothing, 0 by default",
            ),
        ],
        run: |c, t| {
            use xd_art_paint::normal::{Edges, Height, Normals, normals_in};
            let strength = num(t, "strength", 2)?;
            if !(0..=16).contains(&strength) {
                return Err(fail("strength runs from 0 to 16"));
            }
            let height = match t.get::<Option<String>>("height")?.as_deref() {
                None | Some("lightness") => Height::Luma,
                Some("red") => Height::Red,
                Some("alpha") => Height::Alpha,
                Some(_) => return Err(fail("height is lightness, red or alpha")),
            };
            let edges = match t.get::<Option<String>>("edges")?.as_deref() {
                None | Some("clamp") => Edges::Clamp,
                Some("wrap") => Edges::Wrap,
                Some("mirror") => Edges::Mirror,
                Some(_) => return Err(fail("edges is clamp, wrap or mirror")),
            };
            let o = Normals {
                strength: strength as f64,
                flip_y: t.get::<Option<bool>>("flip")?.unwrap_or(false),
                edges,
                height,
                smooth: u8::try_from(num(t, "smooth", 0)?)
                    .ok()
                    .filter(|v| *v <= 4)
                    .ok_or_else(|| fail("smooth runs from 0 to 4"))?,
            };
            let mut x = c.borrow_mut();
            let layer = x.layer.ok_or_else(|| fail("no layer is active"))?;
            let frames: Vec<usize> = if t.get::<Option<bool>>("all")?.unwrap_or(false) {
                (0..x.sprite.frame_count()).collect()
            } else {
                vec![x.frame]
            };
            let l = normals_in(&mut x.sprite, layer, &frames, &o)
                .map_err(|e| fail(format!("normal map: {e}")))?;
            x.layer = Some(l);
            Ok(())
        },
    },
];

/// The command called `name`.
#[must_use]
pub fn find(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

/// Checks `t` against `params`: no unknown keys, every required one there, every value
/// of its kind.
fn check(name: &str, params: &[Param], t: &Table) -> mlua::Result<()> {
    for pair in t.pairs::<Value, Value>() {
        let (k, v) = pair?;
        let k = k.to_string()?;
        let Some(par) = params.iter().find(|p| p.name == k) else {
            let known: Vec<&str> = params.iter().map(|p| p.name).collect();
            return Err(fail(format!(
                "{name} has no parameter {k}{}",
                if known.is_empty() {
                    String::from("; it takes none")
                } else {
                    format!("; it takes {}", known.join(", "))
                }
            )));
        };
        let fits = match (par.kind, &v) {
            (Kind::Number, Value::Integer(_)) | (Kind::Text, Value::String(_)) => true,
            (Kind::Number, Value::Number(f)) => f.fract() == 0.0,
            (Kind::Bool, Value::Boolean(_)) => true,
            _ => false,
        };
        if !fits {
            return Err(fail(format!("{name}: {k} must be a {}", par.kind.name())));
        }
    }
    for par in params.iter().filter(|p| p.required) {
        if t.get::<Value>(par.name)?.is_nil() {
            return Err(fail(format!(
                "{name} needs {} ({}), which opens a dialog in Studio",
                par.name, par.about
            )));
        }
    }
    Ok(())
}

/// Puts `app.command` and `app.commands` in `lua`.
pub fn install(lua: &Lua, ctx: &Shared, interface: &[Interface]) -> mlua::Result<()> {
    let app: Table = lua.globals().get("app")?;
    let c = ctx.clone();
    let ui: Vec<Interface> = interface.to_vec();
    app.set(
        "command",
        lua.create_function(move |lua, (name, params): (String, Option<Table>)| {
            let params = match params {
                Some(t) => t,
                None => lua.create_table()?,
            };
            if let Some(cmd) = find(&name) {
                check(&name, cmd.params, &params)?;
                return (cmd.run)(&c, &params);
            }
            if ui.iter().any(|u| u.name == name) {
                if params.pairs::<Value, Value>().next().is_some() {
                    return Err(fail(format!("{name} takes no parameters")));
                }
                c.borrow_mut().queued.push(name);
                return Ok(());
            }
            Err(fail(format!(
                "no command called {name}{}",
                if ui.is_empty() {
                    "; without Studio's window only document commands run"
                } else {
                    "; app.commands() lists them"
                }
            )))
        })?,
    )?;
    let ui: Vec<Interface> = interface.to_vec();
    app.set(
        "commands",
        lua.create_function(move |lua, ()| {
            let out = lua.create_table()?;
            for cmd in COMMANDS {
                let t = lua.create_table()?;
                t.set("name", cmd.name)?;
                t.set("about", cmd.about)?;
                t.set("runs", "document")?;
                let ps = lua.create_table()?;
                for par in cmd.params {
                    let x = lua.create_table()?;
                    x.set("name", par.name)?;
                    x.set("kind", par.kind.name())?;
                    x.set("required", par.required)?;
                    x.set("about", par.about)?;
                    ps.push(x)?;
                }
                t.set("params", ps)?;
                out.push(t)?;
            }
            for u in &ui {
                let t = lua.create_table()?;
                t.set("name", u.name.as_str())?;
                t.set("about", u.about.as_str())?;
                t.set("runs", "interface")?;
                t.set("params", lua.create_table()?)?;
                out.push(t)?;
            }
            Ok(out)
        })?,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{go, sprite};
    use super::super::{Rules, Start, run};
    use super::*;

    #[test]
    fn document_commands_run_with_their_parameters() {
        let o = go(r"
            app.command('SelectAll')
            assert(sprite.selection.bounds.width == 4)
            app.command('ShrinkSelection', { pixels = 1 })
            assert(sprite.selection.bounds.width == 2)
            app.command('GoToFrame', { frame = 2 })
            assert(sprite.frame.index == 2)
            app.command('NextFrame')
            assert(sprite.frame.index == 1, 'wraps around')
            app.command('ChangeColorMode', { mode = 'gray' })
            assert(sprite.mode == 'gray')
            app.command('LayerDown')
            assert(sprite.layer.index == 1)
            tools.color = color.rgba(1, 2, 3)
            app.command('SwapColors')
            assert(tools.background == color.rgba(1, 2, 3))
            local n = 0
            for _, c in ipairs(app.commands()) do n = n + 1 end
            print(n)
        ")
        .unwrap();
        assert_eq!(o.log, [COMMANDS.len().to_string()]);
    }

    #[test]
    fn the_hue_filter_turns_the_active_layer() {
        let o = go(r"
            local img = image.new(1, 1)
            img:set(0, 0, color.rgba(255, 0, 0, 255))
            sprite:newCel(sprite.layer, sprite.frame, img)
            app.command('HueFilter', { hue = 120 })
            local c = sprite.layer:cel(sprite.frame).image:get(0, 0)
            local u = color.unpack(c)
            print(u.r, u.g, u.b, u.a)
        ")
        .unwrap();
        assert_eq!(o.log, ["0\t255\t0\t255"]);
        let f = go("app.command('HueFilter', { grays = 'pink' })").unwrap_err();
        assert!(f.message.contains("grays is"), "{}", f.message);
        let f = go("app.command('HueFilter', { hue = 400 })").unwrap_err();
        assert!(
            f.message.contains("hue runs from -180 to 180"),
            "{}",
            f.message
        );
    }

    #[test]
    fn the_normal_map_goes_on_a_new_layer() {
        let o = go(r"
            local img = image.new(4, 3)
            for x = 0, 3 do for y = 0, 2 do img:set(x, y, color.rgba(x * 60, x * 60, x * 60)) end end
            sprite:newCel(sprite.layer, sprite.frame, img)
            local before = #sprite.layers
            app.command('NormalMap', { strength = 3, edges = 'mirror' })
            print(#sprite.layers - before, sprite.layer.name)
        ")
        .unwrap();
        assert_eq!(o.log, ["1\tnormals"]);
        let f = go("app.command('NormalMap', { height = 'blue' })").unwrap_err();
        assert!(f.message.contains("height is"), "{}", f.message);
    }

    #[test]
    fn rotation_keeps_the_canvas_and_half_turns_are_exact() {
        let o = go(r"
            local img = image.new(4, 3)
            img:set(0, 0, color.rgba(255, 0, 0))
            sprite:newCel(sprite.layer, sprite.frame, img)
            local red = color.rgba(255, 0, 0)
            app.command('RotateBy', { degrees = 180 })
            local c = sprite:cel(sprite.layer, sprite.frame)
            print(c.image:get(3 - c.x, 2 - c.y) == red)
            app.command('RotateBy', { degrees = 180, method = 'nearest' })
            c = sprite:cel(sprite.layer, sprite.frame)
            print(c.image:get(0 - c.x, 0 - c.y) == red)
        ")
        .unwrap();
        assert_eq!(
            o.log,
            ["true", "true"],
            "half a turn takes the corner across and back"
        );
        let f = go("app.command('RotateBy', { degrees = 5, method = 'smooth' })").unwrap_err();
        assert!(f.message.contains("method is"), "{}", f.message);
    }

    #[test]
    fn colors_are_replaced_and_selected_by_lab() {
        let o = go(r"
            local img = image.new(3, 1)
            img:set(0, 0, color.rgba(200, 40, 40))
            img:set(1, 0, color.rgba(204, 44, 42))
            img:set(2, 0, color.rgba(40, 40, 200))
            sprite:newCel(sprite.layer, sprite.frame, img)
            app.command('SelectByColor', { color = 'c82828', by = 'lab', tolerance = 10 })
            print(sprite.selection.bounds.width)
            app.command('Deselect')
            app.command('ReplaceColorFilter', { from = '#c82828', to = '00ff00', tolerance = 10, distance = 'lab' })
            local u = color.unpack(sprite.layer:cel(sprite.frame).image:get(1, 0))
            print(u.g)
        ")
        .unwrap();
        assert_eq!(o.log, ["2", "255"]);
        let f =
            go("app.command('ReplaceColorFilter', { from = 'red', to = '000000' })").unwrap_err();
        assert!(f.message.contains("like ff8800"), "{}", f.message);
    }

    #[test]
    fn missing_or_wrong_parameters_are_clear_errors() {
        for (code, says) in [
            ("app.command('ChangeColorMode')", "needs mode"),
            (
                "app.command('GoToFrame', { frame = 'two' })",
                "frame must be a number",
            ),
            ("app.command('SelectAll', { all = true })", "takes none"),
            (
                "app.command('GrowSelection', { pixels = 1 })",
                "nothing is selected",
            ),
            ("app.command('FitView')", "only document commands"),
            ("app.command('Nope')", "no command called Nope"),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
            assert!(f.message.contains("test.lua:1"), "{code}: {}", f.message);
        }
    }

    #[test]
    fn interface_commands_are_queued_for_studio() {
        let rules = Rules {
            interface: vec![Interface {
                name: "FitView".into(),
                about: "fit the sprite in the view".into(),
            }],
            ..Rules::default()
        };
        let code = "app.command('FitView') app.command('SelectAll') app.command('FitView')";
        let o = run(sprite(), Start::default(), code, "q.lua", &rules).unwrap();
        assert_eq!(o.queued, ["FitView", "FitView"]);
        assert!(o.sprite.selection().is_some());
    }

    #[test]
    fn every_command_has_a_name_a_description_and_described_parameters() {
        let mut seen = std::collections::BTreeSet::new();
        for c in COMMANDS {
            assert!(!c.name.is_empty() && seen.insert(c.name), "{}", c.name);
            assert!(!c.about.is_empty(), "{}", c.name);
            for p in c.params {
                assert!(
                    !p.name.is_empty() && !p.about.is_empty(),
                    "{}.{}",
                    c.name,
                    p.name
                );
            }
        }
    }
}
