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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_strings_escape_what_json_needs() {
        assert_eq!(json("a\"b\\c\nd\te\u{1}"), r#""a\"b\\c\nd\te\u0001""#);
    }
}
