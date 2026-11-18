//! `export`: open any file Studio reads (an `.xda` document, a GIF, a still image) and
//! write a copy in another format, with the same settings Studio's copy dialog has.

use std::path::PathBuf;

use lexopt::prelude::*;
use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::kind::{self, Kind};
use xd_art_fmt::formats::options::{self, Options};
use xd_art_fmt::gif::Palettes;
use xd_art_text::{fill, tr};

use crate::Usage;

/// Runs `export <input> -o <output> [--frame n] [--scale n] [--quality n]
/// [--gif-palette global|local] [--once] [--background rrggbb] [--set key=value,...]`.
pub fn run(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let (mut input, mut output, mut frame) = (None, None, None);
    let mut o = Options::default();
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
            Long("set") => set(&mut o, &p.value()?.string()?)?,
            Long("help") => {
                print!("{}", crate::help());
                return Ok(true);
            }
            other => return Err(other.unexpected().into()),
        }
    }
    let input = input.ok_or_else(|| Usage(tr("export needs an input file").into()))?;
    let output = output.ok_or_else(|| Usage(tr("export needs -o <output>").into()))?;
    let Some(out_kind) = Kind::of_path(&output).filter(|k| k.caps().supported) else {
        return Err(Usage(fill(
            tr("cannot write {0}: unknown or unsupported format"),
            &[&output.display()],
        )));
    };
    let limits = Limits::default();
    let bytes = std::fs::read(&input)
        .map_err(|e| Usage(fill(tr("could not read {0}: {1}"), &[&input.display(), &e])))?;
    let sprite = kind::open(&bytes, &input, &limits)
        .map_err(|e| Usage(fill(tr("could not open {0}: {1}"), &[&input.display(), &e])))?;
    let frame = frame.unwrap_or(0);
    if frame >= sprite.frame_count() {
        return Err(Usage(fill(
            tr("frame {0} does not exist: the sprite has {1}"),
            &[&frame, &sprite.frame_count()],
        )));
    }
    let data = match out_kind {
        Kind::Xda => Ok(xd_art_fmt::xda::save(&sprite)),
        Kind::Fli => xd_art_fmt::fli::write(
            &sprite,
            !output
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("fli")),
        )
        .map(|(b, _)| b),
        k => options::encode(k, &sprite, frame, &o),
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
