//! A script's header: what it says about itself in its first comment lines.
//!
//! ```lua
//! -- name: Batch resize
//! -- description: Resizes every PNG it is given to 32 by 32.
//! -- permissions: read, write
//! -- limit: 120
//! ```
//!
//! The header is the comment lines at the top (after any blank lines), each
//! `-- key: value`; it ends at the first line that is not a comment. Keys it does not know are kept, for the parts of
//! Studio that read them (events, shortcuts). The permissions a script declares are the
//! most it can ever have: a function needing one it did not declare does not exist for
//! it, whatever the user allows.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use super::perm::Need;

/// The longest time limit a header can ask for.
pub const MAX_LIMIT: Duration = Duration::from_secs(600);

/// What a script's header says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// Its name, when it gives one.
    pub name: Option<String>,
    /// What it does.
    pub description: Option<String>,
    /// The permissions it declares.
    pub permissions: BTreeSet<Need>,
    /// The time limit it asks for, at most [`MAX_LIMIT`].
    pub limit: Option<Duration>,
    /// Every other `key: value`, keys in lower case.
    pub other: BTreeMap<String, String>,
}

impl Header {
    /// The header of `code`.
    ///
    /// # Errors
    ///
    /// A permission it does not know, or a limit that is not a number of seconds; the
    /// message names the line.
    pub fn parse(code: &str) -> Result<Self, String> {
        let mut h = Self::default();
        let mut started = false;
        for (n, line) in code.lines().enumerate() {
            let line = line.trim();
            if (line.starts_with("#!") && n == 0) || (line.is_empty() && !started) {
                continue;
            }
            started = true;
            let Some(body) = line.strip_prefix("--") else {
                break;
            };
            let Some((key, value)) = body.trim().split_once(':') else {
                continue;
            };
            let (key, value) = (key.trim().to_ascii_lowercase(), value.trim());
            match key.as_str() {
                "name" => h.name = Some(value.to_owned()),
                "description" => h.description = Some(value.to_owned()),
                "permissions" => {
                    for p in value
                        .split([',', ' '])
                        .map(str::trim)
                        .filter(|p| !p.is_empty())
                    {
                        let need = Need::from_name(p).ok_or_else(|| {
                            format!(
                                "line {}: {p} is not a permission; read, write, fetch, serve or run",
                                n + 1
                            )
                        })?;
                        h.permissions.insert(need);
                    }
                }
                "limit" => {
                    let s: f64 = value
                        .trim_end_matches(['s', ' '])
                        .parse()
                        .map_err(|_| format!("line {}: the limit is a number of seconds", n + 1))?;
                    if s.is_nan() || s <= 0.0 {
                        return Err(format!("line {}: the limit is a number of seconds", n + 1));
                    }
                    // Clamped first: an infinite or huge number would not fit a Duration.
                    h.limit = Some(Duration::from_secs_f64(s.min(MAX_LIMIT.as_secs_f64())));
                }
                k if k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') => {
                    h.other.insert(key, value.to_owned());
                }
                _ => {}
            }
        }
        Ok(h)
    }
}

/// The functions each permission makes exist, as `table.function`.
pub const GUARDED: &[(Need, &str, &str)] = &[
    (Need::Read, "fs", "read"),
    (Need::Read, "fs", "list"),
    (Need::Read, "fs", "exists"),
    (Need::Read, "fs", "info"),
    (Need::Read, "image", "load"),
    (Need::Read, "app", "open"),
    (Need::Write, "fs", "write"),
    (Need::Write, "fs", "append"),
    (Need::Write, "fs", "mkdir"),
    (Need::Write, "fs", "copy"),
    (Need::Write, "fs", "move"),
    (Need::Write, "fs", "remove"),
    (Need::Fetch, "net", "fetch"),
    (Need::Serve, "net", "serve"),
    (Need::Run, "process", "run"),
    (Need::Run, "process", "spawn"),
];

/// Takes away the functions of every permission `declared` does not hold. Saving and
/// commands that write files keep existing and fail on the missing grant, since they
/// are methods of objects every script has.
pub fn hide(lua: &mlua::Lua, declared: &BTreeSet<Need>) -> mlua::Result<()> {
    let g = lua.globals();
    for (need, table, name) in GUARDED {
        if declared.contains(need) {
            continue;
        }
        if let Ok(t) = g.get::<mlua::Table>(*table) {
            t.set(*name, mlua::Value::Nil)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::perm::{Grants, Need};
    use super::super::tests::sprite;
    use super::super::{Rules, Start, run};
    use super::*;

    #[test]
    fn the_header_is_the_comment_lines_at_the_top() {
        let h = Header::parse(
            "#!/usr/bin/env xd-art\n-- name: Shadow\n-- Description: a dark copy\n--permissions: read,write\n-- limit: 90s\n-- events: save\n\n-- permissions: run\nprint(1)",
        )
        .unwrap();
        assert_eq!(h.name.as_deref(), Some("Shadow"));
        assert_eq!(h.description.as_deref(), Some("a dark copy"));
        assert_eq!(h.permissions, [Need::Read, Need::Write].into());
        assert_eq!(h.limit, Some(Duration::from_secs(90)));
        assert_eq!(h.other["events"], "save");
        assert_eq!(Header::parse("print(1)").unwrap(), Header::default());
        assert_eq!(
            Header::parse("-- limit: 9999").unwrap().limit,
            Some(MAX_LIMIT)
        );
        assert!(
            Header::parse("-- name: x\n-- permissions: read, fly")
                .unwrap_err()
                .contains("line 2: fly")
        );
        assert!(
            Header::parse("-- limit: soon")
                .unwrap_err()
                .contains("seconds")
        );
        assert_eq!(
            Header::parse("-- limit: inf").unwrap().limit,
            Some(MAX_LIMIT)
        );
        assert!(Header::parse("-- limit: NaN").is_err());
        assert!(Header::parse("-- limit: -3").is_err());
    }

    #[test]
    fn functions_of_undeclared_permissions_do_not_exist() {
        let all = Rules {
            grants: Grants::of(&Need::ALL),
            ..Rules::default()
        };
        let code = "-- permissions: read\nassert(fs.read ~= nil and fs.list ~= nil)\nassert(fs.write == nil and fs.remove == nil and process.run == nil)\nassert(image.load ~= nil)";
        run(sprite(), Start::default(), code, "h.lua", &all).unwrap();
        let code = "assert(fs.read == nil and app.open == nil and image.load == nil)\nassert(image.new ~= nil and app.newSprite ~= nil)";
        run(sprite(), Start::default(), code, "h.lua", &all).unwrap();
        let f = run(
            sprite(),
            Start::default(),
            "-- permissions: read, swim\n",
            "h.lua",
            &all,
        )
        .unwrap_err();
        assert!(f.message.contains("h.lua: line 1: swim"), "{}", f.message);
    }

    #[test]
    fn declared_but_not_granted_is_refused() {
        let f = run(
            sprite(),
            Start::default(),
            "-- permissions: read\nfs.read('x')",
            "h.lua",
            &Rules::default(),
        )
        .unwrap_err();
        assert!(
            f.message.contains("no permission to read files"),
            "{}",
            f.message
        );
    }

    #[test]
    fn the_header_limit_applies() {
        let t = std::time::Instant::now();
        let f = run(
            sprite(),
            Start::default(),
            "-- limit: 0.2\nwhile true do end",
            "h.lua",
            &Rules::default(),
        )
        .unwrap_err();
        assert!(f.message.contains("0.2 seconds"), "{}", f.message);
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
