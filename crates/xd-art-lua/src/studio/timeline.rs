//! Tags and slices.
//!
//! - `sprite.tags`, `sprite:newTag(name, from, to)`: frame ranges, numbered from 1. A
//!   tag has `name`, `from`, `to`, `direction` (`"forward"`, `"reverse"`,
//!   `"ping-pong"`), `repeat` (0 plays it over and over) and `color`, all settable, and
//!   `tag:remove()`.
//! - `sprite.slices`, `sprite:newSlice(name, x, y, w, h)`: named rectangles. A slice has
//!   `name` (settable), `slice:bounds(frame)` (a table, at that frame or the first),
//!   `slice:setBounds(x, y, w, h, frame)` (from that frame on), and `slice:remove()`.
//!
//! Tags and slices are found by their place in the list, so after a remove, objects
//! for the ones after it point one further on; take `sprite.tags` again after removing.

use mlua::{Lua, UserData, UserDataFields, UserDataMethods, Value};
use xd_art_doc::image::Rect;
use xd_art_doc::slice::Key;
use xd_art_doc::tag::{Direction, Tag};

use super::color::{color_of, number};
use super::{Shared, fail};

/// A tag, by its place.
#[derive(Clone)]
pub struct LTag(pub Shared, pub usize);

/// A slice, by its place.
#[derive(Clone)]
pub struct LSlice(pub Shared, pub usize);

/// A frame number from 1, as an index, checked against the sprite.
fn frame_index(ctx: &Shared, n: i64) -> mlua::Result<usize> {
    let count = ctx.borrow().sprite.frame_count();
    usize::try_from(n - 1)
        .ok()
        .filter(|&i| i < count)
        .ok_or_else(|| fail(format!("no frame {n} (the sprite has {count})")))
}

impl LTag {
    fn get(&self) -> mlua::Result<Tag> {
        self.0
            .borrow()
            .sprite
            .tags()
            .get(self.1)
            .cloned()
            .ok_or_else(|| fail("that tag is gone"))
    }

    fn edit(&self, f: impl FnOnce(&mut Tag)) -> mlua::Result<()> {
        let mut t = self.get()?;
        f(&mut t);
        self.0
            .borrow_mut()
            .sprite
            .set_tag(self.1, t)
            .map_err(|e| fail(format!("cannot change the tag: {e}")))
    }
}

impl UserData for LTag {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("name", |_, t| Ok(t.get()?.name));
        f.add_field_method_set("name", |_, t, v: String| t.edit(|x| x.name = v));
        f.add_field_method_get("from", |_, t| Ok(t.get()?.from + 1));
        f.add_field_method_set("from", |_, t, v: i64| {
            let i = frame_index(&t.0, v)?;
            t.edit(|x| x.from = i)
        });
        f.add_field_method_get("to", |_, t| Ok(t.get()?.to + 1));
        f.add_field_method_set("to", |_, t, v: i64| {
            let i = frame_index(&t.0, v)?;
            t.edit(|x| x.to = i)
        });
        f.add_field_method_get("direction", |_, t| Ok(t.get()?.direction.name()));
        f.add_field_method_set("direction", |_, t, v: String| {
            let d = Direction::from_name(&v)
                .ok_or_else(|| fail(format!("{v}: forward, reverse or ping-pong")))?;
            t.edit(|x| x.direction = d)
        });
        f.add_field_method_get("repeat", |_, t| Ok(t.get()?.repeat));
        f.add_field_method_set("repeat", |_, t, v: i64| {
            let r = u16::try_from(v).map_err(|_| fail("repeat runs from 0 to 65535"))?;
            t.edit(|x| x.repeat = r)
        });
        f.add_field_method_get("color", |_, t| {
            let [r, g, b] = t.get()?.color;
            Ok(number([r, g, b, 255]))
        });
        f.add_field_method_set("color", |_, t, v: i64| {
            let [r, g, b, _] = color_of(v)?;
            t.edit(|x| x.color = [r, g, b])
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("remove", |_, t, ()| {
            t.get()?;
            t.0.borrow_mut().sprite.remove_tag(t.1);
            Ok(())
        });
    }
}

impl LSlice {
    fn with<R>(&self, f: impl FnOnce(&xd_art_doc::slice::Slice) -> R) -> mlua::Result<R> {
        let c = self.0.borrow();
        c.sprite
            .slices()
            .get(self.1)
            .map(f)
            .ok_or_else(|| fail("that slice is gone"))
    }
}

impl UserData for LSlice {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("name", |_, s| s.with(|x| x.name.clone()));
        f.add_field_method_set("name", |_, s, v: String| {
            s.with(|_| ())?;
            s.0.borrow_mut()
                .sprite
                .rename_slice(s.1, &v)
                .map_err(|e| fail(format!("cannot rename the slice: {e}")))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("bounds", |lua, s, frame: Option<i64>| {
            let f = match frame {
                Some(n) => frame_index(&s.0, n)?,
                None => 0,
            };
            let r = s.with(|x| x.at(f).map(|k| k.bounds))?;
            let Some(r) = r else { return Ok(None) };
            let t = lua.create_table()?;
            t.set("x", r.x)?;
            t.set("y", r.y)?;
            t.set("width", r.w)?;
            t.set("height", r.h)?;
            Ok(Some(t))
        });
        m.add_method(
            "setBounds",
            |_, s, (x, y, w, h, frame): (i32, i32, u32, u32, Option<i64>)| {
                let f = match frame {
                    Some(n) => frame_index(&s.0, n)?,
                    None => 0,
                };
                let old = s.with(|x| x.at(f).copied())?;
                let key = Key {
                    frame: f,
                    bounds: Rect::new(x, y, w, h),
                    center: old.and_then(|k| k.center),
                    pivot: old.and_then(|k| k.pivot),
                };
                s.0.borrow_mut()
                    .sprite
                    .set_slice_key(s.1, key)
                    .map_err(|e| fail(format!("cannot set the slice: {e}")))
            },
        );
        m.add_method("remove", |_, s, ()| {
            s.with(|_| ())?;
            s.0.borrow_mut().sprite.remove_slice(s.1);
            Ok(())
        });
    }
}

/// The sprite's tags as a list.
pub fn tags(lua: &Lua, ctx: &Shared) -> mlua::Result<mlua::Table> {
    let n = ctx.borrow().sprite.tags().len();
    lua.create_sequence_from((0..n).map(|i| LTag(ctx.clone(), i)))
}

/// The sprite's slices as a list.
pub fn slices(lua: &Lua, ctx: &Shared) -> mlua::Result<mlua::Table> {
    let n = ctx.borrow().sprite.slices().len();
    lua.create_sequence_from((0..n).map(|i| LSlice(ctx.clone(), i)))
}

/// A new tag over frames `from` to `to`, from 1.
pub fn new_tag(ctx: &Shared, name: String, from: i64, to: i64) -> mlua::Result<LTag> {
    let (a, b) = (frame_index(ctx, from)?, frame_index(ctx, to)?);
    let tag = Tag {
        name,
        from: a,
        to: b,
        color: [0, 0, 0],
        direction: Direction::Forward,
        repeat: 0,
    };
    let i = ctx
        .borrow_mut()
        .sprite
        .add_tag(tag)
        .map_err(|e| fail(format!("cannot add the tag: {e}")))?;
    Ok(LTag(ctx.clone(), i))
}

/// A new slice over a rectangle.
pub fn new_slice(ctx: &Shared, name: &str, r: Rect) -> mlua::Result<LSlice> {
    let key = Key {
        frame: 0,
        bounds: r,
        center: None,
        pivot: None,
    };
    let i = ctx
        .borrow_mut()
        .sprite
        .add_slice(name, [0, 0, 255], key)
        .map_err(|e| fail(format!("cannot add the slice: {e}")))?;
    Ok(LSlice(ctx.clone(), i))
}

/// A frame number or object from Lua, for tags made from frame objects too.
pub fn frame_number(v: &Value) -> mlua::Result<i64> {
    match v {
        Value::Integer(i) => Ok(*i),
        Value::UserData(u) => Ok(u.borrow::<super::doc::LFrame>()?.1 as i64 + 1),
        _ => Err(fail("a frame or a frame number from 1 was expected")),
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;

    #[test]
    fn tags_and_slices_from_a_script() {
        let o = go(r"
            local t = sprite:newTag('walk', 1, 2)
            t.direction = 'ping-pong'
            t['repeat'] = 3
            t.color = color.rgba(255, 0, 0)
            assert(#sprite.tags == 1 and sprite.tags[1].to == 2 and t.direction == 'ping-pong')
            local s = sprite:newSlice('head', 0, 0, 2, 2)
            s:setBounds(1, 1, 2, 2, 2)
            assert(s:bounds(1).x == 0 and s:bounds(2).x == 1)
            s.name = 'face'
            assert(sprite.slices[1].name == 'face')
            sprite:newTag('blink', sprite.frames[2], sprite.frames[2]):remove()
            print(#sprite.tags, #sprite.slices)
        ")
        .unwrap();
        assert_eq!(o.log, ["1\t1"]);
        let t = &o.sprite.tags()[0];
        assert_eq!((t.repeat, t.color), (3, [255, 0, 0]));
        for (code, says) in [
            ("sprite:newTag('x', 1, 9)", "no frame 9"),
            ("sprite:newTag('x', 1, 1).direction = 'up'", "ping-pong"),
            (
                "local s = sprite:newSlice('a', 0, 0, 1, 1) s:remove() s.name = 'b'",
                "gone",
            ),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }
}
