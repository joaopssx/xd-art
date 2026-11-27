//! Colors, the palette, the selection and the tool colors.
//!
//! - `color.rgba(r, g, b, a)` packs a color into one number (`a` defaults to 255),
//!   `color.unpack(c)` gives a table with `r`, `g`, `b`, `a`, and `color.hex("#rrggbb")`
//!   reads a hex color. Colors are passed to and from the API as these numbers.
//! - `sprite.palette`: `#palette` colors, `palette:get(i)`, `palette:set(i, c)`,
//!   `palette:add(c)` (returns its index), `palette:remove(i)`, and `transparent` (the
//!   transparent index or `nil`, settable), indexes from 1.
//! - `sprite.selection`: `bounds` (a table, or `nil` when nothing is selected),
//!   `selection:contains(x, y)`, `selection:all()`, `selection:none()`,
//!   `selection:invert()`, and `selection:rect(x, y, width, height, how)` with `how`
//!   one of `"replace"` (the default), `"add"`, `"subtract"`, `"intersect"`.
//! - `tools.color` and `tools.background`: the colors drawing uses, and
//!   `tools.brushSize`, all settable.

use mlua::{Lua, UserData, UserDataFields, UserDataMethods};
use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::Rect;
use xd_art_doc::selection::{Mask, Op};

use super::{Shared, fail};

/// A packed color from Lua: a number in `0..=0xffffffff`.
pub fn color_of(v: i64) -> mlua::Result<Rgba> {
    u32::try_from(v)
        .map(unpack)
        .map_err(|_| fail("a color is a number made by color.rgba"))
}

/// A color as the number Lua gets.
#[must_use]
pub fn number(c: Rgba) -> i64 {
    i64::from(pack(c))
}

/// Puts the `color` table in `lua`.
pub fn install(lua: &Lua) -> mlua::Result<()> {
    let t = lua.create_table()?;
    t.set(
        "rgba",
        lua.create_function(|_, (r, g, b, a): (i64, i64, i64, Option<i64>)| {
            let ch = |v: i64| u8::try_from(v).map_err(|_| fail("a channel runs from 0 to 255"));
            Ok(number([ch(r)?, ch(g)?, ch(b)?, ch(a.unwrap_or(255))?]))
        })?,
    )?;
    t.set(
        "unpack",
        lua.create_function(|lua, c: i64| {
            let [r, g, b, a] = color_of(c)?;
            let t = lua.create_table()?;
            t.set("r", r)?;
            t.set("g", g)?;
            t.set("b", b)?;
            t.set("a", a)?;
            Ok(t)
        })?,
    )?;
    t.set(
        "hex",
        lua.create_function(|_, h: String| {
            let s = h.trim().trim_start_matches('#');
            let v = (s.len() == 6)
                .then(|| u32::from_str_radix(s, 16).ok())
                .flatten()
                .ok_or_else(|| fail(format!("{h} is not #rrggbb")))?;
            let [b, g, r, _] = v.to_le_bytes();
            Ok(number([r, g, b, 255]))
        })?,
    )?;
    lua.globals().set("color", t)
}

/// The palette.
#[derive(Clone)]
pub struct LPalette(pub Shared);

/// A palette index from 1, checked against the palette.
fn index(p: &LPalette, i: i64) -> mlua::Result<usize> {
    let n = p.0.borrow().sprite.palette().len();
    usize::try_from(i - 1)
        .ok()
        .filter(|&i| i < n)
        .ok_or_else(|| fail(format!("no palette color {i} (the palette has {n})")))
}

impl UserData for LPalette {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("transparent", |_, p| {
            Ok(p.0
                .borrow()
                .sprite
                .palette()
                .transparent()
                .map(|t| i64::from(t) + 1))
        });
        f.add_field_method_set("transparent", |_, p, v: Option<i64>| {
            let t = match v {
                Some(i) => Some(index(p, i)? as u8),
                None => None,
            };
            p.0.borrow_mut().sprite.set_transparent(t);
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_meta_method("__len", |_, p, ()| Ok(p.0.borrow().sprite.palette().len()));
        m.add_method("get", |_, p, i: i64| {
            let i = index(p, i)?;
            Ok(number(p.0.borrow().sprite.palette().get(i)))
        });
        m.add_method("set", |_, p, (i, c): (i64, i64)| {
            let i = index(p, i)?;
            let c = color_of(c)?;
            p.0.borrow_mut().sprite.set_palette_color(i, c);
            Ok(())
        });
        m.add_method("add", |_, p, c: i64| {
            let c = color_of(c)?;
            let mut x = p.0.borrow_mut();
            let at = x.sprite.palette().len();
            x.sprite
                .palette_insert(at, c)
                .map(|i| i64::from(i) + 1)
                .map_err(fail)
        });
        m.add_method("remove", |_, p, i: i64| {
            let i = index(p, i)?;
            p.0.borrow_mut().sprite.palette_remove(i).map_err(fail)
        });
    }
}

/// The selection.
#[derive(Clone)]
pub struct LSelection(pub Shared);

impl UserData for LSelection {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("bounds", |lua, s| {
            let Some(r) = s.0.borrow().sprite.selection().and_then(Mask::bounds) else {
                return Ok(None);
            };
            let t = lua.create_table()?;
            t.set("x", r.x)?;
            t.set("y", r.y)?;
            t.set("width", r.w)?;
            t.set("height", r.h)?;
            Ok(Some(t))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("contains", |_, s, (x, y): (i32, i32)| {
            Ok(s.0
                .borrow()
                .sprite
                .selection()
                .is_some_and(|m| m.contains(x, y)))
        });
        m.add_method("all", |_, s, ()| {
            let mut c = s.0.borrow_mut();
            let (w, h) = c.sprite.size();
            c.sprite
                .select(&Mask::full(w, h), Op::Replace)
                .map_err(fail)
        });
        m.add_method("none", |_, s, ()| {
            s.0.borrow_mut().sprite.deselect();
            Ok(())
        });
        m.add_method("invert", |_, s, ()| {
            s.0.borrow_mut().sprite.invert_selection();
            Ok(())
        });
        m.add_method(
            "rect",
            |_, s, (x, y, w, h, how): (i32, i32, u32, u32, Option<String>)| {
                let op = match how.as_deref().unwrap_or("replace") {
                    "replace" => Op::Replace,
                    "add" => Op::Add,
                    "subtract" => Op::Subtract,
                    "intersect" => Op::Intersect,
                    other => {
                        return Err(fail(format!(
                            "{other}: replace, add, subtract or intersect"
                        )));
                    }
                };
                let mut c = s.0.borrow_mut();
                let (sw, sh) = c.sprite.size();
                c.sprite
                    .select(&Mask::rect(sw, sh, Rect::new(x, y, w, h)), op)
                    .map_err(fail)
            },
        );
    }
}

/// The tool colors and brush size.
#[derive(Clone)]
pub struct LTools(pub Shared);

impl UserData for LTools {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        super::draw::methods(m);
        super::masks::methods(m);
    }

    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("color", |_, t| Ok(number(t.0.borrow().fg)));
        f.add_field_method_set("color", |_, t, c: i64| {
            t.0.borrow_mut().fg = color_of(c)?;
            Ok(())
        });
        f.add_field_method_get("background", |_, t| Ok(number(t.0.borrow().bg)));
        f.add_field_method_set("background", |_, t, c: i64| {
            t.0.borrow_mut().bg = color_of(c)?;
            Ok(())
        });
        f.add_field_method_get("brushSize", |_, t| Ok(t.0.borrow().brush));
        f.add_field_method_set("brushSize", |_, t, v: i64| {
            let max = i64::from(xd_art_paint::brush::MAX_SIZE);
            if !(1..=max).contains(&v) {
                return Err(fail(format!("a brush size runs from 1 to {max}")));
            }
            t.0.borrow_mut().brush = v as u32;
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;

    #[test]
    fn colors_pack_and_unpack() {
        let o = go(r##"
            local c = color.rgba(10, 20, 30)
            local t = color.unpack(c)
            assert(t.r == 10 and t.g == 20 and t.b == 30 and t.a == 255)
            assert(color.hex("#0a141e") == c)
            print(color.unpack(color.rgba(1, 2, 3, 4)).a)
        "##)
        .unwrap();
        assert_eq!(o.log, ["4"]);
        assert!(
            go("color.rgba(300, 0, 0)")
                .unwrap_err()
                .message
                .contains("0 to 255")
        );
        assert!(
            go("color.hex('red')")
                .unwrap_err()
                .message
                .contains("#rrggbb")
        );
    }

    #[test]
    fn palette_selection_and_tools() {
        let o = go(r#"
            local p = sprite.palette
            local n = #p
            local i = p:add(color.rgba(9, 8, 7))
            assert(i == n + 1 and p:get(i) == color.rgba(9, 8, 7))
            p:set(i, color.rgba(1, 1, 1))
            sprite.selection:rect(1, 0, 2, 2)
            local b = sprite.selection.bounds
            assert(b.x == 1 and b.width == 2 and sprite.selection:contains(2, 1))
            sprite.selection:rect(1, 0, 1, 2, "subtract")
            assert(not sprite.selection:contains(1, 0))
            sprite.selection:none()
            assert(sprite.selection.bounds == nil)
            tools.color = color.rgba(200, 0, 0)
            tools.brushSize = 3
            print(#p, tools.brushSize)
        "#)
        .unwrap();
        let n = o.sprite.palette().len();
        assert_eq!(o.log, [format!("{n}\t3")]);
        assert_eq!(o.sprite.palette().get(n - 1), [1, 1, 1, 255]);
        assert!(
            go("tools.brushSize = 0")
                .unwrap_err()
                .message
                .contains("brush size")
        );
        assert!(
            go("sprite.palette:get(999)")
                .unwrap_err()
                .message
                .contains("no palette color 999")
        );
        assert!(
            go("sprite.selection:rect(0,0,1,1,'xor')")
                .unwrap_err()
                .message
                .contains("xor")
        );
    }
}
