//! A script's own storage, and other programs.
//!
//! - `storage.get(key)`, `storage.set(key, value)` (text, a number or a boolean; `nil`
//!   removes it) and `storage.keys()`: small settings a script keeps between runs. Each
//!   script has its own store, a JSON file the host picks ([`super::Rules::storage`]);
//!   a change is written at once, so it stays even if the script fails later. A store
//!   holds at most [`STORE_LIMIT`] bytes. Without a file the store lasts one run.
//! - `process.run(program, args, opts)` (needs `run`): starts `program` with the list
//!   `args`, never through a shell, waits for it (`opts.timeout` seconds, 30, at most
//!   600; a stopped script stops waiting and ends it) and returns `status`, `stdout`
//!   and `stderr` (each cut at 1 MiB). `process.spawn(program, args)` starts it and
//!   returns at once with its process id. Every start is written to the script's log,
//!   so the user sees what ran.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use mlua::{Lua, Table, Value};

use super::perm::Need;
use super::{Control, STOPPED, Shared, fail};

/// The largest store, in bytes of JSON.
pub const STORE_LIMIT: usize = 64 * 1024;

/// The largest output kept from a program, per stream.
const OUTPUT_LIMIT: u64 = 1 << 20;

/// The store in `file`, empty when there is none yet or it does not read.
fn load(file: Option<&Path>) -> serde_json::Map<String, serde_json::Value> {
    file.and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Puts `storage` and `process` in `lua`.
pub fn install(
    lua: &Lua,
    ctx: &Shared,
    file: Option<PathBuf>,
    control: &Control,
) -> mlua::Result<()> {
    let store = std::rc::Rc::new(std::cell::RefCell::new(load(file.as_deref())));
    let t = lua.create_table()?;
    let s = store.clone();
    t.set(
        "get",
        lua.create_function(move |lua, key: String| {
            Ok(match s.borrow().get(&key) {
                Some(serde_json::Value::String(v)) => Value::String(lua.create_string(v)?),
                Some(serde_json::Value::Bool(b)) => Value::Boolean(*b),
                Some(serde_json::Value::Number(n)) => match n.as_i64() {
                    Some(i) => Value::Integer(i),
                    None => Value::Number(n.as_f64().unwrap_or(0.0)),
                },
                _ => Value::Nil,
            })
        })?,
    )?;
    let s = store.clone();
    t.set(
        "set",
        lua.create_function(move |_, (key, v): (String, Value)| {
            let json = match v {
                Value::Nil => None,
                Value::Boolean(b) => Some(serde_json::Value::Bool(b)),
                Value::Integer(i) => Some(serde_json::Value::from(i)),
                Value::Number(n) => Some(
                    serde_json::Number::from_f64(n)
                        .map(serde_json::Value::Number)
                        .ok_or_else(|| fail("that number cannot be stored"))?,
                ),
                Value::String(t) => Some(serde_json::Value::String(t.to_str()?.to_owned())),
                _ => return Err(fail("storage keeps text, numbers and booleans")),
            };
            let mut m = s.borrow().clone();
            match json {
                Some(j) => m.insert(key, j),
                None => m.remove(&key),
            };
            let text = serde_json::to_vec(&m).map_err(fail)?;
            if text.len() > STORE_LIMIT {
                return Err(fail(format!(
                    "a script's storage holds at most {} KiB",
                    STORE_LIMIT / 1024
                )));
            }
            if let Some(f) = &file {
                if let Some(d) = f.parent() {
                    std::fs::create_dir_all(d).map_err(fail)?;
                }
                std::fs::write(f, &text)
                    .map_err(|e| fail(format!("could not keep the storage: {e}")))?;
            }
            *s.borrow_mut() = m;
            Ok(())
        })?,
    )?;
    let s = store;
    t.set(
        "keys",
        lua.create_function(move |_, ()| Ok(s.borrow().keys().cloned().collect::<Vec<_>>()))?,
    )?;
    lua.globals().set("storage", t)?;

    let p = lua.create_table()?;
    let (c, ctl) = (ctx.clone(), control.clone());
    p.set(
        "run",
        lua.create_function(
            move |lua, (program, args, o): (String, Option<Vec<String>>, Option<Table>)| {
                c.borrow().grants.check(Need::Run)?;
                let args = args.unwrap_or_default();
                let timeout = match &o {
                    Some(t) => t.get::<Option<f64>>("timeout")?.unwrap_or(30.0),
                    None => 30.0,
                }
                .clamp(0.1, 600.0);
                c.borrow_mut()
                    .log
                    .push(format!("started {program} {}", args.join(" ")));
                let mut child = Command::new(&program)
                    .args(&args)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .map_err(|e| fail(format!("could not start {program}: {e}")))?;
                // Read both streams as the program writes, so it never blocks on a full
                // pipe while we wait.
                let read = |r: Option<Box<dyn Read + Send>>| {
                    std::thread::spawn(move || {
                        let mut out = Vec::new();
                        if let Some(r) = r {
                            let _ = r.take(OUTPUT_LIMIT).read_to_end(&mut out);
                        }
                        out
                    })
                };
                let out = read(
                    child
                        .stdout
                        .take()
                        .map(|s| Box::new(s) as Box<dyn Read + Send>),
                );
                let err = read(
                    child
                        .stderr
                        .take()
                        .map(|s| Box::new(s) as Box<dyn Read + Send>),
                );
                let start = Instant::now();
                let status = loop {
                    if let Some(st) = child.try_wait().map_err(fail)? {
                        break st;
                    }
                    if ctl.cancel.load(Ordering::Relaxed) {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(mlua::Error::runtime(STOPPED));
                    }
                    if start.elapsed().as_secs_f64() > timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(fail(format!(
                            "{program} ran longer than {timeout} seconds and was ended"
                        )));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                };
                let r = lua.create_table()?;
                r.set("status", status.code())?;
                r.set("stdout", lua.create_string(out.join().unwrap_or_default())?)?;
                r.set("stderr", lua.create_string(err.join().unwrap_or_default())?)?;
                Ok(r)
            },
        )?,
    )?;
    let c = ctx.clone();
    p.set(
        "spawn",
        lua.create_function(move |_, (program, args): (String, Option<Vec<String>>)| {
            c.borrow().grants.check(Need::Run)?;
            let args = args.unwrap_or_default();
            c.borrow_mut()
                .log
                .push(format!("started {program} {}", args.join(" ")));
            let child = Command::new(&program)
                .args(&args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|e| fail(format!("could not start {program}: {e}")))?;
            Ok(child.id())
        })?,
    )?;
    lua.globals().set("process", p)
}

#[cfg(test)]
mod tests {
    use super::super::perm::{Grants, Need};
    use super::super::tests::{go, sprite};
    use super::super::{Rules, Start, run};

    #[test]
    fn storage_lasts_between_runs() {
        let file = std::env::temp_dir().join(format!("xd-art-store-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let rules = Rules {
            storage: Some(file.clone()),
            ..Rules::default()
        };
        let first = r"
            assert(storage.get('runs') == nil)
            storage.set('runs', 1)
            storage.set('name', 'ship')
            storage.set('big', true)
        ";
        run(sprite(), Start::default(), first, "s.lua", &rules).unwrap();
        let second = r"
            storage.set('runs', storage.get('runs') + 1)
            storage.set('big', nil)
            print(storage.get('runs'), storage.get('name'), #storage.keys())
        ";
        let o = run(sprite(), Start::default(), second, "s.lua", &rules).unwrap();
        assert_eq!(o.log, ["2\tship\t2"]);
        let _ = std::fs::remove_file(&file);
        let f = go("storage.set('x', string.rep('a', 70000))").unwrap_err();
        assert!(f.message.contains("at most 64 KiB"), "{}", f.message);
        assert!(
            go("storage.set('t', {})")
                .unwrap_err()
                .message
                .contains("text, numbers")
        );
    }

    #[test]
    fn programs_start_only_with_permission_and_without_a_shell() {
        let f = go("-- permissions: run\nprocess.run('cargo', { '--version' })").unwrap_err();
        assert!(f.message.contains("start other programs"), "{}", f.message);
        let rules = Rules {
            grants: Grants::of(&[Need::Run]),
            ..Rules::default()
        };
        // cargo is there wherever these tests run.
        let o = run(
            sprite(),
            Start::default(),
            "-- permissions: run\nlocal r = process.run('cargo', { '--version' }) print(r.status, r.stdout:sub(1, 5))",
            "p.lua",
            &rules,
        )
        .unwrap();
        assert_eq!(o.log, ["started cargo --version", "0\tcargo"]);
        // A shell line is a program name, not a command line.
        let f = run(
            sprite(),
            Start::default(),
            "-- permissions: run\nprocess.run('cargo --version && echo no')",
            "p.lua",
            &rules,
        )
        .unwrap_err();
        assert!(f.message.contains("could not start"), "{}", f.message);
    }
}
