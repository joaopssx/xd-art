//! Opening, making and saving documents.
//!
//! - `app.open(path)`: opens a file Studio reads and returns its document (needs `read`)
//! - `app.newSprite(width, height, mode)`: a new document, `"rgba"` when `mode` is left
//!   out
//! - `doc:save()`, `doc:saveAs(path, options)`, `doc:saveCopy(path, options)`: write the
//!   document in the format the extension names (need `write`). `saveAs` makes `path`
//!   the document's file; `saveCopy` leaves it. `options` is a table of the format's
//!   copy settings: `scale`, `palette` (`"global"` or `"local"`), `loop`, `quality`,
//!   `background` (`"rrggbb"`).
//!
//! Documents a script opens or makes are handed to Studio when it ends, which shows them
//! as new tabs.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use mlua::{Lua, Table, Value};
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::kind::{self, Kind};
use xd_art_fmt::formats::options::{self, Options};

use super::doc::LSprite;
use super::perm::Need;
use super::{Ctx, Shared, Start, fail};

/// Puts `app.open` and `app.newSprite` in `lua`.
pub fn install(lua: &Lua, ctx: &Shared) -> mlua::Result<()> {
    let app: Table = lua.globals().get("app")?;
    let c = ctx.clone();
    app.set(
        "open",
        lua.create_function(move |_, path: String| open(&c, &path))?,
    )?;
    let c = ctx.clone();
    app.set(
        "newSprite",
        lua.create_function(move |_, (w, h, mode): (u32, u32, Option<String>)| {
            new_sprite(&c, w, h, mode)
        })?,
    )?;
    Ok(())
}

/// Opens the file at `path` as a document of the script.
///
/// # Errors
///
/// No `read` permission, or the file cannot be read as a sprite.
pub fn open(c: &Shared, path: &str) -> mlua::Result<LSprite> {
    let full = c.borrow().grants.path(Need::Read, path)?;
    let bytes = std::fs::read(&full).map_err(|e| fail(format!("{path}: {e}")))?;
    let s =
        kind::open(&bytes, &full, &Limits::default()).map_err(|e| fail(format!("{path}: {e}")))?;
    Ok(adopt(c, s, Some(full)))
}

/// A new `w` by `h` document of the script, RGBA unless `mode` says otherwise.
///
/// # Errors
///
/// A bad mode or size.
pub fn new_sprite(c: &Shared, w: u32, h: u32, mode: Option<String>) -> mlua::Result<LSprite> {
    let mode = match mode {
        Some(m) => super::image::mode_of(&m)?,
        None => ColorMode::Rgba,
    };
    let s =
        Sprite::new(w, h, mode).map_err(|e| fail(format!("cannot make a {w}x{h} sprite: {e}")))?;
    Ok(adopt(c, s, None))
}

/// A document for the script, kept in `main` so the caller gets it at the end.
pub fn adopt(main: &Shared, mut s: Sprite, path: Option<std::path::PathBuf>) -> LSprite {
    s.clear_history();
    let at = Start {
        layer: s.image_layers().last().copied(),
        ..Start::default()
    };
    let grants = main.borrow().grants.clone();
    let doc: Shared = Rc::new(RefCell::new(Ctx::new(s, at, grants, path)));
    main.borrow_mut().opened.push(doc.clone());
    LSprite(doc)
}

/// Copy settings from a Lua table.
fn options_of(t: Option<Table>) -> mlua::Result<Options> {
    let mut o = Options::default();
    let Some(t) = t else {
        return Ok(o);
    };
    let mut text = Vec::new();
    for pair in t.pairs::<String, Value>() {
        let (k, v) = pair?;
        let v = match v {
            Value::Boolean(b) => u8::from(b).to_string(),
            v => v.to_string()?,
        };
        let key = if k == "loop" || k == "looping" {
            "loop".into()
        } else {
            k
        };
        text.push(format!("{key}={v}"));
    }
    o.apply(&text.join(";")).map_err(fail)?;
    Ok(o)
}

/// Writes `doc` to `path` with `opts`; `adopt` makes it the document's file.
///
/// # Errors
///
/// No `write` permission, an unknown extension, bad settings, or the write failed.
pub fn save(doc: &Shared, path: &str, opts: Option<Table>, adopt: bool) -> mlua::Result<()> {
    write(doc, path, options_of(opts)?, adopt)
}

/// [`save`] with only a scale.
///
/// # Errors
///
/// As [`save`].
pub fn save_with(doc: &Shared, path: &str, scale: Option<u32>, adopt: bool) -> mlua::Result<()> {
    let mut o = Options::default();
    if let Some(k) = scale {
        o.apply(&format!("scale={k}")).map_err(fail)?;
    }
    write(doc, path, o, adopt)
}

fn write(doc: &Shared, path: &str, o: Options, adopt: bool) -> mlua::Result<()> {
    let full = doc.borrow().grants.path(Need::Write, path)?;
    let kind = Kind::of_path(&full)
        .ok_or_else(|| fail(format!("{path}: no file format has that extension")))?;
    let bytes = {
        let c = doc.borrow();
        options::document(kind, &full, &c.sprite, c.frame, &o)
            .map_err(|e| fail(format!("{path}: {e}")))?
    };
    xd_art_fmt::file::write(&full, &bytes).map_err(|e| fail(format!("{path}: {e}")))?;
    if adopt {
        doc.borrow_mut().path = Some(full);
    }
    Ok(())
}

/// Writes `doc` as a sprite sheet: the PNG at `path` and its JSON next to it, with
/// the sheet settings in `opts` (`layout` like `"row"`, `"grid:4"` or `"packed"`,
/// `spacing`, `margin`, `padding`, `extrude`, `scale`, `rotate`, `merge`, `pow2`,
/// `json`), as the sheet dialog has them.
///
/// # Errors
///
/// No `write` permission, or the sheet could not be made or written.
pub fn export_sheet(doc: &Shared, path: &str, opts: Option<Table>) -> mlua::Result<()> {
    let full = doc.borrow().grants.path(Need::Write, path)?;
    let mut text = Vec::new();
    if let Some(t) = opts {
        for pair in t.pairs::<String, Value>() {
            let (k, v) = pair?;
            let v = match v {
                Value::Boolean(b) => u8::from(b).to_string(),
                v => v.to_string()?,
            };
            text.push(format!("{k}={v}"));
        }
    }
    let sheet = xd_art_fmt::sheet::Sheet::from_text(&text.join(";"));
    let name = full.file_name().map_or_else(
        || "sheet.png".to_owned(),
        |n| n.to_string_lossy().into_owned(),
    );
    let out = xd_art_fmt::sheet::export(&doc.borrow().sprite, &sheet, &name)
        .map_err(|e| fail(format!("{path}: {e}")))?;
    xd_art_fmt::file::write(&full, &out.png).map_err(|e| fail(format!("{path}: {e}")))?;
    xd_art_fmt::file::write(&full.with_extension("json"), out.json.as_bytes())
        .map_err(|e| fail(format!("{path}: {e}")))
}

/// Writes `doc` to its own file.
///
/// # Errors
///
/// It has no file yet, or as [`save`].
pub fn save_here(doc: &Shared) -> mlua::Result<()> {
    let path = doc
        .borrow()
        .path
        .clone()
        .ok_or_else(|| fail("this document has no file yet; use saveAs"))?;
    save(doc, &Path::new(&path).to_string_lossy(), None, false)
}

#[cfg(test)]
mod tests {
    use super::super::perm::{Grants, Need};
    use super::super::{Rules, Start, run, tests::sprite};

    #[test]
    fn open_make_and_save_documents() {
        let dir = std::env::temp_dir().join(format!("xd-art-lua-docs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_string_lossy().replace('\\', "/");
        let code = format!(
            r"
            -- permissions: read, write
            local s = app.newSprite(5, 4)
            assert(s.width == 5 and s.mode == 'rgba')
            s:saveAs('{d}/made.xda')
            s:save()
            s:saveCopy('{d}/made.png', {{ scale = 2 }})
            local o = app.open('{d}/made.png')
            assert(o.width == 10 and o.height == 8, 'scaled copy')
            sprite:saveAs('{d}/main.gif', {{ loop = false }})
            "
        );
        let rules = Rules {
            grants: Grants::of(&[Need::Read, Need::Write]),
            ..Rules::default()
        };
        let o = run(sprite(), Start::default(), &code, "docs.lua", &rules).unwrap();
        assert_eq!(o.opened.len(), 2);
        assert!(o.opened[0].path.as_ref().unwrap().ends_with("made.xda"));
        assert!(o.path.unwrap().ends_with("main.gif"));
        assert!(dir.join("main.gif").is_file());
        for (code, says) in [
            ("sprite:save()", "no file yet"),
            ("app.newSprite(0, 4)", "cannot make"),
            ("sprite:saveAs('x.unknown')", "permission"),
        ] {
            let f = run(sprite(), Start::default(), code, "t.lua", &Rules::default()).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
        let f = run(
            sprite(),
            Start::default(),
            &format!("-- permissions: write\nsprite:saveAs('{d}/x.unknown')"),
            "t.lua",
            &rules,
        )
        .unwrap_err();
        assert!(f.message.contains("extension"), "{}", f.message);
        let f = run(
            sprite(),
            Start::default(),
            &format!("-- permissions: write\nsprite:saveAs('{d}/x.png', {{ scale = 'big' }})"),
            "t.lua",
            &rules,
        )
        .unwrap_err();
        assert!(f.message.contains("scale"), "{}", f.message);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
