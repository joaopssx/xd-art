//! The document objects: `sprite`, and the layers, frames and cels it hands out.
//!
//! - `sprite.width`, `sprite.height`, `sprite.mode` (`"rgba"`, `"indexed"`, `"gray"`)
//! - `sprite.layers`: every layer, groups too, bottom to top, as a list;
//!   `sprite.frames`: every frame, as a list
//! - `sprite.layer` and `sprite.frame`: the active ones, which can be set
//! - `sprite:cel(layer, frame)`: the cel there, or `nil`
//! - `sprite:newLayer(name, opts)`, `sprite:newGroup(name, opts)`: new layers, inside
//!   `opts.group` at `opts.at` (from 1 at the bottom; the top when left out);
//!   `sprite:newCel(layer, frame, image, x, y)` puts an image there as a cel
//! - `sprite:newFrame(at)`: an empty frame at place `at` (the end when left out);
//!   `sprite.tags`, `sprite.slices` and their `newTag` and `newSlice` (`timeline`)
//! - `sprite:resize(w, h)`, `sprite:canvasSize(w, h, anchor)`, `sprite:crop(x, y, w,
//!   h)`, `sprite:trim(margin)` and `sprite:setMode(mode, dither)`: document changes,
//!   each an undo step of its own inside a transaction, with the interface's limits
//! - a layer: `name`, `visible`, `locked`, `opacity` (0 to 255), `blend` (a blend mode's
//!   name, like `"multiply"`), all settable; `kind` (`"image"` or `"group"`), `parent`
//!   (a group or `nil`), `index` (its place in `sprite.layers`), `isBackground`,
//!   `children` (a group's layers, bottom to top), `layer:cel(frame)`,
//!   `layer:moveTo(at, group)`, `layer:duplicate()`, `layer:remove()`,
//!   `layer:makeBackground()`
//! - a frame: `index`, `duration` (milliseconds, settable), `frame:cel(layer)`,
//!   `frame:duplicate()`, `frame:remove()`, `frame:moveTo(at)`
//! - a cel: `layer`, `frame`, `x` and `y` (settable, they move the cel), `opacity`
//!   (settable), `bounds` (a table with `x`, `y`, `width`, `height`), `image` (a copy of
//!   its pixels; setting it puts an image there), `linked` (whether another cel shows
//!   the same image), `cel:linkTo(frame)` (the same layer in `frame` shows this image
//!   too), `cel:unlink()`, `cel:clear()`
//!
//! Objects stand for a place in the document, not a copy: a layer object reads the
//! layer as it is now, and fails clearly once the layer is gone.

use mlua::{FromLua, Lua, UserData, UserDataFields, UserDataMethods, Value};
use xd_art_doc::canvas::Anchor;
use xd_art_doc::layer::{Blend, Kind, LayerId};

use super::{Shared, fail};

/// The document.
#[derive(Clone)]
pub struct LSprite(pub Shared);

/// A layer.
#[derive(Clone)]
pub struct LLayer(pub Shared, pub LayerId);

/// A frame, numbered from 0 inside.
#[derive(Clone)]
pub struct LFrame(pub Shared, pub usize);

/// A cel: a layer in a frame.
#[derive(Clone)]
pub struct LCel(pub Shared, pub LayerId, pub usize);

/// Every layer bottom to top, groups too.
fn order(c: &super::Ctx) -> Vec<LayerId> {
    let mut v: Vec<LayerId> = c.sprite.tree().into_iter().map(|(id, _)| id).collect();
    v.reverse();
    v
}

impl FromLua for LLayer {
    fn from_lua(v: Value, _: &Lua) -> mlua::Result<Self> {
        match v {
            Value::UserData(u) => Ok(u.borrow::<Self>()?.clone()),
            _ => Err(fail("a layer was expected")),
        }
    }
}

impl FromLua for LFrame {
    fn from_lua(v: Value, _: &Lua) -> mlua::Result<Self> {
        match v {
            Value::UserData(u) => Ok(u.borrow::<Self>()?.clone()),
            _ => Err(fail("a frame was expected")),
        }
    }
}

/// A frame given as a frame object or a number from 1.
fn frame_of(v: &Value, ctx: &Shared) -> mlua::Result<usize> {
    let n = ctx.borrow().sprite.frame_count();
    let i = match v {
        Value::UserData(u) => u.borrow::<LFrame>()?.1,
        Value::Integer(i) if *i >= 1 => (*i - 1) as usize,
        Value::Number(f) if *f >= 1.0 && f.fract() == 0.0 => (*f as usize) - 1,
        _ => return Err(fail("a frame or a frame number from 1 was expected")),
    };
    if i >= n {
        return Err(fail(format!("no frame {} (the sprite has {n})", i + 1)));
    }
    Ok(i)
}

impl UserData for LSprite {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("width", |_, s| Ok(s.0.borrow().sprite.size().0));
        f.add_field_method_get("height", |_, s| Ok(s.0.borrow().sprite.size().1));
        f.add_field_method_get("mode", |_, s| Ok(s.0.borrow().sprite.mode().name()));
        f.add_field_method_get("layers", |lua, s| {
            let ids = order(&s.0.borrow());
            lua.create_sequence_from(ids.into_iter().map(|id| LLayer(s.0.clone(), id)))
        });
        f.add_field_method_get("frames", |lua, s| {
            let n = s.0.borrow().sprite.frame_count();
            lua.create_sequence_from((0..n).map(|i| LFrame(s.0.clone(), i)))
        });
        f.add_field_method_get("layer", |_, s| {
            Ok(s.0.borrow().layer.map(|id| LLayer(s.0.clone(), id)))
        });
        f.add_field_method_set("layer", |_, s, l: LLayer| {
            let mut c = s.0.borrow_mut();
            if c.sprite.layer(l.1).is_none() {
                return Err(fail("that layer is gone"));
            }
            c.layer = Some(l.1);
            Ok(())
        });
        f.add_field_method_get("frame", |_, s| Ok(LFrame(s.0.clone(), s.0.borrow().frame)));
        f.add_field_method_get("palette", |_, s| Ok(super::color::LPalette(s.0.clone())));
        f.add_field_method_get("tags", |lua, s| super::timeline::tags(lua, &s.0));
        f.add_field_method_get("slices", |lua, s| super::timeline::slices(lua, &s.0));
        f.add_field_method_get("selection", |_, s| {
            Ok(super::color::LSelection(s.0.clone()))
        });
        f.add_field_method_set("frame", |_, s, v: Value| {
            let i = frame_of(&v, &s.0)?;
            s.0.borrow_mut().frame = i;
            Ok(())
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("cel", |_, s, (l, f): (LLayer, Value)| {
            let i = frame_of(&f, &s.0)?;
            Ok(s.0
                .borrow()
                .sprite
                .cel(l.1, i)
                .map(|_| LCel(s.0.clone(), l.1, i)))
        });
        m.add_method(
            "newLayer",
            |_, s, (name, o): (String, Option<mlua::Table>)| s.new_layer(&name, o.as_ref(), false),
        );
        m.add_method(
            "newGroup",
            |_, s, (name, o): (String, Option<mlua::Table>)| s.new_layer(&name, o.as_ref(), true),
        );
        m.add_method(
            "newCel",
            |_,
             s,
             (l, f, img, x, y): (
                LLayer,
                Value,
                super::image::LImage,
                Option<i32>,
                Option<i32>,
            )| {
                let i = frame_of(&f, &s.0)?;
                let img = img.1.borrow().clone();
                let mut c = s.0.borrow_mut();
                if img.mode() != c.sprite.mode() {
                    return Err(fail(
                        "the image is not in the sprite's mode; convert it first",
                    ));
                }
                c.sprite
                    .put_cel(l.1, i, img, (x.unwrap_or(0), y.unwrap_or(0)), 255)
                    .map_err(|e| fail(format!("cannot put that cel: {e}")))?;
                drop(c);
                Ok(LCel(s.0.clone(), l.1, i))
            },
        );
        m.add_method("newFrame", |_, s, at: Option<i64>| {
            let n = s.0.borrow().sprite.frame_count();
            let at = match at {
                None => n,
                Some(i) if (1..=n as i64 + 1).contains(&i) => (i - 1) as usize,
                Some(i) => return Err(fail(format!("no place {i} for a frame (1 to {})", n + 1))),
            };
            let i = s.0.borrow_mut().sprite.add_frame(at);
            Ok(LFrame(s.0.clone(), i))
        });
        m.add_method("newTag", |_, s, (name, a, b): (String, Value, Value)| {
            let (a, b) = (
                super::timeline::frame_number(&a)?,
                super::timeline::frame_number(&b)?,
            );
            super::timeline::new_tag(&s.0, name, a, b)
        });
        m.add_method(
            "newSlice",
            |_, s, (name, x, y, w, h): (String, i32, i32, u32, u32)| {
                super::timeline::new_slice(&s.0, &name, xd_art_doc::image::Rect::new(x, y, w, h))
            },
        );
        m.add_method("save", |_, s, ()| super::files::save_here(&s.0));
        m.add_method(
            "exportSheet",
            |_, s, (path, o): (String, Option<mlua::Table>)| {
                super::files::export_sheet(&s.0, &path, o)
            },
        );
        m.add_method(
            "saveAs",
            |_, s, (path, o): (String, Option<mlua::Table>)| {
                super::files::save(&s.0, &path, o, true)
            },
        );
        m.add_method(
            "saveCopy",
            |_, s, (path, o): (String, Option<mlua::Table>)| {
                super::files::save(&s.0, &path, o, false)
            },
        );
        m.add_method("resize", |_, s, (w, h): (u32, u32)| {
            xd_art_paint::scale::resize_sprite(&mut s.0.borrow_mut().sprite, w, h)
                .map_err(|e| fail(format!("cannot resize to {w}x{h}: {e}")))
        });
        m.add_method(
            "canvasSize",
            |_, s, (w, h, anchor): (u32, u32, Option<String>)| {
                let a = anchor_of(anchor.as_deref().unwrap_or("center"))?;
                s.0.borrow_mut()
                    .sprite
                    .resize_canvas(w, h, a)
                    .map_err(|e| fail(format!("cannot make the canvas {w}x{h}: {e}")))
            },
        );
        m.add_method("crop", |_, s, (x, y, w, h): (i32, i32, u32, u32)| {
            s.0.borrow_mut()
                .sprite
                .crop(xd_art_doc::image::Rect::new(x, y, w, h))
                .map_err(|e| fail(format!("cannot crop to {w}x{h}: {e}")))
        });
        m.add_method("trim", |_, s, margin: Option<u32>| {
            s.0.borrow_mut()
                .sprite
                .trim_with_margin(margin.unwrap_or(0))
                .map_err(fail)
        });
        m.add_method("setMode", |_, s, (mode, dither): (String, Option<u8>)| {
            let mode = super::image::mode_of(&mode)?;
            let mut c = s.0.borrow_mut();
            match dither {
                Some(d) if d > 0 => c.sprite.set_mode_dithered(mode, d.min(100)),
                _ => c.sprite.set_mode(mode),
            }
            .map_err(|e| fail(format!("cannot change to {}: {e}", mode.name())))
        });
        m.add_meta_method("__tostring", |_, s, ()| {
            let c = s.0.borrow();
            let (w, h) = c.sprite.size();
            Ok(format!("sprite {w}x{h} {}", c.sprite.mode().name()))
        });
    }
}

impl LSprite {
    /// A new layer or group called `name`, placed by `o`.
    fn new_layer(&self, name: &str, o: Option<&mlua::Table>, group: bool) -> mlua::Result<LLayer> {
        let (parent, at) = place(o)?;
        let mut c = self.0.borrow_mut();
        let id = if group {
            c.sprite.add_group(name, parent, at)
        } else {
            c.sprite.add_layer(name, parent, at)
        }
        .map_err(fail)?;
        Ok(LLayer(self.0.clone(), id))
    }
}

/// Where `opts.group` and `opts.at` (from 1) put a layer: its group and place there.
fn place(o: Option<&mlua::Table>) -> mlua::Result<(Option<LayerId>, usize)> {
    let parent = match o
        .map(|t| t.get::<Option<mlua::AnyUserData>>("group"))
        .transpose()?
    {
        Some(Some(u)) => {
            let g = u.borrow::<LLayer>()?.clone();
            if !g.get(xd_art_doc::layer::Layer::is_group)? {
                return Err(fail("that layer is not a group"));
            }
            Some(g.1)
        }
        _ => None,
    };
    let at = match o.map(|t| t.get::<Option<i64>>("at")).transpose()?.flatten() {
        None => usize::MAX,
        Some(i) if i >= 1 => (i - 1) as usize,
        Some(_) => return Err(fail("a place among layers counts from 1")),
    };
    Ok((parent, at))
}

impl LLayer {
    /// The layer, or an error when it is gone.
    fn get<R>(&self, f: impl FnOnce(&xd_art_doc::layer::Layer) -> R) -> mlua::Result<R> {
        let c = self.0.borrow();
        c.sprite
            .layer(self.1)
            .map(f)
            .ok_or_else(|| fail("that layer is gone"))
    }

    /// Changes the layer's visibility, lock, opacity or blend mode.
    fn set(
        &self,
        visible: Option<bool>,
        locked: Option<bool>,
        opacity: Option<u8>,
        blend: Option<Blend>,
    ) -> mlua::Result<()> {
        self.0
            .borrow_mut()
            .sprite
            .set_layer(self.1, visible, locked, opacity, blend)
            .map_err(fail)
    }
}

impl UserData for LLayer {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("name", |_, l| l.get(|x| x.name.clone()));
        f.add_field_method_set("name", |_, l, v: String| {
            l.0.borrow_mut().sprite.rename_layer(l.1, &v).map_err(fail)
        });
        f.add_field_method_get("visible", |_, l| l.get(|x| x.visible));
        f.add_field_method_set("visible", |_, l, v: bool| l.set(Some(v), None, None, None));
        f.add_field_method_get("locked", |_, l| l.get(|x| x.locked));
        f.add_field_method_set("locked", |_, l, v: bool| l.set(None, Some(v), None, None));
        f.add_field_method_get("opacity", |_, l| l.get(|x| x.opacity));
        f.add_field_method_set("opacity", |_, l, v: i64| {
            let v = u8::try_from(v).map_err(|_| fail("opacity runs from 0 to 255"))?;
            l.set(None, None, Some(v), None)
        });
        f.add_field_method_get("blend", |_, l| l.get(|x| x.blend.name()));
        f.add_field_method_set("blend", |_, l, v: String| {
            let b =
                Blend::from_name(&v).ok_or_else(|| fail(format!("no blend mode called {v}")))?;
            l.set(None, None, None, Some(b))
        });
        f.add_field_method_get("kind", |_, l| {
            l.get(|x| match x.kind {
                Kind::Image => "image",
                Kind::Group(_) => "group",
            })
        });
        f.add_field_method_get("parent", |_, l| {
            let p = l.get(|x| x.parent)?;
            Ok(p.map(|p| LLayer(l.0.clone(), p)))
        });
        f.add_field_method_get("isBackground", |_, l| l.get(|x| x.background));
        f.add_field_method_get("children", |lua, l| {
            l.get(|_| ())?;
            let kids = l.0.borrow().sprite.children(Some(l.1)).to_vec();
            lua.create_sequence_from(kids.into_iter().map(|id| LLayer(l.0.clone(), id)))
        });
        f.add_field_method_get("index", |_, l| {
            l.get(|_| ())?;
            let at = order(&l.0.borrow()).iter().position(|&i| i == l.1);
            Ok(at.map(|i| i + 1))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("cel", |_, l, f: Value| {
            let i = frame_of(&f, &l.0)?;
            Ok(l.0
                .borrow()
                .sprite
                .cel(l.1, i)
                .map(|_| LCel(l.0.clone(), l.1, i)))
        });
        m.add_method("moveTo", |_, l, (at, group): (i64, Option<LLayer>)| {
            let at =
                usize::try_from(at - 1).map_err(|_| fail("a place among layers counts from 1"))?;
            l.0.borrow_mut()
                .sprite
                .move_layer(l.1, group.map(|g| g.1), at)
                .map_err(|e| fail(format!("cannot move the layer there: {e}")))
        });
        m.add_method("duplicate", |_, l, ()| {
            let id = l.0.borrow_mut().sprite.duplicate_layer(l.1).map_err(fail)?;
            Ok(LLayer(l.0.clone(), id))
        });
        m.add_method("remove", |_, l, ()| {
            let mut c = l.0.borrow_mut();
            c.sprite
                .remove_layer(l.1)
                .map_err(|e| fail(format!("cannot remove the layer: {e}")))?;
            if c.layer.is_some_and(|a| c.sprite.layer(a).is_none()) {
                c.layer = c.sprite.image_layers().last().copied();
            }
            Ok(())
        });
        m.add_method("makeBackground", |_, l, ()| {
            l.0.borrow_mut().sprite.make_background(l.1).map_err(fail)
        });
        m.add_meta_method("__eq", |_, a, b: LLayer| Ok(a.1 == b.1));
        m.add_meta_method("__tostring", |_, l, ()| {
            l.get(|x| format!("layer {}", x.name))
        });
    }
}

impl UserData for LFrame {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("index", |_, fr| Ok(fr.1 + 1));
        f.add_field_method_get("duration", |_, fr| {
            let c = fr.0.borrow();
            c.sprite
                .frames()
                .get(fr.1)
                .map(|x| x.duration)
                .ok_or_else(|| fail("that frame is gone"))
        });
        f.add_field_method_set("duration", |_, fr, ms: i64| {
            let ms = u16::try_from(ms)
                .ok()
                .filter(|&m| m > 0)
                .ok_or_else(|| fail("a duration runs from 1 to 65535 milliseconds"))?;
            fr.0.borrow_mut()
                .sprite
                .set_duration(fr.1..=fr.1, ms)
                .map_err(fail)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("cel", |_, fr, l: LLayer| {
            Ok(fr
                .0
                .borrow()
                .sprite
                .cel(l.1, fr.1)
                .map(|_| LCel(fr.0.clone(), l.1, fr.1)))
        });
        m.add_method("duplicate", |_, fr, ()| {
            let i =
                fr.0.borrow_mut()
                    .sprite
                    .duplicate_frame(fr.1)
                    .map_err(fail)?;
            Ok(LFrame(fr.0.clone(), i))
        });
        m.add_method("remove", |_, fr, ()| {
            let mut c = fr.0.borrow_mut();
            c.sprite
                .remove_frame(fr.1)
                .map_err(|e| fail(format!("cannot remove the frame: {e}")))?;
            c.frame = c.frame.min(c.sprite.frame_count() - 1);
            Ok(())
        });
        m.add_method("moveTo", |_, fr, at: Value| {
            let to = frame_of(&at, &fr.0)?;
            fr.0.borrow_mut().sprite.move_frame(fr.1, to).map_err(fail)
        });
        m.add_meta_method("__eq", |_, a, b: LFrame| Ok(a.1 == b.1));
    }
}

impl LCel {
    fn get<R>(
        &self,
        f: impl FnOnce(&xd_art_doc::cel::Cel, &xd_art_doc::image::Image) -> R,
    ) -> mlua::Result<R> {
        let c = self.0.borrow();
        match (
            c.sprite.cel(self.1, self.2),
            c.sprite.cel_image(self.1, self.2),
        ) {
            (Some(cel), Some(img)) => Ok(f(cel, img)),
            _ => Err(fail("that cel is gone")),
        }
    }

    fn move_to(&self, x: Option<i32>, y: Option<i32>) -> mlua::Result<()> {
        let (cx, cy) = self.get(|c, _| (c.x, c.y))?;
        self.0
            .borrow_mut()
            .sprite
            .set_cel_position(self.1, self.2, x.unwrap_or(cx), y.unwrap_or(cy))
            .map_err(fail)
    }
}

impl UserData for LCel {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("linkTo", |_, c, f: Value| {
            let to = frame_of(&f, &c.0)?;
            c.get(|_, _| ())?;
            c.0.borrow_mut()
                .sprite
                .link_cel(c.1, c.2, to)
                .map_err(|e| fail(format!("cannot link the cel: {e}")))?;
            Ok(LCel(c.0.clone(), c.1, to))
        });
        m.add_method("unlink", |_, c, ()| {
            c.get(|_, _| ())?;
            c.0.borrow_mut().sprite.unlink_cel(c.1, c.2).map_err(fail)
        });
        m.add_method("clear", |_, c, ()| {
            c.0.borrow_mut().sprite.clear_cel(c.1, c.2);
            Ok(())
        });
    }

    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("layer", |_, c| Ok(LLayer(c.0.clone(), c.1)));
        f.add_field_method_get("frame", |_, c| Ok(LFrame(c.0.clone(), c.2)));
        f.add_field_method_get("x", |_, c| c.get(|cel, _| cel.x));
        f.add_field_method_set("x", |_, c, v: i32| c.move_to(Some(v), None));
        f.add_field_method_get("y", |_, c| c.get(|cel, _| cel.y));
        f.add_field_method_set("y", |_, c, v: i32| c.move_to(None, Some(v)));
        f.add_field_method_get("opacity", |_, c| c.get(|cel, _| cel.opacity));
        f.add_field_method_set("opacity", |_, c, v: i64| {
            let v = u8::try_from(v).map_err(|_| fail("opacity runs from 0 to 255"))?;
            c.get(|_, _| ())?;
            c.0.borrow_mut().sprite.set_cel_opacity(c.1, c.2, v);
            Ok(())
        });
        f.add_field_method_get("image", |_, c| {
            let img = c.get(|_, img| img.clone())?;
            Ok(super::image::LImage::new(&c.0, img))
        });
        f.add_field_method_set("image", |_, c, i: super::image::LImage| {
            let (x, y, opacity) = c.get(|cel, _| (cel.x, cel.y, cel.opacity))?;
            let img = i.1.borrow().clone();
            let mut x2 = c.0.borrow_mut();
            if img.mode() != x2.sprite.mode() {
                return Err(fail(format!(
                    "the image is {} and the sprite {}; convert it first",
                    img.mode().name(),
                    x2.sprite.mode().name()
                )));
            }
            x2.sprite
                .put_cel(c.1, c.2, img, (x, y), opacity)
                .map(|_| ())
                .map_err(|_| fail("the image must fit inside the sprite at the cel's place"))
        });
        f.add_field_method_get("linked", |_, c| {
            let id = c.get(|cel, _| cel.image)?;
            Ok(c.0.borrow().sprite.is_linked(id))
        });
        f.add_field_method_get("bounds", |lua, c| {
            let r = c.get(|cel, img| cel.rect(img))?;
            let t = lua.create_table()?;
            t.set("x", r.x)?;
            t.set("y", r.y)?;
            t.set("width", r.w)?;
            t.set("height", r.h)?;
            Ok(t)
        });
    }
}

/// The anchor called `name`, like `"top-left"` or `"center"`.
fn anchor_of(name: &str) -> mlua::Result<Anchor> {
    const NAMES: [&str; 9] = [
        "top-left",
        "top",
        "top-right",
        "left",
        "center",
        "right",
        "bottom-left",
        "bottom",
        "bottom-right",
    ];
    NAMES
        .iter()
        .position(|&n| n == name)
        .map(|i| Anchor::ALL[i])
        .ok_or_else(|| fail(format!("no anchor called {name}; {}", NAMES.join(", "))))
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;

    #[test]
    fn layers_frames_and_cels_read_and_write() {
        let o = go(r#"
            assert(#sprite.layers == 2 and #sprite.frames == 2)
            local top = sprite.layers[2]
            assert(sprite.layer == top and top.index == 2 and top.kind == "image")
            top.name = "ink"; top.opacity = 128; top.blend = "multiply"; top.visible = false
            sprite.frames[2].duration = 250
            sprite.frame = 2
            assert(sprite.frame.index == 2 and sprite.frames[2].duration == 250)
            assert(sprite:cel(top, 1) == nil)
            print(sprite.mode, tostring(sprite))
        "#)
        .unwrap();
        let s = &o.sprite;
        let top = s.image_layers()[1];
        let l = s.layer(top).unwrap();
        assert_eq!((l.name.as_str(), l.opacity, l.visible), ("ink", 128, false));
        assert_eq!(s.frames()[1].duration, 250);
        assert_eq!(o.at.frame, 1);
        assert_eq!(o.log, ["rgba\tsprite 4x3 rgba"]);
    }

    #[test]
    fn a_cel_image_is_a_copy_put_back_in_one_go() {
        let o = go(r"
            local img = image.new(2, 2)
            img:fill(color.rgba(255, 0, 0))
            sprite.layers[1].name = 'base'
            local c = sprite:cel(sprite.layers[1], 1)
            local copy = c.image
            copy:fill(color.rgba(0, 0, 255))
            assert(c.image:get(0, 0) ~= color.rgba(0, 0, 255), 'a copy')
            c.image = img
            assert(c.image.width == 2 and c.image:get(1, 1) == color.rgba(255, 0, 0))
        ")
        .unwrap();
        let s = &o.sprite;
        let base = s.image_layers()[0];
        assert_eq!(
            s.cel_image(base, 0).unwrap().at(1, 1),
            xd_art_doc::color::pack([255, 0, 0, 255])
        );
        let f = go("sprite:cel(sprite.layers[1], 1).image = image.new(2, 2, 'gray')").unwrap_err();
        assert!(f.message.contains("convert it first"), "{}", f.message);
    }

    #[test]
    fn document_changes_from_a_script() {
        let o = go(r"
            sprite:resize(8, 6)
            assert(sprite.width == 8 and sprite.height == 6)
            sprite:canvasSize(10, 6, 'top-left')
            assert(sprite.width == 10)
            sprite:crop(1, 1, 4, 4)
            assert(sprite.width == 4 and sprite.height == 4)
            sprite:setMode('gray')
            assert(sprite.mode == 'gray')
            print(sprite:trim())
        ")
        .unwrap();
        assert_eq!(o.sprite.mode(), xd_art_doc::color::ColorMode::Gray);
        assert_eq!(
            o.sprite.history().done().count(),
            1,
            "one step for the script"
        );
        for (code, says) in [
            ("sprite:resize(0, 4)", "cannot resize"),
            ("sprite:resize(100000, 4)", "cannot resize"),
            ("sprite:canvasSize(4, 4, 'middle')", "top-left"),
            ("sprite:setMode('cmyk')", "cmyk"),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }

    #[test]
    fn layers_groups_and_the_background() {
        let o = go(r"
            local g = sprite:newGroup('parts')
            local arm = sprite:newLayer('arm', { group = g })
            local leg = sprite:newLayer('leg', { group = g, at = 1 })
            assert(#g.children == 2 and g.children[1] == leg and arm.parent == g)
            local copy = arm:duplicate()
            assert(copy.name == 'arm' and #g.children == 3)
            copy.name = 'arm 2'
            copy:moveTo(1)
            assert(copy.parent == nil and sprite.layers[1] == copy)
            leg:remove()
            assert(#g.children == 1)
            local img = image.new(2, 2)
            img:fill(color.rgba(0, 255, 0))
            local c = sprite:newCel(arm, 2, img, 1, 1)
            assert(c.x == 1 and c.frame.index == 2)
            assert(c.image:get(0, 0) == color.rgba(0, 255, 0))
            sprite.layers[2]:makeBackground()
            print(#sprite.layers, sprite.layers[1].isBackground)
        ")
        .unwrap();
        assert_eq!(o.log, ["5\ttrue"], "base, top, parts, arm, arm 2");
        for (code, says) in [
            (
                "sprite:newLayer('x', { group = sprite.layers[1] })",
                "not a group",
            ),
            ("sprite:newLayer('x', { at = 0 })", "counts from 1"),
            (
                "local g = sprite:newGroup('g') g:moveTo(1, g)",
                "cannot move",
            ),
            (
                "sprite:newCel(sprite.layers[1], 1, image.new(9, 9), 0, 0)",
                "cannot put",
            ),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }

    #[test]
    fn frames_and_cel_links() {
        let o = go(r"
            local base = sprite.layers[1]
            local c = sprite:cel(base, 1)
            c.opacity = 200
            local f3 = sprite:newFrame()
            assert(#sprite.frames == 3 and f3.index == 3)
            local linked = c:linkTo(3)
            assert(c.linked and linked.frame.index == 3)
            linked.x = 1
            assert(sprite:cel(base, 1).x == 1, 'linked cels move together')
            linked:unlink()
            assert(not c.linked)
            local copy = sprite.frames[1]:duplicate()
            assert(copy.index == 2 and #sprite.frames == 4)
            sprite.frames[4]:moveTo(1)
            sprite.frames[1]:remove()
            sprite:cel(base, 1):clear()
            assert(sprite:cel(base, 1) == nil)
            print(#sprite.frames)
        ")
        .unwrap();
        assert_eq!(o.log, ["3"]);
        for (code, says) in [
            ("sprite:newFrame(9)", "no place 9"),
            ("sprite:cel(sprite.layers[1], 1):linkTo(5)", "no frame 5"),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }

    #[test]
    fn bad_values_are_clear_errors() {
        for (code, says) in [
            ("sprite.layers[1].opacity = 300", "0 to 255"),
            ("sprite.layers[1].blend = 'glow'", "glow"),
            ("sprite.frame = 7", "no frame 7"),
            ("sprite.frames[1].duration = 0", "1 to 65535"),
            ("sprite:cel(5, 1)", "layer"),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
            assert!(f.message.contains("test.lua:1"), "{code}: {}", f.message);
        }
    }
}
