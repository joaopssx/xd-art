//! Files and folders, within what the script was allowed.
//!
//! Document scripts get no `io` library and no `os` calls that touch files or other
//! programs (see [`sandbox`]); the `fs` table is their only way to files, and every
//! call in it checks the script's permissions and root folder first:
//!
//! - reading (`read`): `fs.read(path)` (the whole file as a string), `fs.list(folder)`
//!   (the names in it, sorted), `fs.exists(path)`, `fs.info(path)` (a table with
//!   `size`, `isFolder` and `modified`, seconds since 1970)
//! - writing (`write`): `fs.write(path, text)`, `fs.append(path, text)`,
//!   `fs.mkdir(path)` (with the folders above it), `fs.copy(from, to)` (also reads),
//!   `fs.move(from, to)`, `fs.remove(path)` (a file, or an empty folder)

use mlua::{Lua, Table};

use super::perm::Need;
use super::{Shared, fail};

/// Takes away what would let a script reach files or programs without asking: the
/// `io` library is never loaded, and of `os` only the clock and dates stay. `dofile`
/// and `loadfile` go too, and `load` reads text only, never compiled chunks.
pub fn sandbox(lua: &Lua) -> mlua::Result<()> {
    let g = lua.globals();
    if let Ok(os) = g.get::<Table>("os") {
        for k in [
            "execute",
            "exit",
            "getenv",
            "remove",
            "rename",
            "setlocale",
            "tmpname",
        ] {
            os.set(k, mlua::Value::Nil)?;
        }
    }
    g.set("dofile", mlua::Value::Nil)?;
    g.set("loadfile", mlua::Value::Nil)?;
    let load: mlua::Function = g.get("load")?;
    g.set(
        "load",
        lua.create_function(
            move |_,
                  (chunk, name, _mode, env): (
                mlua::Value,
                mlua::Value,
                mlua::Value,
                mlua::Value,
            )| { load.call::<mlua::MultiValue>((chunk, name, "t", env)) },
        )?,
    )?;
    Ok(())
}

fn io(path: &str, e: &std::io::Error) -> mlua::Error {
    fail(format!("{path}: {e}"))
}

/// Puts the `fs` table in `lua`.
pub fn install(lua: &Lua, ctx: &Shared) -> mlua::Result<()> {
    let t = lua.create_table()?;
    let c = ctx.clone();
    t.set(
        "read",
        lua.create_function(move |lua, path: String| {
            let p = c.borrow().grants.path(Need::Read, &path)?;
            let bytes = std::fs::read(&p).map_err(|e| io(&path, &e))?;
            lua.create_string(bytes)
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "list",
        lua.create_function(move |_, path: String| {
            let p = c.borrow().grants.path(Need::Read, &path)?;
            let mut names: Vec<String> = std::fs::read_dir(&p)
                .map_err(|e| io(&path, &e))?
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            Ok(names)
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "exists",
        lua.create_function(move |_, path: String| {
            Ok(c.borrow().grants.path(Need::Read, &path)?.exists())
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "info",
        lua.create_function(move |lua, path: String| {
            let p = c.borrow().grants.path(Need::Read, &path)?;
            let m = std::fs::metadata(&p).map_err(|e| io(&path, &e))?;
            let info = lua.create_table()?;
            info.set("size", m.len())?;
            info.set("isFolder", m.is_dir())?;
            let modified = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            info.set("modified", modified)?;
            Ok(info)
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "write",
        lua.create_function(move |_, (path, text): (String, mlua::LuaString)| {
            let p = c.borrow().grants.path(Need::Write, &path)?;
            std::fs::write(&p, text.as_bytes()).map_err(|e| io(&path, &e))
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "append",
        lua.create_function(move |_, (path, text): (String, mlua::LuaString)| {
            use std::io::Write as _;
            let p = c.borrow().grants.path(Need::Write, &path)?;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&p)
                .map_err(|e| io(&path, &e))?;
            f.write_all(&text.as_bytes()).map_err(|e| io(&path, &e))
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "mkdir",
        lua.create_function(move |_, path: String| {
            // The folders above may not exist yet: check the root against the path as
            // given, made absolute.
            let g = c.borrow().grants.clone();
            g.check(Need::Write)?;
            let abs = std::path::absolute(&path).map_err(|e| io(&path, &e))?;
            if let Some(root) = &g.root {
                let root = root.canonicalize().unwrap_or_else(|_| root.clone());
                let mut probe = abs.clone();
                while !probe.exists() {
                    if !probe.pop() {
                        break;
                    }
                }
                let real = probe.canonicalize().unwrap_or(probe);
                if !real.starts_with(&root)
                    || abs
                        .components()
                        .any(|c| c == std::path::Component::ParentDir)
                {
                    return Err(fail(format!(
                        "{path} is outside the folder this script may use ({})",
                        root.display()
                    )));
                }
            }
            std::fs::create_dir_all(&abs).map_err(|e| io(&path, &e))
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "copy",
        lua.create_function(move |_, (from, to): (String, String)| {
            let (a, b) = {
                let x = c.borrow();
                (
                    x.grants.path(Need::Read, &from)?,
                    x.grants.path(Need::Write, &to)?,
                )
            };
            std::fs::copy(&a, &b).map(|_| ()).map_err(|e| io(&from, &e))
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "move",
        lua.create_function(move |_, (from, to): (String, String)| {
            let (a, b) = {
                let x = c.borrow();
                (
                    x.grants.path(Need::Write, &from)?,
                    x.grants.path(Need::Write, &to)?,
                )
            };
            std::fs::rename(&a, &b).map_err(|e| io(&from, &e))
        })?,
    )?;
    let c = ctx.clone();
    t.set(
        "remove",
        lua.create_function(move |_, path: String| {
            let p = c.borrow().grants.path(Need::Write, &path)?;
            if p.is_dir() {
                std::fs::remove_dir(&p)
            } else {
                std::fs::remove_file(&p)
            }
            .map_err(|e| io(&path, &e))
        })?,
    )?;
    lua.globals().set("fs", t)
}

#[cfg(test)]
mod tests {
    use super::super::perm::{Grants, Need};
    use super::super::tests::{go, sprite};
    use super::super::{Rules, Start, run};

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("xd-art-fs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn files_inside_the_root_are_read_and_written() {
        let d = temp("ok");
        let root = d.to_string_lossy().replace('\\', "/");
        let code = format!(
            r"
            -- permissions: read, write
            fs.mkdir('{root}/a/b')
            fs.write('{root}/a/b/one.txt', 'hello')
            fs.append('{root}/a/b/one.txt', ' there')
            assert(fs.read('{root}/a/b/one.txt') == 'hello there')
            fs.copy('{root}/a/b/one.txt', '{root}/two.txt')
            fs.move('{root}/two.txt', '{root}/three.txt')
            assert(not fs.exists('{root}/two.txt') and fs.exists('{root}/three.txt'))
            local i = fs.info('{root}/three.txt')
            assert(i.size == 11 and not i.isFolder and i.modified > 0)
            local names = fs.list('{root}')
            assert(#names == 2 and names[1] == 'a' and names[2] == 'three.txt')
            fs.remove('{root}/three.txt')
            assert(#fs.list('{root}') == 1)
            "
        );
        let rules = Rules {
            grants: Grants {
                needs: [Need::Read, Need::Write].into(),
                root: Some(d.clone()),
            },
            ..Rules::default()
        };
        run(sprite(), Start::default(), &code, "fs.lua", &rules).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn reading_outside_the_root_or_without_permission_is_refused() {
        let d = temp("out");
        let inner = d.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(d.join("secret.txt"), "no").unwrap();
        let root = d.to_string_lossy().replace('\\', "/");
        let rules = Rules {
            grants: Grants {
                needs: [Need::Read, Need::Write].into(),
                root: Some(inner),
            },
            ..Rules::default()
        };
        for (code, says) in [
            (format!("fs.read('{root}/secret.txt')"), "outside"),
            (format!("fs.read('{root}/inner/../secret.txt')"), "outside"),
            (format!("fs.mkdir('{root}/inner/../escape')"), "outside"),
            (format!("fs.write('{root}/x.txt', 'x')"), "outside"),
        ] {
            let code = format!("-- permissions: read, write\n{code}");
            let f = run(sprite(), Start::default(), &code, "fs.lua", &rules).unwrap_err();
            assert!(f.message.contains(says), "{code}: {}", f.message);
        }
        // Declared but not allowed: refused. Not declared: not there at all.
        go("assert(fs.read == nil)").unwrap();
        let f = go(&format!(
            "-- permissions: read\nfs.read('{root}/secret.txt')"
        ))
        .unwrap_err();
        assert!(
            f.message.contains("no permission to read files"),
            "{}",
            f.message
        );
        assert!(!d.join("escape").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_lua_libraries_that_reach_files_are_gone() {
        go(r"
            assert(io == nil)
            assert(os.execute == nil and os.remove == nil and os.rename == nil and os.exit == nil)
            assert(os.getenv == nil and dofile == nil and loadfile == nil)
            assert(type(os.time()) == 'number' and type(os.clock()) == 'number')
            assert(load('return 1 + 1')() == 2)
            local f = load(string.dump(function() return 1 end))
            assert(f == nil, 'compiled chunks are refused')
        ")
        .unwrap();
    }
}
