//! `export`: open any file Studio reads (an `.xda` document, a GIF, a still image) and
//! write a copy in another format, with the same settings Studio's copy dialog has.
//!
//! With Lua in the build, formats Studio does not know come from format scripts, as in
//! Studio: the `formats` folder next to Studio's config, or the folder `--formats`
//! names. `--set` then also sets the script format's options.

use std::path::PathBuf;

use lexopt::prelude::*;
use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::kind::{self, Kind};
use xd_art_fmt::formats::options::{self, Options};
use xd_art_fmt::gif::Palettes;
use xd_art_text::{fill, tr};

use crate::Usage;

/// Where format scripts are looked for: `--formats`, or Studio's formats folder.
#[cfg(feature = "lua")]
fn formats_dir(given: Option<PathBuf>) -> Option<PathBuf> {
    use xd_art_fmt::places::{Os, config_dir};
    given.or_else(|| config_dir(Os::current(), &|k| std::env::var_os(k)).map(|d| d.join("formats")))
}

/// The script format for `path` in `dir`, reading or writing.
#[cfg(feature = "lua")]
fn script_format(
    dir: Option<&std::path::Path>,
    path: &std::path::Path,
    write: bool,
) -> Option<xd_art_lua::formats::Format> {
    let found = dir
        .map(|d| xd_art_lua::formats::load_dir(d).0)
        .unwrap_or_default();
    xd_art_lua::formats::find(found, path, write)
}

/// `key=value` pairs from `--set` lines.
#[cfg(feature = "lua")]
fn pairs(lines: &[String]) -> Vec<(String, String)> {
    lines
        .iter()
        .flat_map(|l| l.split([',', ';']))
        .filter_map(|p| {
            p.split_once('=')
                .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        })
        .collect()
}

/// Runs `export <input> -o <output> [--frame n] [--scale n] [--quality n]
/// [--gif-palette global|local] [--once] [--background rrggbb] [--set key=value,...]
/// [--formats <folder>]`.
pub fn run(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let (mut input, mut output, mut frame) = (None, None, None);
    let mut o = Options::default();
    let mut sets: Vec<String> = Vec::new();
    let mut formats: Option<PathBuf> = None;
    let set = |o: &mut Options, text: &str| o.apply(text).map_err(Usage);
    while let Some(arg) = p.next()? {
        match arg {
            Value(v) if input.is_none() => input = Some(PathBuf::from(v)),
            Short('o') | Long("output") => output = Some(PathBuf::from(p.value()?)),
            Long("frame") => frame = Some(p.value()?.parse::<usize>()?),
            Long("scale") | Short('s') => set(&mut o, &format!("scale={}", p.value()?.string()?))?,
            Long("quality") | Short('q') => {
                set(&mut o, &format!("quality={}", p.value()?.string()?))?;
            }
            Long("gif-palette") => {
                let v = p.value()?.string()?;
                o.palettes = match v.as_str() {
                    "global" | "shared" => Palettes::Global,
                    "local" | "per-frame" => Palettes::Local,
                    _ => return Err(Usage(fill(tr("unknown gif palette {0}"), &[&v]))),
                };
            }
            Long("once") => o.looping = false,
            Long("background") => {
                set(&mut o, &format!("background={}", p.value()?.string()?))?;
            }
            Long("set") => sets.push(p.value()?.string()?),
            Long("formats") => formats = Some(PathBuf::from(p.value()?)),
            Long("help") => {
                print!("{}", crate::help());
                return Ok(true);
            }
            other => return Err(other.unexpected().into()),
        }
    }
    let input = input.ok_or_else(|| Usage(tr("export needs an input file").into()))?;
    let output = output.ok_or_else(|| Usage(tr("export needs -o <output>").into()))?;
    #[cfg(feature = "lua")]
    let formats = formats_dir(formats);
    #[cfg(not(feature = "lua"))]
    let _ = formats;
    let out_kind = Kind::of_path(&output).filter(|k| k.caps().supported);
    #[cfg(feature = "lua")]
    let out_script = match out_kind {
        Some(_) => None,
        None => script_format(formats.as_deref(), &output, true),
    };
    #[cfg(not(feature = "lua"))]
    let out_script: Option<()> = None;
    if out_kind.is_none() && out_script.is_none() {
        return Err(Usage(fill(
            tr("cannot write {0}: unknown or unsupported format"),
            &[&output.display()],
        )));
    }
    // Copy settings for Studio's formats; a script format takes the pairs as they are.
    if out_kind.is_some() {
        for s in &sets {
            set(&mut o, s)?;
        }
    }
    let limits = Limits::default();
    let bytes = std::fs::read(&input)
        .map_err(|e| Usage(fill(tr("could not read {0}: {1}"), &[&input.display(), &e])))?;
    let opened = kind::open(&bytes, &input, &limits).map_err(|e| e.to_string());
    #[cfg(feature = "lua")]
    let opened = opened.or_else(|e| match script_format(formats.as_deref(), &input, false) {
        Some(f) => xd_art_lua::formats::open_sprite(&f, &bytes, &pairs(&sets), &limits),
        None => Err(e),
    });
    let sprite =
        opened.map_err(|e| Usage(fill(tr("could not open {0}: {1}"), &[&input.display(), &e])))?;
    let frame = frame.unwrap_or(0);
    if frame >= sprite.frame_count() {
        return Err(Usage(fill(
            tr("frame {0} does not exist: the sprite has {1}"),
            &[&frame, &sprite.frame_count()],
        )));
    }
    let data = match out_kind {
        Some(k) => options::document(k, &output, &sprite, frame, &o).map_err(|e| e.to_string()),
        #[cfg(feature = "lua")]
        None => match &out_script {
            Some(f) => xd_art_lua::formats::write_sprite(f, &sprite, frame, &pairs(&sets)),
            None => Err(String::new()),
        },
        #[cfg(not(feature = "lua"))]
        None => Err(String::new()),
    };
    let data = data.map_err(|e| {
        Usage(fill(
            tr("could not write {0}: {1}"),
            &[&output.display(), &e],
        ))
    })?;
    xd_art_fmt::file::write(&output, &data).map_err(|e| {
        Usage(fill(
            tr("could not write {0}: {1}"),
            &[&output.display(), &e],
        ))
    })?;
    println!(
        "{}",
        fill(
            tr("wrote {0} ({1} bytes)"),
            &[&output.display(), &data.len()]
        )
    );
    Ok(true)
}
