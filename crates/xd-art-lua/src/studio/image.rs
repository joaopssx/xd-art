//! Images: pixels a script can read and write.
//!
//! An image object is a value of its own, not a view into the sprite: `cel.image` gives
//! a copy of the cel's pixels, and setting `cel.image` puts an image back as one change.
//!
//! A pixel is a number whose meaning follows the image's mode: a packed color made by
//! `color.rgba` in `"rgba"`, a palette index from 0 in `"indexed"`, and a gray value
//! with alpha (`value + alpha * 256`) in `"gray"`. `image:color(x, y)` and
//! `image:setColor(x, y, c)` work with a table `{ r, g, b, a }` in any mode, through
//! the sprite's palette for indexed images.
//!
//! - `image.new(width, height, mode)`: a clear image; `mode` defaults to the sprite's.
//! - `img.width`, `img.height`, `img.mode`
//! - `img:get(x, y)` (`nil` outside), `img:set(x, y, v)` (ignored outside)
//! - `img:color(x, y)`, `img:setColor(x, y, { r, g, b, a })`
//! - `img:read(x, y, w, h)`: the pixels of a region as one list, row by row;
//!   `img:write(x, y, w, h, list)` sets them. One call for a whole region is far faster
//!   than a call for every pixel.
//! - `img:fill(v)`
//! - `img:clone()`, `img:crop(x, y, w, h)`, `img:convert(mode)` (new images)
//! - `img:paste(src, x, y, blend, opacity)`: draws `src` over this image at `(x, y)`
//!   with a blend mode (`"normal"` when left out) and opacity (255)
//! - `img:bytes()`: the raw pixels as a Lua string, `mode` bytes per pixel, rows from the
//!   top; `image.fromBytes(w, h, mode, s)` makes an image from such a string
//! - `image.load(path)` reads an image file as RGBA (needs `read`); `img:save(path)`
//!   writes one in the format its extension names (needs `write`). The raster formats
//!   Studio opens all work: png, bmp, tga, pcx, ico, qoi, jpeg, webp.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{FromLua, Lua, Table, UserData, UserDataFields, UserDataMethods, Value};
use xd_art_doc::color::{ColorMode, Rgba};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::Blend;
use xd_art_doc::sprite::{from_rgba, to_rgba};

use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::Raster;
use xd_art_fmt::formats::kind::{self, Kind};

use super::perm::Need;
use super::{Shared, fail};

/// An image in a script.
#[derive(Clone)]
pub struct LImage(pub Shared, pub Rc<RefCell<Image>>);

impl LImage {
    /// A script image holding `img`.
    pub fn new(ctx: &Shared, img: Image) -> Self {
        Self(ctx.clone(), Rc::new(RefCell::new(img)))
    }

    /// The pixel `v` of this image as a color.
    fn rgba(&self, v: u32) -> Rgba {
        let mode = self.1.borrow().mode();
        to_rgba(mode, self.0.borrow().sprite.palette(), v)
    }

    /// `c` as a pixel of this image.
    fn pixel(&self, c: Rgba) -> u32 {
        let mode = self.1.borrow().mode();
        from_rgba(mode, self.0.borrow().sprite.palette(), c)
    }
}

impl FromLua for LImage {
    fn from_lua(v: Value, _: &Lua) -> mlua::Result<Self> {
        match v {
            Value::UserData(u) => Ok(u.borrow::<Self>()?.clone()),
            _ => Err(fail("an image was expected")),
        }
    }
}

/// The color mode called `name`.
pub fn mode_of(name: &str) -> mlua::Result<ColorMode> {
    ColorMode::from_name(name).ok_or_else(|| {
        fail(format!(
            "no color mode called {name}; rgba, indexed or gray"
        ))
    })
}

/// A pixel value from Lua, checked against `mode`.
pub fn value_of(mode: ColorMode, v: i64) -> mlua::Result<u32> {
    let max: i64 = match mode {
        ColorMode::Rgba => 0xffff_ffff,
        ColorMode::Indexed => 255,
        ColorMode::Gray => 0xffff,
    };
    if (0..=max).contains(&v) {
        Ok(v as u32)
    } else {
        Err(fail(format!(
            "{v} is not a pixel of an {} image (0 to {max})",
            mode.name()
        )))
    }
}

/// A color table `{ r, g, b, a }`, `a` 255 when left out.
pub fn table_color(t: &Table) -> mlua::Result<Rgba> {
    let ch = |k: &str, d: Option<u8>| -> mlua::Result<u8> {
        match t.get::<Option<i64>>(k)? {
            Some(v) => u8::try_from(v).map_err(|_| fail(format!("{k} runs from 0 to 255"))),
            None => d.ok_or_else(|| fail(format!("the color has no {k}"))),
        }
    };
    Ok([
        ch("r", None)?,
        ch("g", None)?,
        ch("b", None)?,
        ch("a", Some(255))?,
    ])
}

/// The region `(x, y, w, h)` of `img`, which must lie inside it.
fn region(img: &Image, x: i32, y: i32, w: u32, h: u32) -> mlua::Result<Rect> {
    let r = Rect::new(x, y, w, h);
    if r.is_empty() || r.intersect(img.rect()) != r {
        return Err(fail(format!(
            "the region {x},{y} {w}x{h} is not inside the {}x{} image",
            img.width(),
            img.height()
        )));
    }
    Ok(r)
}

/// Puts the `image` table in `lua`.
pub fn install(lua: &Lua, ctx: &Shared) -> mlua::Result<()> {
    let t = lua.create_table()?;
    let c = ctx.clone();
    t.set(
        "new",
        lua.create_function(move |_, (w, h, mode): (u32, u32, Option<String>)| {
            let mode = match mode {
                Some(m) => mode_of(&m)?,
                None => c.borrow().sprite.mode(),
            };
            let mut img = Image::new(w, h, mode).map_err(fail)?;
            if mode == ColorMode::Indexed {
                let clear = c.borrow().sprite.palette().transparent().unwrap_or(0);
                img.fill(u32::from(clear));
            }
            Ok(LImage::new(&c, img))
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "fromBytes",
        lua.create_function(
            move |_, (w, h, mode, bytes): (u32, u32, String, mlua::LuaString)| {
                let mode = mode_of(&mode)?;
                let data = bytes.as_bytes().to_vec();
                let want = w as usize * h as usize * mode.bytes();
                if data.len() != want {
                    return Err(fail(format!(
                        "{} bytes given; a {w}x{h} {} image has {want}",
                        data.len(),
                        mode.name()
                    )));
                }
                let img = Image::from_bytes(w, h, mode, data).map_err(fail)?;
                Ok(LImage::new(&c, img))
            },
        )?,
    )?;
    let c = ctx.clone();
    t.set(
        "load",
        lua.create_function(move |_, path: String| {
            let full = c.borrow().grants.path(Need::Read, &path)?;
            let bytes = std::fs::read(&full).map_err(|e| fail(format!("{path}: {e}")))?;
            let kind = kind::detect(&bytes, Some(&full))
                .ok_or_else(|| fail(format!("{path}: not an image Studio can read")))?;
            let raster = kind::read_raster(kind, &bytes, &Limits::default())
                .map_err(|e| fail(format!("{path}: {e}")))?;
            // Indexed files come in as RGBA through their own palette, which the sprite
            // does not share; `convert` makes them indexed with the sprite's.
            let mut img = Image::new(raster.width, raster.height, ColorMode::Rgba).map_err(fail)?;
            for (i, px) in raster.rgba().into_iter().enumerate() {
                let (x, y) = (i as u32 % raster.width, i as u32 / raster.width);
                img.put(x, y, xd_art_doc::color::pack(px));
            }
            Ok(LImage::new(&c, img))
        })?,
    )?;
    lua.globals().set("image", t)
}

impl UserData for LImage {
    fn add_fields<F: UserDataFields<Self>>(f: &mut F) {
        f.add_field_method_get("width", |_, i| Ok(i.1.borrow().width()));
        f.add_field_method_get("height", |_, i| Ok(i.1.borrow().height()));
        f.add_field_method_get("mode", |_, i| Ok(i.1.borrow().mode().name()));
    }

    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method("get", |_, i, (x, y): (i32, i32)| Ok(i.1.borrow().get(x, y)));
        m.add_method("set", |_, i, (x, y, v): (i32, i32, i64)| {
            let mode = i.1.borrow().mode();
            let v = value_of(mode, v)?;
            i.1.borrow_mut().set(x, y, v);
            Ok(())
        });
        m.add_method("color", |lua, i, (x, y): (i32, i32)| {
            let Some(v) = i.1.borrow().get(x, y) else {
                return Ok(None);
            };
            let [r, g, b, a] = i.rgba(v);
            let t = lua.create_table()?;
            t.set("r", r)?;
            t.set("g", g)?;
            t.set("b", b)?;
            t.set("a", a)?;
            Ok(Some(t))
        });
        m.add_method("setColor", |_, i, (x, y, c): (i32, i32, Table)| {
            let v = i.pixel(table_color(&c)?);
            i.1.borrow_mut().set(x, y, v);
            Ok(())
        });
        m.add_method("read", |lua, i, (x, y, w, h): (i32, i32, u32, u32)| {
            let img = i.1.borrow();
            let r = region(&img, x, y, w, h)?;
            let t = lua.create_table_with_capacity(r.w as usize * r.h as usize, 0)?;
            let mut n = 1;
            for py in r.y..r.bottom() {
                for px in r.x..r.right() {
                    t.raw_set(n, img.at(px as u32, py as u32))?;
                    n += 1;
                }
            }
            Ok(t)
        });
        m.add_method(
            "write",
            |_, i, (x, y, w, h, list): (i32, i32, u32, u32, Table)| {
                let mut img = i.1.borrow_mut();
                let r = region(&img, x, y, w, h)?;
                let want = r.w as usize * r.h as usize;
                if list.raw_len() != want {
                    return Err(fail(format!(
                        "the list has {} pixels; the region needs {want}",
                        list.raw_len()
                    )));
                }
                let mode = img.mode();
                let mut n = 1;
                for py in r.y..r.bottom() {
                    for px in r.x..r.right() {
                        let v = value_of(mode, list.raw_get::<i64>(n)?)?;
                        img.put(px as u32, py as u32, v);
                        n += 1;
                    }
                }
                Ok(())
            },
        );
        m.add_method("fill", |_, i, v: i64| {
            let mode = i.1.borrow().mode();
            let v = value_of(mode, v)?;
            i.1.borrow_mut().fill(v);
            Ok(())
        });
        m.add_method("clone", |_, i, ()| {
            Ok(LImage::new(&i.0, i.1.borrow().clone()))
        });
        m.add_method("crop", |_, i, (x, y, w, h): (i32, i32, u32, u32)| {
            let img = i.1.borrow();
            let r = region(&img, x, y, w, h)?;
            let out = img.crop(r).map_err(fail)?;
            Ok(LImage::new(&i.0, out))
        });
        m.add_method("convert", |_, i, mode: String| {
            let to = mode_of(&mode)?;
            let src = i.1.borrow();
            let ctx = i.0.borrow();
            let pal = ctx.sprite.palette();
            if to == ColorMode::Indexed && src.mode() != ColorMode::Indexed && pal.is_empty() {
                return Err(fail(
                    "the sprite's palette is empty, so nothing can become indexed",
                ));
            }
            let mut out = Image::new(src.width(), src.height(), to).map_err(fail)?;
            for y in 0..src.height() {
                for x in 0..src.width() {
                    let c = to_rgba(src.mode(), pal, src.at(x, y));
                    out.put(x, y, from_rgba(to, pal, c));
                }
            }
            drop(ctx);
            Ok(LImage::new(&i.0, out))
        });
        m.add_method(
            "paste",
            |_, i, (src, x, y, blend, opacity): (LImage, i32, i32, Option<String>, Option<i64>)| {
                let mode = match blend.as_deref() {
                    None => Blend::Normal,
                    Some(b) => Blend::from_name(b)
                        .ok_or_else(|| fail(format!("no blend mode called {b}")))?,
                };
                let opacity = u8::try_from(opacity.unwrap_or(255))
                    .map_err(|_| fail("opacity runs from 0 to 255"))?;
                // The same image pasted on itself: work from a copy.
                let top = src.1.borrow().clone();
                let ctx = i.0.borrow();
                let pal = ctx.sprite.palette();
                let mut dst = i.1.borrow_mut();
                let area = Rect::new(x, y, top.width(), top.height()).intersect(dst.rect());
                for py in area.y..area.bottom() {
                    for px in area.x..area.right() {
                        let s = to_rgba(top.mode(), pal, top.at((px - x) as u32, (py - y) as u32));
                        let d = to_rgba(dst.mode(), pal, dst.at(px as u32, py as u32));
                        let out = xd_art_paint::blend::blend(mode, d, s, opacity);
                        let v = from_rgba(dst.mode(), pal, out);
                        dst.put(px as u32, py as u32, v);
                    }
                }
                Ok(())
            },
        );
        m.add_method("bytes", |lua, i, ()| {
            lua.create_string(i.1.borrow().bytes())
        });
        m.add_method("save", |_, i, path: String| {
            let full = i.0.borrow().grants.path(Need::Write, &path)?;
            let kind = Kind::of_path(&full)
                .ok_or_else(|| fail(format!("{path}: no image format has that extension")))?;
            let bytes = {
                let ctx = i.0.borrow();
                let raster =
                    Raster::from_image(&i.1.borrow(), ctx.sprite.palette()).map_err(fail)?;
                kind::write_raster(kind, &raster).map_err(|e| fail(format!("{path}: {e}")))?
            };
            xd_art_fmt::file::write(&full, &bytes).map_err(|e| fail(format!("{path}: {e}")))
        });
        m.add_meta_method("__tostring", |_, i, ()| {
            let img = i.1.borrow();
            Ok(format!(
                "image {}x{} {}",
                img.width(),
                img.height(),
                img.mode().name()
            ))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::go;

    #[test]
    fn a_gradient_by_script_has_the_right_pixels() {
        let o = go(r"
            local img = image.new(4, 3)
            for y = 0, 2 do
              for x = 0, 3 do
                img:set(x, y, color.rgba(x * 80, y * 100, 0))
              end
            end
            assert(img:get(9, 9) == nil)
            local c = img:color(3, 2)
            assert(c.r == 240 and c.g == 200 and c.b == 0 and c.a == 255)
            local row = img:read(0, 1, 4, 1)
            assert(#row == 4 and row[2] == color.rgba(80, 100, 0))
            img:write(0, 0, 2, 1, { color.rgba(1, 2, 3), color.rgba(4, 5, 6) })
            assert(img:get(1, 0) == color.rgba(4, 5, 6))
            img:setColor(0, 2, { r = 7, g = 8, b = 9 })
            assert(img:get(0, 2) == color.rgba(7, 8, 9))
            print(tostring(img))
        ")
        .unwrap();
        assert_eq!(o.log, ["image 4x3 rgba"]);
    }

    #[test]
    fn clone_crop_paste_convert_and_bytes() {
        go(r"
            local red, blue = color.rgba(255, 0, 0), color.rgba(0, 0, 255)
            local a = image.new(4, 4)
            a:fill(red)
            local b = a:clone()
            b:fill(blue)
            assert(a:get(0, 0) == red, 'a clone is its own image')
            local c = b:crop(1, 1, 2, 2)
            assert(c.width == 2 and c:get(1, 1) == blue)
            a:paste(c, 3, 3)
            assert(a:get(3, 3) == blue and a:get(2, 2) == red, 'clipped to the image')
            local half = image.new(1, 1)
            half:fill(color.rgba(255, 255, 255))
            a:paste(half, 0, 0, 'normal', 128)
            local m = a:color(0, 0)
            assert(m.r == 255 and m.g == 128, 'half white over red: ' .. m.g)
            local g = a:convert('gray')
            assert(g.mode == 'gray' and g.width == 4)
            local s = a:bytes()
            assert(#s == 4 * 4 * 4)
            local d = image.fromBytes(4, 4, 'rgba', s)
            assert(d:get(3, 3) == blue and d:get(1, 0) == red)
        ")
        .unwrap();
        for (code, says) in [
            (
                "image.fromBytes(2, 2, 'rgba', 'abc')",
                "a 2x2 rgba image has 16",
            ),
            (
                "image.new(2, 2):paste(image.new(1, 1), 0, 0, 'glow')",
                "glow",
            ),
            ("image.new(2, 2):convert('indexed')", "palette is empty"),
            ("image.new(2, 2):crop(1, 1, 3, 3)", "not inside"),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }

    #[test]
    fn export_and_import_round_trip_only_with_permission() {
        use super::super::perm::{Grants, Need};
        use super::super::{Rules, Start, run, tests::sprite};
        let dir = std::env::temp_dir().join(format!("xd-art-lua-io-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("round.png").to_string_lossy().replace('\\', "/");
        let code = format!(
            r"
            -- permissions: read, write
            local a = image.new(3, 2)
            a:set(2, 1, color.rgba(10, 200, 30, 128))
            a:save('{file}')
            local b = image.load('{file}')
            assert(b.width == 3 and b.height == 2)
            assert(b:get(2, 1) == color.rgba(10, 200, 30, 128))
            assert(b:get(0, 0) == a:get(0, 0))
            "
        );
        let both = Rules {
            grants: Grants::of(&[Need::Read, Need::Write]),
            ..Rules::default()
        };
        run(sprite(), Start::default(), &code, "io.lua", &both).unwrap();
        for (grants, says) in [
            (Grants::default(), "write, move and delete files"),
            (Grants::of(&[Need::Write]), "read files"),
        ] {
            let rules = Rules {
                grants,
                ..Rules::default()
            };
            let f = run(sprite(), Start::default(), &code, "io.lua", &rules).unwrap_err();
            assert!(f.message.contains(says), "{}", f.message);
            assert!(f.message.contains("io.lua:"), "{}", f.message);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_three_modes_have_their_own_pixels() {
        go(r"
            local g = image.new(2, 2, 'gray')
            g:setColor(0, 0, { r = 255, g = 255, b = 255, a = 128 })
            assert(g:get(0, 0) == 255 + 128 * 256)
            for _, hex in ipairs({ '#000000', '#ffffff', '#ff0000', '#00ff00' }) do
              sprite.palette:add(color.hex(hex))
            end
            local i = image.new(2, 2, 'indexed')
            i:set(1, 1, 3)
            local c = i:color(1, 1)
            local p = color.unpack(sprite.palette:get(4))
            assert(c.r == p.r and c.g == p.g)
        ")
        .unwrap();
        for (code, says) in [
            ("image.new(2, 2, 'indexed'):set(0, 0, 256)", "0 to 255"),
            ("image.new(2, 2, 'cmyk')", "cmyk"),
            ("image.new(2, 2):read(1, 1, 5, 5)", "not inside"),
            ("image.new(2, 2):write(0, 0, 2, 2, { 1 })", "needs 4"),
        ] {
            let f = go(code).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
    }
}
