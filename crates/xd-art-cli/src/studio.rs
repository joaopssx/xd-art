//! Studio's document scripts without a window.
//!
//! The same objects scripts have in Studio exist here. Nothing can ask the user, so the
//! permissions a script may use are given with `--allow` (and kept inside `--root`
//! when it is given), and dialogs give their starting values. Exit codes: 0 when
//! everything worked, 1 when a script or a file failed, 2 for a mistake in the command
//! line. With `--json`, each result is one JSON object on its own line.

use std::path::{Path, PathBuf};

use lexopt::prelude::*;
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;
use xd_art_lua::studio::perm::{Grants, Need};
use xd_art_lua::studio::{Rules, Start};
use xd_art_text::{fill, tr};

use crate::Usage;

/// `s` as a JSON string, quotes included.
pub fn json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A list of JSON strings.
fn json_list(items: &[String]) -> String {
    format!(
        "[{}]",
        items.iter().map(|s| json(s)).collect::<Vec<_>>().join(",")
    )
}

/// What `--allow`, `--root` and `--limit` set.
#[derive(Default)]
struct Access {
    grants: Grants,
    limit: Option<std::time::Duration>,
}

impl Access {
    /// `--allow a,b`: the permissions scripts may use.
    fn allow(&mut self, list: &str) -> Result<(), Usage> {
        for n in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let need = Need::from_name(n).ok_or_else(|| {
                Usage(fill(
                    tr("{0} is not a permission; read, write, fetch, serve or run"),
                    &[&n],
                ))
            })?;
            self.grants.needs.insert(need);
        }
        Ok(())
    }

    /// `--limit s`.
    fn limit(&mut self, secs: f64) {
        self.limit = Some(std::time::Duration::from_secs_f64(secs.clamp(0.1, 600.0)));
    }

    fn rules(&self, args: Vec<String>, path: Option<PathBuf>) -> Rules {
        let mut r = Rules {
            grants: self.grants.clone(),
            args,
            path,
            ..Rules::default()
        };
        if let Some(l) = self.limit {
            r.limit = l;
        }
        r
    }
}

/// The document a script works on: the file `on`, or a blank 32 by 32 sprite.
fn document(on: Option<&Path>) -> Result<Sprite, String> {
    match on {
        Some(p) => {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            xd_art_fmt::formats::kind::open(&bytes, p, &xd_art_fmt::container::Limits::default())
                .map_err(|e| format!("{}: {e}", p.display()))
        }
        None => Sprite::new(32, 32, ColorMode::Rgba).map_err(|e| e.to_string()),
    }
}

/// Where the user would be in `s`: its first frame, its top image layer.
fn start(s: &Sprite) -> Start {
    Start {
        layer: s.image_layers().last().copied(),
        ..Start::default()
    }
}

/// `xd-art-cli script <file.lua> [--on <sprite>] [--allow <list>] [--root <dir>]
/// [--limit <s>] [--json] [args]...`
///
/// # Errors
///
/// A mistake in the command line.
pub fn script(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let mut file: Option<PathBuf> = None;
    let mut on: Option<PathBuf> = None;
    let mut as_json = false;
    let mut access = Access::default();
    let mut args = Vec::new();
    while let Some(arg) = p.next()? {
        match arg {
            Long("allow") => access.allow(&p.value()?.string()?)?,
            Long("root") => access.grants.root = Some(PathBuf::from(p.value()?)),
            Long("limit") => access.limit(p.value()?.parse()?),
            Long("on") => on = Some(PathBuf::from(p.value()?)),
            Long("json") => as_json = true,
            Value(v) if file.is_none() => file = Some(PathBuf::from(v)),
            Value(v) => args.push(v.string()?),
            other => return Err(other.unexpected().into()),
        }
    }
    let file = file.ok_or_else(|| Usage(tr("script needs a .lua file").into()))?;
    let name = file.file_name().map_or_else(
        || file.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    let result = std::fs::read_to_string(&file)
        .map_err(|e| format!("{}: {e}", file.display()))
        .and_then(|code| {
            let s = document(on.as_deref())?;
            let at = start(&s);
            xd_art_lua::studio::run(s, at, &code, &name, &access.rules(args, on.clone())).map_err(
                |f| {
                    for l in &f.log {
                        if !as_json {
                            println!("{l}");
                        }
                    }
                    f.message
                },
            )
        });
    match result {
        Ok(o) => {
            if as_json {
                println!(
                    "{{\"script\":{},\"ok\":true,\"log\":{},\"queued\":{},\"opened\":{}}}",
                    json(&name),
                    json_list(&o.log),
                    json_list(&o.queued),
                    o.opened.len()
                );
            } else {
                for l in &o.log {
                    println!("{l}");
                }
                if !o.queued.is_empty() {
                    eprintln!(
                        "{}",
                        fill(tr("skipped without a window: {0}"), &[&o.queued.join(", ")])
                    );
                }
            }
            Ok(true)
        }
        Err(e) => {
            if as_json {
                println!(
                    "{{\"script\":{},\"ok\":false,\"error\":{}}}",
                    json(&name),
                    json(&e)
                );
            } else {
                eprintln!("{e}");
            }
            Ok(false)
        }
    }
}

/// A command line value as a Lua value: a whole number, `true` or `false`, or text.
fn lua_value(v: &str) -> String {
    if v.parse::<i64>().is_ok() || v == "true" || v == "false" {
        v.to_owned()
    } else {
        // Rust's escapes (\", \\, \n, \u{..}) are Lua 5.4's too.
        format!("{v:?}")
    }
}

/// `xd-art-cli command <Name> [key=value]... <files>... (--out <folder> | --in-place)
/// [--json]`: runs one Studio command on every file, with the same parameters, and
/// saves each result.
///
/// # Errors
///
/// A mistake in the command line: no such command, no files, nowhere to save.
pub fn command(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let mut name: Option<String> = None;
    let mut params: Vec<(String, String)> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut out: Option<PathBuf> = None;
    let mut in_place = false;
    let mut as_json = false;
    while let Some(arg) = p.next()? {
        match arg {
            Long("out") | Short('o') => out = Some(PathBuf::from(p.value()?)),
            Long("in-place") => in_place = true,
            Long("json") => as_json = true,
            Value(v) if name.is_none() => name = Some(v.string()?),
            Value(v) => {
                let v = v.string()?;
                match v.split_once('=') {
                    Some((k, x)) if !Path::new(&v).exists() && !k.is_empty() => {
                        params.push((k.to_owned(), x.to_owned()));
                    }
                    _ => files.push(PathBuf::from(v)),
                }
            }
            other => return Err(other.unexpected().into()),
        }
    }
    let name =
        name.ok_or_else(|| Usage(tr("command needs a command name, like SelectAll").into()))?;
    if xd_art_lua::studio::commands::find(&name).is_none() {
        return Err(Usage(fill(
            tr("{0} is not a command scripts run on documents; see docs/studio/commands.md"),
            &[&name],
        )));
    }
    if files.is_empty() {
        return Err(Usage(tr("command needs at least one file").into()));
    }
    if out.is_none() && !in_place {
        return Err(Usage(
            tr("command needs --out <folder> or --in-place").into(),
        ));
    }
    if let Some(d) = &out {
        std::fs::create_dir_all(d).map_err(|e| Usage(format!("{}: {e}", d.display())))?;
    }
    let table: Vec<String> = params
        .iter()
        .map(|(k, v)| format!("[{k:?}] = {}", lua_value(v)))
        .collect();
    let mut all_ok = true;
    for f in &files {
        let target = match &out {
            Some(d) => d.join(f.file_name().unwrap_or_default()),
            None => f.clone(),
        };
        let code = format!(
            "-- permissions: write\napp.command({name:?}, {{ {} }})\nsprite:saveCopy({:?})\n",
            table.join(", "),
            target.to_string_lossy()
        );
        let done = document(Some(f)).and_then(|s| {
            let at = start(&s);
            let rules = Rules {
                grants: Grants::of(&[Need::Write]),
                ..Rules::default()
            };
            xd_art_lua::studio::run(s, at, &code, &name, &rules)
                .map(|_| ())
                .map_err(|e| e.message)
        });
        all_ok &= done.is_ok();
        let (input, output) = (f.display().to_string(), target.display().to_string());
        match (&done, as_json) {
            (Ok(()), true) => println!(
                "{{\"input\":{},\"output\":{},\"ok\":true}}",
                json(&input),
                json(&output)
            ),
            (Err(e), true) => println!(
                "{{\"input\":{},\"output\":{},\"ok\":false,\"error\":{}}}",
                json(&input),
                json(&output),
                json(e)
            ),
            (Ok(()), false) => println!("{}", fill(tr("wrote {0}"), &[&output])),
            (Err(e), false) => eprintln!("{input}: {e}"),
        }
    }
    Ok(all_ok)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_values_become_lua_values() {
        assert_eq!(lua_value("3"), "3");
        assert_eq!(lua_value("true"), "true");
        assert_eq!(lua_value("gray"), "\"gray\"");
        assert_eq!(lua_value("a\"b"), "\"a\\\"b\"");
    }

    #[test]
    fn json_strings_escape_what_json_needs() {
        assert_eq!(json("a\"b\\c\nd\te\u{1}"), r#""a\"b\\c\nd\te\u0001""#);
    }
}
