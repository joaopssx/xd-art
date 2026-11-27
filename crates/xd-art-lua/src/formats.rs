//! File formats written in Lua.
//!
//! A format script registers itself with `xd.format`:
//!
//! ```lua
//! xd.format {
//!   name = "ppm",
//!   extensions = { "ppm" },
//!   read = function(bytes) return { width = 2, height = 1, pixels = "..." } end,
//!   write = function(image) return "..." end,
//! }
//! ```
//!
//! An image is a table with `width`, `height` and `pixels`, a string of 4 bytes per
//! pixel (red, green, blue, alpha), rows from the top. `read(bytes, options)` gets the
//! file's bytes as a string and returns an image, or a document: `width`, `height` and
//! `frames`, a list of tables with `pixels` and `duration` (milliseconds, 100 when left
//! out). `write(image, options)` gets the frame being saved as an image, with every
//! frame of the document in its `frames` field, and returns the file's bytes. Either
//! can be left out for a format that only reads or only writes.
//!
//! A format can describe settings in `options`, a list of widget descriptions as
//! dialogs take them (`{ type = "number", id = "scale", value = 1 }`); the functions get
//! the values by id in `options`, each its `value` unless the user set another.
//!
//! What a script returns is checked before Studio takes it: sizes that match, frames of
//! the document's size, durations in range. A mistake names the script, the line where
//! its function starts, and what is wrong.
//!
//! Every call starts a fresh Lua state, runs the script, and calls the function: nothing
//! is shared between files, and no Lua runs until a script format is actually used.
//! Errors name the script and the line. A call that runs longer than [`TIME_LIMIT`]
//! is stopped with an error, so a script stuck in a loop cannot hang the program.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mlua::{Function, HookTriggers, Lua, Table, Value, VmState};

/// The longest a format script may run for one file.
pub const TIME_LIMIT: Duration = Duration::from_secs(5);

/// A Lua state that stops with an error once `limit` has passed.
fn state(limit: Duration) -> Lua {
    let lua = Lua::new();
    let start = Instant::now();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_, _| {
            if start.elapsed() > limit {
                Err(mlua::Error::runtime(format!(
                    "stopped after {} seconds",
                    limit.as_secs()
                )))
            } else {
                Ok(VmState::Continue)
            }
        },
    )
    .ok();
    lua
}

/// An image as format scripts see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Four bytes per pixel, RGBA, rows from the top.
    pub pixels: Vec<u8>,
}

/// A document as format scripts see it: frames of one size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The frames, each RGBA pixels with its duration in milliseconds.
    pub frames: Vec<(Vec<u8>, u16)>,
}

/// A setting a format describes, with its value when nobody sets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// The id the functions read it by.
    pub id: String,
    /// Its widget type, as dialogs name them (`number`, `text`, `check`, `choice`).
    pub kind: String,
    /// Its starting value, as text.
    pub value: String,
}

/// A format a script registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Format {
    /// Its name.
    pub name: String,
    /// File extensions, without the dot, lower case.
    pub extensions: Vec<String>,
    /// The script defines `read`.
    pub reads: bool,
    /// The script defines `write`.
    pub writes: bool,
    /// The script file.
    pub script: PathBuf,
    /// The settings it describes.
    pub settings: Vec<Setting>,
}

impl Format {
    /// Whether `path` has one of the format's extensions.
    #[must_use]
    pub fn matches(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
    }
}

/// Runs `script` with a fresh `xd.format`, and returns the registration tables.
fn registrations(lua: &Lua, script: &Path) -> Result<Vec<Table>, String> {
    let code = std::fs::read_to_string(script)
        .map_err(|e| format!("could not read {}: {e}", script.display()))?;
    let found = lua.create_table().map_err(|e| e.to_string())?;
    let sink = found.clone();
    let format = lua
        .create_function(move |_, t: Table| {
            sink.raw_push(t)?;
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    let xd = lua.create_table().map_err(|e| e.to_string())?;
    xd.set("format", format).map_err(|e| e.to_string())?;
    lua.globals().set("xd", xd).map_err(|e| e.to_string())?;
    lua.load(&code)
        .set_name(format!("@{}", script.display()))
        .exec()
        .map_err(|e| e.to_string())?;
    found
        .sequence_values::<Table>()
        .collect::<mlua::Result<_>>()
        .map_err(|e| e.to_string())
}

fn describe(t: &Table, script: &Path) -> Result<Format, String> {
    let name: String = t
        .get("name")
        .map_err(|_| format!("{}: a format needs a name", script.display()))?;
    let extensions: Vec<String> = t
        .get::<Option<Vec<String>>>("extensions")
        .map_err(|e| format!("{}: {e}", script.display()))?
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.trim_start_matches('.').to_ascii_lowercase())
        .collect();
    if extensions.is_empty() {
        return Err(format!(
            "{}: format {name} has no extensions",
            script.display()
        ));
    }
    let has = |k: &str| matches!(t.get::<Value>(k), Ok(Value::Function(_)));
    let mut settings = Vec::new();
    if let Ok(Some(list)) = t.get::<Option<Table>>("options") {
        for w in list.sequence_values::<Table>() {
            let w = w.map_err(|e| format!("{}: {e}", script.display()))?;
            let id: String = w
                .get("id")
                .map_err(|_| format!("{}: every option of {name} needs an id", script.display()))?;
            let kind: String = w
                .get::<Option<String>>("type")
                .ok()
                .flatten()
                .unwrap_or_else(|| "text".into());
            let value = match w.get::<Value>("value") {
                Ok(Value::Nil) | Err(_) => String::new(),
                Ok(v) => v.to_string().unwrap_or_default(),
            };
            settings.push(Setting { id, kind, value });
        }
    }
    Ok(Format {
        name,
        extensions,
        reads: has("read"),
        writes: has("write"),
        script: script.to_path_buf(),
        settings,
    })
}

/// The formats `script` registers.
///
/// # Errors
///
/// The script cannot be read, fails, or registers a format without a name or
/// extensions. The message names the script and the line.
pub fn load(script: &Path) -> Result<Vec<Format>, String> {
    let lua = state(TIME_LIMIT);
    registrations(&lua, script)?
        .iter()
        .map(|t| describe(t, script))
        .collect()
}

/// Every format registered by the `.lua` files in `dir`, sorted by name. Scripts that
/// fail are left out and their messages returned next to the formats.
#[must_use]
pub fn load_dir(dir: &Path) -> (Vec<Format>, Vec<String>) {
    let mut scripts: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lua")))
                .collect()
        })
        .unwrap_or_default();
    scripts.sort();
    let (mut formats, mut errors) = (Vec::new(), Vec::new());
    for s in scripts {
        match load(&s) {
            Ok(f) => formats.extend(f),
            Err(e) => errors.push(e),
        }
    }
    formats.sort_by(|a, b| a.name.cmp(&b.name));
    (formats, errors)
}

/// The first of `among` that handles `path`'s extension and can read it (or write it,
/// with `write`).
#[must_use]
pub fn find(among: Vec<Format>, path: &Path, write: bool) -> Option<Format> {
    among
        .into_iter()
        .find(|f| f.matches(path) && if write { f.writes } else { f.reads })
}

/// The function `which` of format `format`, in a fresh state.
fn function(lua: &Lua, format: &Format, which: &str) -> Result<Function, String> {
    for t in registrations(lua, &format.script)? {
        if t.get::<String>("name").ok().as_deref() == Some(&format.name) {
            return t
                .get::<Function>(which)
                .map_err(|_| format!("format {} cannot {which} files", format.name));
        }
    }
    Err(format!(
        "{} no longer registers format {}",
        format.script.display(),
        format.name
    ))
}

/// The `options` table for `format`: each setting's value, or the one `set` gives.
/// Numbers and `true`/`false` keep their kind.
fn options(lua: &Lua, format: &Format, set: &[(String, String)]) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    for st in &format.settings {
        let v = set
            .iter()
            .rev()
            .find(|(k, _)| *k == st.id)
            .map_or(st.value.as_str(), |(_, v)| v.as_str());
        let value = if let Ok(n) = v.parse::<i64>() {
            Value::Integer(n)
        } else if let Ok(f) = v.parse::<f64>() {
            Value::Number(f)
        } else if v == "true" || v == "false" {
            Value::Boolean(v == "true")
        } else {
            Value::String(lua.create_string(v)?)
        };
        t.set(st.id.as_str(), value)?;
    }
    Ok(t)
}

/// Where `f` starts, for messages about what it returned: "script.lua:12".
fn place(f: &Function, format: &Format) -> String {
    let i = f.info();
    match i.line_defined {
        Some(l) => format!("{}:{l}", format.script.display()),
        None => format.script.display().to_string(),
    }
}

/// The frame pixels in `t` (`pixels`), checked against `w` by `h`.
fn pixels_of(t: &Table, w: u32, h: u32, what: &str) -> Result<Vec<u8>, String> {
    let px: mlua::LuaString = t
        .get("pixels")
        .map_err(|_| format!("{what} has no pixels"))?;
    let px = px.as_bytes().to_vec();
    let want = u64::from(w) * u64::from(h) * 4;
    if px.len() as u64 != want {
        return Err(format!(
            "{what}: {w} x {h} needs {want} bytes of pixels, got {}",
            px.len()
        ));
    }
    Ok(px)
}

/// What a `read` returned, checked: an image, or a document with its frames.
fn document_of(t: &Table) -> Result<Document, String> {
    let width: u32 = t
        .get("width")
        .map_err(|_| "no width, or not a whole number".to_owned())?;
    let height: u32 = t
        .get("height")
        .map_err(|_| "no height, or not a whole number".to_owned())?;
    if width == 0 || height == 0 {
        return Err("the image is empty".into());
    }
    let frames = match t
        .get::<Option<Table>>("frames")
        .map_err(|e| e.to_string())?
    {
        None => vec![(pixels_of(t, width, height, "the image")?, 100)],
        Some(list) => {
            let mut v = Vec::new();
            for (i, f) in list.sequence_values::<Table>().enumerate() {
                let f = f.map_err(|_| format!("frame {} is not a table", i + 1))?;
                let what = format!("frame {}", i + 1);
                let px = pixels_of(&f, width, height, &what)?;
                let d = f
                    .get::<Option<i64>>("duration")
                    .map_err(|e| e.to_string())?
                    .unwrap_or(100);
                let d = u16::try_from(d)
                    .ok()
                    .filter(|&d| d > 0)
                    .ok_or_else(|| format!("{what}: a duration runs from 1 to 65535 ms"))?;
                v.push((px, d));
            }
            if v.is_empty() {
                return Err("the document has no frames".into());
            }
            v
        }
    };
    Ok(Document {
        width,
        height,
        frames,
    })
}

/// Reads a file with a script format, as a document. `set` changes settings.
///
/// # Errors
///
/// The script fails, has no `read`, or returns something that is not an image or a
/// document of the size it says; the message names the script and the line.
pub fn read_document(
    format: &Format,
    bytes: &[u8],
    set: &[(String, String)],
) -> Result<Document, String> {
    let lua = state(TIME_LIMIT);
    let f = function(&lua, format, "read")?;
    let arg = lua.create_string(bytes).map_err(|e| e.to_string())?;
    let opts = options(&lua, format, set).map_err(|e| e.to_string())?;
    let v: Value = f.call((arg, opts)).map_err(|e| e.to_string())?;
    let Value::Table(t) = v else {
        return Err(format!(
            "{}: read returned {} instead of an image or a document",
            place(&f, format),
            v.type_name()
        ));
    };
    document_of(&t).map_err(|why| {
        format!(
            "{}: format {} returned a bad image: {why}",
            place(&f, format),
            format.name
        )
    })
}

/// Reads a file with a script format: its first frame.
///
/// # Errors
///
/// As [`read_document`].
pub fn read(format: &Format, bytes: &[u8]) -> Result<Image, String> {
    let d = read_document(format, bytes, &[])?;
    let (pixels, _) = d.frames.into_iter().next().unwrap_or_default();
    Ok(Image {
        width: d.width,
        height: d.height,
        pixels,
    })
}

/// Writes frame `shown` of `doc` with a script format; the script sees every frame.
/// `set` changes settings.
///
/// # Errors
///
/// The script fails, has no `write`, or does not return a string.
pub fn write_document(
    format: &Format,
    doc: &Document,
    shown: usize,
    set: &[(String, String)],
) -> Result<Vec<u8>, String> {
    let lua = state(TIME_LIMIT);
    let f = function(&lua, format, "write")?;
    let run = || -> mlua::Result<Value> {
        let image = |px: &[u8], d: u16| -> mlua::Result<Table> {
            let t = lua.create_table()?;
            t.set("width", doc.width)?;
            t.set("height", doc.height)?;
            t.set("pixels", lua.create_string(px)?)?;
            t.set("duration", d)?;
            Ok(t)
        };
        let (px, d) = doc
            .frames
            .get(shown)
            .or_else(|| doc.frames.first())
            .ok_or_else(|| mlua::Error::runtime("the document has no frames"))?;
        let t = image(px, *d)?;
        let frames = lua.create_table()?;
        for (px, d) in &doc.frames {
            frames.push(image(px, *d)?)?;
        }
        t.set("frames", frames)?;
        let opts = options(&lua, format, set)?;
        f.call((t, opts))
    };
    match run().map_err(|e| e.to_string())? {
        Value::String(s) => Ok(s.as_bytes().to_vec()),
        v => Err(format!(
            "{}: write returned {} instead of the file's bytes as a string",
            place(&f, format),
            v.type_name()
        )),
    }
}

/// Writes an image with a script format.
///
/// # Errors
///
/// The script fails, has no `write`, or does not return a string.
pub fn write(format: &Format, img: &Image) -> Result<Vec<u8>, String> {
    let doc = Document {
        width: img.width,
        height: img.height,
        frames: vec![(img.pixels.clone(), 100)],
    };
    write_document(format, &doc, 0, &[])
}

/// `bytes` read with `format` as a sprite: one layer, a frame for each frame read.
///
/// # Errors
///
/// As [`read_document`], or the document is larger than `limits`.
pub fn open_sprite(
    format: &Format,
    bytes: &[u8],
    set: &[(String, String)],
    limits: &xd_art_fmt::container::Limits,
) -> Result<xd_art_doc::sprite::Sprite, String> {
    use xd_art_doc::color::{ColorMode, pack};
    use xd_art_doc::image::Image as DocImage;
    let d = read_document(format, bytes, set)?;
    if d.width > limits.side || d.height > limits.side {
        return Err("the image is larger than the limit".into());
    }
    let mut s = xd_art_doc::sprite::Sprite::new(d.width, d.height, ColorMode::Rgba)
        .map_err(|e| e.to_string())?;
    let layer = s.image_layers()[0];
    for (i, (px, dur)) in d.frames.iter().enumerate() {
        if i > 0 {
            s.add_frame(i);
        }
        let mut img =
            DocImage::new(d.width, d.height, ColorMode::Rgba).map_err(|e| e.to_string())?;
        for (n, c) in px.chunks_exact(4).enumerate() {
            let n = n as u32;
            img.put(n % d.width, n / d.width, pack([c[0], c[1], c[2], c[3]]));
        }
        s.put_cel(layer, i, img, (0, 0), 255)
            .map_err(|e| e.to_string())?;
        s.set_duration(i..=i, *dur).map_err(|e| e.to_string())?;
    }
    s.clear_history();
    Ok(s)
}

/// `s` written with `format`, frame `shown` being the one saved by single image
/// formats; the script sees every frame, as it looks with all layers.
///
/// # Errors
///
/// As [`write_document`].
pub fn write_sprite(
    format: &Format,
    s: &xd_art_doc::sprite::Sprite,
    shown: usize,
    set: &[(String, String)],
) -> Result<Vec<u8>, String> {
    let (w, h) = s.size();
    let frames = (0..s.frame_count())
        .map(|i| {
            let r = xd_art_fmt::formats::Raster::of_frame(s, i);
            (
                r.rgba().into_iter().flatten().collect(),
                s.frames()[i].duration,
            )
        })
        .collect();
    let doc = Document {
        width: w,
        height: h,
        frames,
    };
    write_document(format, &doc, shown, set)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script(name: &str, code: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xd-art-luafmt-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, code).unwrap();
        p
    }

    const GRAY: &str = r#"
xd.format {
  name = "gray",
  extensions = { ".GRY" },
  read = function(bytes)
    local w, h = bytes:byte(1), bytes:byte(2)
    local px = {}
    for i = 1, w * h do
      local v = bytes:byte(2 + i)
      px[#px + 1] = string.char(v, v, v, 255)
    end
    return { width = w, height = h, pixels = table.concat(px) }
  end,
  write = function(img)
    local out = { string.char(img.width, img.height) }
    for i = 1, img.width * img.height do
      out[#out + 1] = img.pixels:sub(4 * i - 3, 4 * i - 3)
    end
    return table.concat(out)
  end,
}
"#;

    #[test]
    fn a_script_format_reads_and_writes() {
        let p = script("gray.lua", GRAY);
        let f = load(&p).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].extensions, vec!["gry"]);
        assert!(f[0].reads && f[0].writes);
        assert!(f[0].matches(Path::new("a.Gry")));
        let img = read(&f[0], &[2, 1, 10, 200]).unwrap();
        assert_eq!(img.pixels, vec![10, 10, 10, 255, 200, 200, 200, 255]);
        assert_eq!(write(&f[0], &img).unwrap(), vec![2, 1, 10, 200]);
    }

    #[test]
    fn errors_name_the_script_and_line() {
        let p = script(
            "broken.lua",
            "xd.format { name = 'x', extensions = {'x'},\n read = function(b) return nil + 1 end }\n",
        );
        let f = load(&p).unwrap();
        let e = read(&f[0], b"").unwrap_err();
        assert!(e.contains("broken.lua:2"), "{e}");
        let p = script("syntax.lua", "xd.format {\n name = \n");
        let e = load(&p).unwrap_err();
        assert!(e.contains("syntax.lua"), "{e}");
        let p = script("noext.lua", "xd.format { name = 'y' }");
        assert!(load(&p).unwrap_err().contains("no extensions"));
    }

    #[test]
    fn wrong_sizes_are_refused() {
        let p = script(
            "short.lua",
            "xd.format { name = 's', extensions = {'s'}, read = function() return { width = 2, height = 2, pixels = 'abcd' } end }",
        );
        let f = load(&p).unwrap();
        assert!(!f[0].writes);
        let e = read(&f[0], b"").unwrap_err();
        assert!(e.contains("16 bytes"), "{e}");
        assert!(
            write(
                &f[0],
                &Image {
                    width: 1,
                    height: 1,
                    pixels: vec![0; 4]
                }
            )
            .is_err()
        );
    }

    #[test]
    fn a_folder_loads_every_script() {
        let dir = std::env::temp_dir().join(format!("xd-art-luadir-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.lua"), GRAY).unwrap();
        std::fs::write(dir.join("b.lua"), "error('nope')").unwrap();
        std::fs::write(dir.join("notes.txt"), "").unwrap();
        let (formats, errors) = load_dir(&dir);
        assert_eq!(formats.len(), 1);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("nope"));
        std::fs::remove_dir_all(&dir).ok();
    }

    fn example(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/formats")
            .join(name)
    }

    #[test]
    fn the_ppm_example_round_trips() {
        let f = load(&example("ppm.lua")).unwrap().remove(0);
        let img = Image {
            width: 3,
            height: 2,
            pixels: vec![
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, //
                10, 20, 30, 255, 200, 100, 50, 255, 0, 0, 0, 255,
            ],
        };
        let bytes = write(&f, &img).unwrap();
        assert!(bytes.starts_with(
            b"P6
3 2
255
"
        ));
        assert_eq!(read(&f, &bytes).unwrap(), img);
        // Comments and line breaks anywhere in the header.
        let mut commented = b"P6 # made by hand
3
2 255
"
        .to_vec();
        commented.extend_from_slice(&bytes[bytes.len() - 18..]);
        assert_eq!(read(&f, &commented).unwrap(), img);
        assert!(
            read(
                &f,
                b"P3
1 1
255
1 2 3"
            )
            .unwrap_err()
            .contains("P6")
        );
    }

    #[test]
    fn the_c_array_example_writes_a_header_and_reads_it_back() {
        let f = load(&example("c-array.lua")).unwrap().remove(0);
        assert!(f.writes && f.reads);
        let img = Image {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 1, 2, 3, 0],
        };
        let text = String::from_utf8(write(&f, &img).unwrap()).unwrap();
        assert!(text.contains("#define SPRITE_WIDTH 2"));
        assert!(text.contains("0xFFFF0000, 0x00010203,"), "{text}");
        assert_eq!(
            read(&f, text.as_bytes()).unwrap(),
            img,
            "the same pixels back"
        );
        let doc = Document {
            width: 2,
            height: 1,
            frames: vec![(img.pixels.clone(), 100)],
        };
        let named = write_document(&f, &doc, 0, &[("name".into(), "hero".into())]).unwrap();
        let named = String::from_utf8(named).unwrap();
        assert!(named.contains("#define HERO_WIDTH 2") && named.contains("uint32_t hero["));
        assert_eq!(read(&f, named.as_bytes()).unwrap(), img);
        let e = write_document(&f, &doc, 0, &[("name".into(), "9 lives".into())]).unwrap_err();
        assert!(e.contains("must be a C name"), "{e}");
    }

    #[test]
    fn a_stuck_script_is_stopped() {
        let p = script(
            "loop.lua",
            "xd.format { name = 'l', extensions = {'l'}, read = function() while true do end end }",
        );
        let f = load(&p).unwrap();
        let lua = state(Duration::from_millis(50));
        let t = Instant::now();
        let e = function(&lua, &f[0], "read")
            .unwrap()
            .call::<Value>(())
            .unwrap_err()
            .to_string();
        assert!(e.contains("stopped after"), "{e}");
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    const FLIP: &str = r#"
xd.format {
  name = "flip",
  extensions = { "flip" },
  options = {
    { type = "number", id = "repeat", value = 1 },
    { type = "check", id = "loud", value = false },
  },
  read = function(bytes, options)
    local frames = {}
    for i = 1, #bytes do
      local v = bytes:byte(i)
      frames[#frames + 1] = { pixels = string.char(v, v, v, 255), duration = 40 * i }
    end
    return { width = 1, height = 1, frames = frames }
  end,
  write = function(image, options)
    local out = {}
    for _ = 1, options["repeat"] do
      for _, f in ipairs(image.frames) do out[#out + 1] = f.pixels:sub(1, 1) end
    end
    if options.loud then out[#out + 1] = "!" end
    return table.concat(out)
  end,
}
"#;

    #[test]
    fn a_script_format_reads_and_writes_whole_documents_with_options() {
        let p = script("flip.lua", FLIP);
        let f = &load(&p).unwrap()[0];
        assert_eq!(f.settings.len(), 2);
        assert_eq!(
            (f.settings[0].id.as_str(), f.settings[0].value.as_str()),
            ("repeat", "1")
        );
        let d = read_document(f, &[10, 20, 30], &[]).unwrap();
        assert_eq!(d.frames.len(), 3);
        assert_eq!(d.frames[2], (vec![30, 30, 30, 255], 120));
        assert_eq!(write_document(f, &d, 0, &[]).unwrap(), vec![10, 20, 30]);
        let set = [
            ("repeat".to_owned(), "2".to_owned()),
            ("loud".to_owned(), "true".to_owned()),
        ];
        assert_eq!(
            write_document(f, &d, 0, &set).unwrap(),
            b"\x0a\x14\x1e\x0a\x14\x1e!"
        );
        let s = open_sprite(f, &[1, 2], &[], &xd_art_fmt::container::Limits::default()).unwrap();
        assert_eq!((s.frame_count(), s.frames()[1].duration), (2, 80));
        assert_eq!(write_sprite(f, &s, 1, &[]).unwrap(), vec![1, 2]);
    }

    #[test]
    fn what_a_script_returns_is_checked_and_points_at_its_function() {
        let cases = [
            ("read = function() return 5 end", "returned integer instead"),
            (
                "read = function() return { width = 2, height = 1, pixels = 'abcd' } end",
                "needs 8 bytes",
            ),
            (
                "read = function() return { width = 1, height = 1, frames = {} } end",
                "no frames",
            ),
            (
                "read = function() return { width = 1, height = 1, frames = { { pixels = 'abcd', duration = 0 } } } end",
                "1 to 65535",
            ),
        ];
        for (n, (body, says)) in cases.iter().enumerate() {
            let code =
                format!("xd.format {{\n  name = 'bad', extensions = {{ 'bad' }},\n  {body},\n}}\n");
            let p = script(&format!("bad{n}.lua"), &code);
            let f = &load(&p).unwrap()[0];
            let e = read_document(f, b"x", &[]).unwrap_err();
            assert!(e.contains(says), "{body}: {e}");
            assert!(
                e.contains(&format!("bad{n}.lua:3")),
                "names the line of read: {e}"
            );
        }
        let p = script(
            "badw.lua",
            "xd.format { name = 'w', extensions = { 'w' }, write = function() return {} end }",
        );
        let f = &load(&p).unwrap()[0];
        let img = Image {
            width: 1,
            height: 1,
            pixels: vec![0; 4],
        };
        assert!(
            write(f, &img)
                .unwrap_err()
                .contains("returned table instead of the file's bytes")
        );
    }
}
