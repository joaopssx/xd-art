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
//! pixel (red, green, blue, alpha), rows from the top. `read` gets the file's bytes as a
//! string and returns an image; `write` gets an image and returns the file's bytes.
//! Either can be left out for a format that only reads or only writes.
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
    Ok(Format {
        name,
        extensions,
        reads: has("read"),
        writes: has("write"),
        script: script.to_path_buf(),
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

/// Reads a file with a script format.
///
/// # Errors
///
/// The script fails, has no `read`, or returns something that is not an image of the
/// size it says.
pub fn read(format: &Format, bytes: &[u8]) -> Result<Image, String> {
    let lua = state(TIME_LIMIT);
    let f = function(&lua, format, "read")?;
    let arg = lua.create_string(bytes).map_err(|e| e.to_string())?;
    let t: Table = f.call(arg).map_err(|e| e.to_string())?;
    let width: u32 = t.get("width").map_err(|e| bad(format, &e.to_string()))?;
    let height: u32 = t.get("height").map_err(|e| bad(format, &e.to_string()))?;
    let pixels: mlua::LuaString = t.get("pixels").map_err(|e| bad(format, &e.to_string()))?;
    let pixels = pixels.as_bytes().to_vec();
    if width == 0 || height == 0 {
        return Err(bad(format, "the image is empty"));
    }
    if pixels.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err(bad(
            format,
            &format!(
                "{width} x {height} needs {} bytes of pixels, got {}",
                u64::from(width) * u64::from(height) * 4,
                pixels.len()
            ),
        ));
    }
    Ok(Image {
        width,
        height,
        pixels,
    })
}

fn bad(format: &Format, why: &str) -> String {
    format!("format {} returned a bad image: {why}", format.name)
}

/// Writes an image with a script format.
///
/// # Errors
///
/// The script fails, has no `write`, or does not return a string.
pub fn write(format: &Format, img: &Image) -> Result<Vec<u8>, String> {
    let lua = state(TIME_LIMIT);
    let f = function(&lua, format, "write")?;
    let t = lua.create_table().map_err(|e| e.to_string())?;
    t.set("width", img.width).map_err(|e| e.to_string())?;
    t.set("height", img.height).map_err(|e| e.to_string())?;
    t.set(
        "pixels",
        lua.create_string(&img.pixels).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let out: mlua::LuaString = f.call(t).map_err(|e| e.to_string())?;
    Ok(out.as_bytes().to_vec())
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
    fn the_c_array_example_writes_a_header() {
        let f = load(&example("c-array.lua")).unwrap().remove(0);
        assert!(f.writes && !f.reads);
        let img = Image {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 1, 2, 3, 0],
        };
        let text = String::from_utf8(write(&f, &img).unwrap()).unwrap();
        assert!(text.contains("#define SPRITE_WIDTH 2"));
        assert!(text.contains("0xFFFF0000, 0x00010203,"), "{text}");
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
}
