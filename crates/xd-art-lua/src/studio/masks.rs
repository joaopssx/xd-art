//! Selecting from scripts, with Studio's selection tools, and the masks they make.
//!
//! - `tools:selectRect(x, y, w, h, opts)`, `tools:selectEllipse(x, y, w, h, opts)`,
//!   `tools:lasso(points, opts)` (the path closed into a shape, like the lasso tool),
//!   `tools:wand(x, y, opts)` (with `tolerance`, `contiguous`, `layer`, `frame`) and
//!   `tools:selectColor(c, opts)` (every pixel of the layer with that color).
//! - Each returns the mask it made and, unless `opts.apply` is `false`, also changes the
//!   selection with it, the way `opts.how` says: `"replace"` (the default), `"add"`,
//!   `"subtract"` or `"intersect"`.
//! - A mask has `width`, `height`, `count` (pixels in it), `bounds` (a table or `nil`),
//!   `mask:contains(x, y)`, `mask:get(x, y)` (0 to 255, for soft edges) and
//!   `mask:select(how)`.

use mlua::{Table, UserData, UserDataFields, UserDataMethods, Value};
use xd_art_doc::image::Rect;
use xd_art_doc::selection::{Mask, Op};
use xd_art_doc::sprite::from_rgba;

use super::color::color_of;
use super::draw::{plan, points};
use super::{Shared, fail};

/// A mask a script holds.
#[derive(Clone)]
pub struct LMask(pub Shared, pub Mask);

/// The way `how` names, `"replace"` when it is `None`.
pub fn op_of(how: Option<&str>) -> mlua::Result<Op> {
    match how.unwrap_or("replace") {
        "replace" => Ok(Op::Replace),
        "add" => Ok(Op::Add),
        "subtract" => Ok(Op::Subtract),
        "intersect" => Ok(Op::Intersect),
        other => Err(fail(format!(
            "{other}: replace, add, subtract or intersect"
        ))),
    }
}

/// Hands `m` back, changing the selection with it unless `o.apply` is `false`.
fn finish(ctx: &Shared, m: Mask, o: Option<&Table>) -> mlua::Result<LMask> {
    let apply = match o {
        Some(t) => t.get::<Option<bool>>("apply")?.unwrap_or(true),
        None => true,
    };
    if apply {
        let how = match o {
            Some(t) => t.get::<Option<String>>("how")?,
            None => None,
        };
        let op = op_of(how.as_deref())?;
        ctx.borrow_mut().sprite.select(&m, op).map_err(fail)?;
    }
    Ok(LMask(ctx.clone(), m))
}

impl UserData for LMask {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("width", |_, m| Ok(m.1.size().0));
        f.add_field_method_get("height", |_, m| Ok(m.1.size().1));
        f.add_field_method_get("count", |_, m| Ok(m.1.count()));
        f.add_field_method_get("bounds", |lua, m| {
            let Some(r) = m.1.bounds() else {
                return Ok(Value::Nil);
            };
            let t = lua.create_table()?;
            t.set("x", r.x)?;
            t.set("y", r.y)?;
            t.set("width", r.w)?;
            t.set("height", r.h)?;
            Ok(Value::Table(t))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("contains", |_, m, (x, y): (i32, i32)| {
            Ok(m.1.contains(x, y))
        });
        m.add_method("get", |_, m, (x, y): (i32, i32)| Ok(m.1.get(x, y)));
        m.add_method("select", |_, m, how: Option<String>| {
            let op = op_of(how.as_deref())?;
            m.0.borrow_mut().sprite.select(&m.1, op).map_err(fail)
        });
    }
}

/// Adds the selection methods to the `tools` object.
pub fn methods<M: UserDataMethods<super::color::LTools>>(m: &mut M) {
    use xd_art_paint::select;
    m.add_method(
        "selectRect",
        |_, t, (x, y, w, h, o): (i32, i32, u32, u32, Option<Table>)| {
            let mask = select::rect(&t.0.borrow().sprite, Rect::new(x, y, w, h));
            finish(&t.0, mask, o.as_ref())
        },
    );
    m.add_method(
        "selectEllipse",
        |_, t, (x, y, w, h, o): (i32, i32, u32, u32, Option<Table>)| {
            let mask = select::ellipse(&t.0.borrow().sprite, Rect::new(x, y, w, h));
            finish(&t.0, mask, o.as_ref())
        },
    );
    m.add_method("lasso", |_, t, (pts, o): (Table, Option<Table>)| {
        let q = points(&pts)?;
        if q.len() < 3 {
            return Err(fail("a lasso needs at least three points"));
        }
        let mask = select::polygon(&t.0.borrow().sprite, &q);
        finish(&t.0, mask, o.as_ref())
    });
    m.add_method("wand", |_, t, (x, y, o): (i32, i32, Option<Table>)| {
        let p = plan(&t.0, o.as_ref())?;
        let get = |k: &str| -> mlua::Result<Option<i64>> {
            o.as_ref().map_or(Ok(None), |t| t.get::<Option<i64>>(k))
        };
        let area = xd_art_paint::fill::Area {
            tolerance: u8::try_from(get("tolerance")?.unwrap_or(0))
                .map_err(|_| fail("tolerance runs from 0 to 255"))?,
            contiguous: o
                .as_ref()
                .map_or(Ok(None), |t| t.get::<Option<bool>>("contiguous"))?
                .unwrap_or(true),
            ..xd_art_paint::fill::Area::default()
        };
        let mask = select::wand(&t.0.borrow().sprite, p.layer, p.frame, (x, y), area);
        finish(&t.0, mask, o.as_ref())
    });
    m.add_method("selectColor", |_, t, (c, o): (i64, Option<Table>)| {
        let p = plan(&t.0, o.as_ref())?;
        let rgba = color_of(c)?;
        let mask = {
            let x = t.0.borrow();
            let v = from_rgba(x.sprite.mode(), x.sprite.palette(), rgba);
            select::by_color(&x.sprite, p.layer, p.frame, v)
        };
        finish(&t.0, mask, o.as_ref())
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;

    #[test]
    fn selection_tools_return_their_masks() {
        let o = go(r"
            tools:rect(0, 0, 2, 3, { filled = true, color = color.rgba(255, 0, 0) })
            local m = tools:wand(0, 0)
            assert(m.count == 6 and m.bounds.width == 2, 'the red block: ' .. m.count)
            assert(sprite.selection:contains(1, 2) and not sprite.selection:contains(2, 0))
            local e = tools:selectEllipse(0, 0, 4, 3, { apply = false })
            assert(e.count > 0 and e:contains(2, 1))
            assert(sprite.selection.bounds.width == 2, 'apply = false leaves the selection')
            e:select('add')
            assert(sprite.selection:contains(2, 1))
            tools:lasso({ { 0, 0 }, { 3, 0 }, { 3, 2 } }, { how = 'subtract' })
            local c = tools:selectColor(color.rgba(255, 0, 0), { apply = false })
            assert(c.count == 6 and c:get(0, 0) == 255 and c:get(3, 0) == 0)
            print(tools:selectRect(1, 1, 2, 2).count)
        ")
        .unwrap();
        assert_eq!(o.log, ["4"]);
        assert!(
            go("tools:lasso({ { 0, 0 }, { 1, 1 } })")
                .unwrap_err()
                .message
                .contains("three points")
        );
        assert!(
            go("tools:selectRect(0, 0, 1, 1, { how = 'xor' })")
                .unwrap_err()
                .message
                .contains("xor")
        );
    }
}
