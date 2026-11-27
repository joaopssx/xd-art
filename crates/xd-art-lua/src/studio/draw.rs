//! Drawing from scripts, through the same engine as Studio's tools.
//!
//! Every call draws on a layer and frame (the active ones unless `opts.layer` and
//! `opts.frame` say otherwise), keeps to the selection when there is one, and takes the
//! same options as the tools:
//!
//! - `color` (a packed color; `tools.color` by default), `opacity` (0 to 255, scales the
//!   color's alpha), `ink` (`"simple"`, `"alpha"`, `"lock-alpha"`, `"copy-alpha"`,
//!   `"erase"`, `"erase-only"`)
//! - `brush` (`"circle"`, `"square"`, `"line"`), `size` (`tools.brushSize` by default),
//!   `angle` (degrees, for the line brush), `pixelPerfect`
//! - for shapes, `filled` and, for rectangles, `radius` (rounded corners)
//!
//! The calls are `tools:stroke(points, opts)` (a freehand stroke through a list of
//! `{x, y}` points), `tools:line(x0, y0, x1, y1, opts)`, `tools:rect(x, y, w, h, opts)`,
//! `tools:ellipse(x, y, w, h, opts)`, `tools:curve(points, opts)` (four points: start,
//! two controls, end), `tools:polygon(points, opts)`, `tools:fill(x, y, opts)` (with
//! `tolerance` and `contiguous`), `tools:spray(points, opts)` (with `radius`, `density`
//! and `seed`) and `tools:text(text, x, y, opts)` (with `font`, a family `app.fonts()`
//! lists, `style` and `size` in pixels; the built-in font when `font` is left out).
//!
//! The same call always draws the same pixels: the spray takes an explicit `seed`
//! (0 when left out) rather than the clock.

use mlua::{Table, Value};
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::from_rgba;
use xd_art_paint::brush::{Brush, Shape};
use xd_art_paint::ink::Ink;
use xd_art_paint::stroke::{Options, Stroke};

use super::color::color_of;
use super::doc::LLayer;
use super::{Shared, fail};

/// Where and with what a call draws.
pub struct Plan {
    /// The engine's options.
    pub opts: Options,
    /// The layer drawn on.
    pub layer: LayerId,
    /// The frame drawn in.
    pub frame: usize,
}

fn get<T: mlua::FromLua>(o: Option<&Table>, k: &str) -> mlua::Result<Option<T>> {
    match o {
        Some(t) => t.get::<Option<T>>(k),
        None => Ok(None),
    }
}

/// The plan for a call with options `o`.
pub fn plan(ctx: &Shared, o: Option<&Table>) -> mlua::Result<Plan> {
    let c = ctx.borrow();
    let layer = match o.map(|t| t.get::<Value>("layer")).transpose()? {
        Some(Value::UserData(u)) => u.borrow::<LLayer>()?.1,
        Some(Value::Nil) | None => c.layer.ok_or_else(|| fail("no layer is active"))?,
        Some(_) => return Err(fail("layer must be a layer")),
    };
    let frame = match get::<i64>(o, "frame")? {
        Some(f) => usize::try_from(f - 1)
            .ok()
            .filter(|&f| f < c.sprite.frame_count())
            .ok_or_else(|| fail(format!("no frame {f}")))?,
        None => c.frame,
    };
    let mut rgba = match get::<i64>(o, "color")? {
        Some(v) => color_of(v)?,
        None => c.fg,
    };
    if let Some(op) = get::<i64>(o, "opacity")? {
        let op = u8::try_from(op).map_err(|_| fail("opacity runs from 0 to 255"))?;
        rgba[3] = (u16::from(rgba[3]) * u16::from(op) / 255) as u8;
    }
    let size = match get::<i64>(o, "size")? {
        Some(v) => u32::try_from(v)
            .ok()
            .filter(|&v| (1..=xd_art_paint::brush::MAX_SIZE).contains(&v))
            .ok_or_else(|| {
                fail(format!(
                    "a brush size runs from 1 to {}",
                    xd_art_paint::brush::MAX_SIZE
                ))
            })?,
        None => c.brush,
    };
    let shape = match get::<String>(o, "brush")?.as_deref() {
        None | Some("circle") => Shape::Circle,
        Some("square") => Shape::Square,
        Some("line") => Shape::Line {
            angle: u16::try_from(get::<i64>(o, "angle")?.unwrap_or(0).rem_euclid(180)).unwrap_or(0),
        },
        Some(b) => return Err(fail(format!("{b}: circle, square or line"))),
    };
    let ink = match get::<String>(o, "ink")?.as_deref() {
        None | Some("simple") => Ink::Simple,
        Some("alpha") => Ink::Alpha,
        Some("lock-alpha") => Ink::LockAlpha,
        Some("copy-alpha") => Ink::CopyAlpha,
        Some("erase") => Ink::Erase,
        Some("erase-only") => Ink::EraseOnly,
        Some(i) => {
            return Err(fail(format!(
                "{i}: simple, alpha, lock-alpha, copy-alpha, erase or erase-only"
            )));
        }
    };
    let mode = c.sprite.mode();
    let pal = c.sprite.palette();
    let opts = Options {
        brush: Brush { shape, size },
        color: from_rgba(mode, pal, rgba),
        bg: xd_art_paint::ink::eraser(&c.sprite, from_rgba(mode, pal, c.bg)),
        ink,
        pixel_perfect: get::<bool>(o, "pixelPerfect")?.unwrap_or(false),
        ..Options::default()
    };
    Ok(Plan { opts, layer, frame })
}

/// A list of `{x, y}` points.
pub fn points(t: &Table) -> mlua::Result<Vec<(i32, i32)>> {
    let mut out = Vec::new();
    for v in t.sequence_values::<Table>() {
        let p = v.map_err(|_| fail("points are tables like { 3, 4 } or { x = 3, y = 4 }"))?;
        let x = p.get::<Option<i32>>(1)?.or(p.get::<Option<i32>>("x")?);
        let y = p.get::<Option<i32>>(2)?.or(p.get::<Option<i32>>("y")?);
        match (x, y) {
            (Some(x), Some(y)) => out.push((x, y)),
            _ => return Err(fail("points are tables like { 3, 4 } or { x = 3, y = 4 }")),
        }
    }
    Ok(out)
}

/// How a call lays down its pixels.
pub enum Marks {
    /// A freehand path.
    Path(Vec<(i32, i32)>),
    /// Brush stamps on each pixel, for outlines.
    Stamp(Vec<(i32, i32)>),
    /// Exactly these pixels, for filled shapes.
    Pixels(Vec<(i32, i32)>),
}

/// Draws `marks` as one tool use called `label`.
pub fn draw(ctx: &Shared, p: &Plan, label: &str, marks: &Marks) -> mlua::Result<()> {
    let mut c = ctx.borrow_mut();
    let s = &mut c.sprite;
    let mut st = Stroke::begin(s, p.layer, p.frame, &p.opts, label)
        .map_err(|e| fail(format!("cannot draw there: {e}")))?;
    match marks {
        Marks::Path(pts) => {
            for &q in pts {
                st.to(s, q);
            }
        }
        Marks::Stamp(px) => st.stamp(s, px),
        Marks::Pixels(px) => st.pixels(s, px),
    }
    st.end(s);
    Ok(())
}

/// A shape: its outline stamped, or its inside set.
fn shape(px: Vec<(i32, i32)>, filled: bool) -> Marks {
    if filled {
        Marks::Pixels(px)
    } else {
        Marks::Stamp(px)
    }
}

/// Adds the drawing methods to the `tools` object.
pub fn methods<M: mlua::UserDataMethods<super::color::LTools>>(m: &mut M) {
    use xd_art_paint::{curve, line, polygon, shape as sh};
    m.add_method("stroke", |_, t, (pts, o): (Table, Option<Table>)| {
        let p = plan(&t.0, o.as_ref())?;
        draw(&t.0, &p, "pencil", &Marks::Path(points(&pts)?))
    });
    m.add_method(
        "line",
        |_, t, (x0, y0, x1, y1, o): (i32, i32, i32, i32, Option<Table>)| {
            let p = plan(&t.0, o.as_ref())?;
            draw(
                &t.0,
                &p,
                "line",
                &Marks::Stamp(line::line((x0, y0), (x1, y1))),
            )
        },
    );
    m.add_method(
        "rect",
        |_, t, (x, y, w, h, o): (i32, i32, u32, u32, Option<Table>)| {
            let p = plan(&t.0, o.as_ref())?;
            let filled = get::<bool>(o.as_ref(), "filled")?.unwrap_or(false);
            let radius = get::<u32>(o.as_ref(), "radius")?.unwrap_or(0);
            let px = sh::rect(Rect::new(x, y, w, h), filled, radius);
            draw(&t.0, &p, "rectangle", &shape(px, filled))
        },
    );
    m.add_method(
        "ellipse",
        |_, t, (x, y, w, h, o): (i32, i32, u32, u32, Option<Table>)| {
            let p = plan(&t.0, o.as_ref())?;
            let filled = get::<bool>(o.as_ref(), "filled")?.unwrap_or(false);
            let px = sh::ellipse(Rect::new(x, y, w, h), filled);
            draw(&t.0, &p, "ellipse", &shape(px, filled))
        },
    );
    m.add_method("curve", |_, t, (pts, o): (Table, Option<Table>)| {
        let q = points(&pts)?;
        let [a, c1, c2, b] = q[..] else {
            return Err(fail("a curve takes four points: start, two controls, end"));
        };
        let p = plan(&t.0, o.as_ref())?;
        draw(
            &t.0,
            &p,
            "curve",
            &Marks::Stamp(curve::bezier(a, c1, c2, b)),
        )
    });
    m.add_method("polygon", |_, t, (pts, o): (Table, Option<Table>)| {
        let q = points(&pts)?;
        if q.len() < 3 {
            return Err(fail("a polygon takes at least three points"));
        }
        let p = plan(&t.0, o.as_ref())?;
        let filled = get::<bool>(o.as_ref(), "filled")?.unwrap_or(false);
        draw(
            &t.0,
            &p,
            "polygon",
            &shape(polygon::polygon(&q, filled), filled),
        )
    });
    m.add_method("fill", |_, t, (x, y, o): (i32, i32, Option<Table>)| {
        let p = plan(&t.0, o.as_ref())?;
        let area = xd_art_paint::fill::Area {
            tolerance: u8::try_from(get::<i64>(o.as_ref(), "tolerance")?.unwrap_or(0))
                .map_err(|_| fail("tolerance runs from 0 to 255"))?,
            contiguous: get::<bool>(o.as_ref(), "contiguous")?.unwrap_or(true),
            ..xd_art_paint::fill::Area::default()
        };
        let px = {
            let c = t.0.borrow();
            xd_art_paint::fill::region(&c.sprite, p.layer, p.frame, (x, y), area)
        };
        draw(&t.0, &p, "fill", &Marks::Pixels(px))
    });
    m.add_method("spray", |_, t, (pts, o): (Table, Option<Table>)| {
        let p = plan(&t.0, o.as_ref())?;
        let radius = get::<u32>(o.as_ref(), "radius")?.unwrap_or(8).clamp(1, 256);
        let density = get::<u32>(o.as_ref(), "density")?
            .unwrap_or(20)
            .clamp(1, 100);
        let seed = get::<u64>(o.as_ref(), "seed")?.unwrap_or(0);
        let mut spray = xd_art_paint::spray::Spray::new(radius, density, Some(seed));
        let mut px = Vec::new();
        for q in points(&pts)? {
            px.extend(spray.dab(q));
        }
        draw(&t.0, &p, "spray", &Marks::Pixels(px))
    });
    m.add_method(
        "text",
        |_, t, (text, x, y, o): (String, i32, i32, Option<Table>)| {
            let p = plan(&t.0, o.as_ref())?;
            let laid = match get::<String>(o.as_ref(), "font")? {
                None => xd_art_paint::text::lay_out(&xd_art_paint::text::builtin(), &text),
                Some(family) => {
                    let style = get::<String>(o.as_ref(), "style")?;
                    let size = get::<u32>(o.as_ref(), "size")?.unwrap_or(16);
                    let fonts = xd_art_paint::fonts::system();
                    let face = fonts
                        .find(&family, style.as_deref().unwrap_or("regular"))
                        .ok_or_else(|| {
                            fail(format!("no font called {family}; app.fonts() lists them"))
                        })?
                        .clone();
                    fonts.draw(&face, &text, size).map_err(fail)?
                }
            };
            let mut px = Vec::new();
            for ty in 0..laid.size.1 {
                for tx in 0..laid.size.0 {
                    if laid.at(tx, ty) {
                        px.push((x + tx as i32, y + ty as i32));
                    }
                }
            }
            draw(&t.0, &p, "text", &Marks::Pixels(px))
        },
    );
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;
    use xd_art_doc::color::pack;

    fn pixel(o: &super::super::Outcome, x: i32, y: i32) -> u32 {
        let s = &o.sprite;
        let l = s.image_layers()[1];
        let c = s.cel(l, 0).unwrap();
        s.cel_image(l, 0)
            .unwrap()
            .get(x - c.x, y - c.y)
            .unwrap_or(0)
    }

    #[test]
    fn tools_draw_through_the_engine() {
        let red = pack([255, 0, 0, 255]);
        let o = go(r"
            tools.color = color.rgba(255, 0, 0)
            tools:line(0, 0, 3, 0)
            tools:rect(0, 1, 4, 2, { filled = true, color = color.rgba(0, 0, 255) })
        ")
        .unwrap();
        assert_eq!(pixel(&o, 3, 0), red);
        assert_eq!(pixel(&o, 2, 2), pack([0, 0, 255, 255]));
        assert_eq!(o.sprite.history().done().count(), 1, "still one step");
    }

    #[test]
    fn drawing_keeps_to_the_selection() {
        let o = go(r"
            sprite.selection:rect(1, 0, 2, 3)
            tools:rect(0, 0, 4, 3, { filled = true, color = color.rgba(9, 9, 9) })
        ")
        .unwrap();
        assert_eq!(pixel(&o, 0, 0), 0);
        assert_eq!(pixel(&o, 1, 0), pack([9, 9, 9, 255]));
        assert_eq!(pixel(&o, 3, 2), 0);
    }

    #[test]
    fn the_same_call_draws_the_same_pixels() {
        let code = r"
            tools:spray({ { 2, 1 }, { 1, 2 } }, { radius = 3, density = 60, seed = 7 })
            tools:stroke({ { 0, 0 }, { 3, 2 } }, { brush = 'square', size = 1 })
            tools:text('A', 0, 0, { color = color.rgba(0, 200, 0) })
            tools:ellipse(0, 0, 4, 3)
            tools:curve({ { 0, 2 }, { 1, 0 }, { 2, 0 }, { 3, 2 } })
            tools:polygon({ { 0, 0 }, { 3, 0 }, { 1, 2 } }, { filled = true, opacity = 128 })
        ";
        let a = go(code).unwrap();
        let b = go(code).unwrap();
        let px = |o: &super::super::Outcome| -> Vec<u32> {
            (0..3)
                .flat_map(|y| (0..4).map(move |x| (x, y)))
                .map(|(x, y)| pixel(o, x, y))
                .collect()
        };
        assert_eq!(px(&a), px(&b));
        assert!(px(&a).iter().any(|&v| v != 0));
    }

    #[test]
    fn text_in_a_font_the_list_has() {
        let o = go(r"
            local fonts = app.fonts()
            assert(fonts[1].family == 'xd-art' and fonts[1].style == 'regular')
            tools:text('A', 0, 0, { font = 'xd-art' })
            -- A system font when there is one; the machine running this may have none.
            if #fonts > 1 then
              tools:text('A', 0, 0, { font = fonts[2].family, style = fonts[2].style, size = 8 })
            end
        ")
        .unwrap();
        assert!(o.sprite.cel(o.sprite.image_layers()[1], 0).is_some());
        let f = go("tools:text('A', 0, 0, { font = 'No Such Font Anywhere' })").unwrap_err();
        assert!(f.message.contains("app.fonts()"), "{}", f.message);
    }

    #[test]
    fn bad_options_are_clear_errors() {
        for (code, says) in [
            (
                "tools:line(0, 0, 1, 1, { brush = 'star' })",
                "circle, square or line",
            ),
            ("tools:line(0, 0, 1, 1, { ink = 'glow' })", "erase-only"),
            ("tools:line(0, 0, 1, 1, { size = 0 })", "brush size"),
            ("tools:curve({ { 0, 0 } })", "four points"),
            ("tools:stroke({ 1, 2 })", "points are tables"),
            (
                "sprite.layers[1].locked = true tools:line(0, 0, 1, 1, { layer = sprite.layers[1] })",
                "cannot draw",
            ),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }
}
