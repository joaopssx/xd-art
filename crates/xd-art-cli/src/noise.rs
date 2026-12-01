//! `noise`: a noise picture or a looping animation, written to any format Studio
//! writes, without a window.

use std::ffi::OsString;
use std::path::PathBuf;

use lexopt::prelude::*;
use xd_art_core::cancel::Cancel;
use xd_art_fmt::formats::kind::Kind;
use xd_art_fmt::formats::options::{self, Options};
use xd_art_gen::noise::field::{Field, Kind as NoiseKind, Motion};
use xd_art_gen::noise::fractal::Compose;
use xd_art_gen::noise::sprite::new_sprite;
use xd_art_text::{fill, tr};

use crate::args::Usage;

/// What `noise` was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The noise.
    pub field: Field,
    /// The frames, when animated.
    pub motion: Option<Motion>,
    /// The picture's size.
    pub size: (u32, u32),
    /// The colors for the lowest and the highest values.
    pub colors: ([u8; 3], [u8; 3]),
    /// Where it goes.
    pub out: PathBuf,
}

fn number<T: std::str::FromStr>(name: &str, v: OsString) -> Result<T, Usage> {
    let s = v.string()?;
    s.parse()
        .map_err(|_| Usage(fill(tr("{0} is not a number for --{1}"), &[&s, &name])))
}

fn color(v: OsString) -> Result<[u8; 3], Usage> {
    crate::args::hex(&v.string()?)
}

/// Reads the command line after `noise`.
///
/// # Errors
///
/// An unknown option, a value that is not a number or a color, or no output file.
pub fn parse(mut p: lexopt::Parser) -> Result<Request, Usage> {
    let mut field = Field::default();
    let mut motion: Option<Motion> = None;
    let mut size = (64, 64);
    let mut colors = ([0; 3], [255; 3]);
    let mut out = None;
    while let Some(arg) = p.next()? {
        match arg {
            Long("kind") => {
                let k = p.value()?.string()?;
                field.kind = match k.as_str() {
                    "simplex" => NoiseKind::Simplex,
                    "grid" | "perlin" => NoiseKind::Perlin,
                    _ => return Err(Usage(fill(tr("unknown noise kind {0}"), &[&k]))),
                };
            }
            Long("compose") => {
                let k = p.value()?.string()?;
                field.compose = Compose::ALL
                    .into_iter()
                    .find(|c| c.name() == k)
                    .ok_or_else(|| Usage(fill(tr("unknown way of adding octaves {0}"), &[&k])))?;
            }
            Long("stretch") => {
                field.stretch = number::<f64>("stretch", p.value()?)?.clamp(1.0, 8.0)
            }
            Long("angle") => field.angle = number::<f64>("angle", p.value()?)?.rem_euclid(180.0),
            Long("contrast") => {
                field.contrast = number::<f64>("contrast", p.value()?)?.clamp(0.0, 4.0)
            }
            Long("brightness") => {
                field.brightness = number::<f64>("brightness", p.value()?)?.clamp(-1.0, 1.0);
            }
            Long("loop") => field.loop_time = true,
            Long("repeat") => {
                let s = p.value()?.string()?;
                field.repeat = s
                    .split_once('x')
                    .and_then(|(w, h)| Some([w.parse().ok()?, h.parse().ok()?]))
                    .filter(|r: &[u32; 2]| r.iter().all(|&v| v <= 4096))
                    .ok_or_else(|| Usage(fill(tr("{0} is not a size like 128x64"), &[&s])))?;
            }
            Long("seed") => field.seed = number("seed", p.value()?)?,
            Long("size") => {
                let s = p.value()?.string()?;
                size = s
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .filter(|&(w, h): &(u32, u32)| {
                        (1..=4096).contains(&w) && (1..=4096).contains(&h)
                    })
                    .ok_or_else(|| Usage(fill(tr("{0} is not a size like 128x64"), &[&s])))?;
            }
            Long("scale") => field.scale = number::<f64>("scale", p.value()?)?.clamp(1.0, 512.0),
            Long("radius") => field.radius = number::<f64>("radius", p.value()?)?.clamp(0.1, 16.0),
            Long("origin") => {
                let s = p.value()?.string()?;
                let parts: Vec<f64> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if parts.is_empty() || parts.len() > 3 {
                    return Err(Usage(fill(tr("{0} is not an origin like 10,4"), &[&s])));
                }
                for (i, v) in parts.into_iter().enumerate() {
                    field.origin[i] = v.clamp(-10_000.0, 10_000.0);
                }
            }
            Long("octaves") => {
                field.octaves.count = number::<u32>("octaves", p.value()?)?.clamp(1, 16)
            }
            Long("lacunarity") => {
                field.octaves.lacunarity = number::<f64>("lacunarity", p.value()?)?.clamp(1.0, 4.0);
            }
            Long("gain") => field.octaves.gain = number::<f64>("gain", p.value()?)?.clamp(0.0, 1.0),
            Long("levels") => field.levels = number::<u32>("levels", p.value()?)?.min(32),
            Long("tile") => field.tile = true,
            Long("frames") => {
                motion.get_or_insert_with(Motion::default).frames =
                    number::<u32>("frames", p.value()?)?.clamp(1, Motion::MOST);
            }
            Long("fps") => {
                motion.get_or_insert_with(Motion::default).fps =
                    number::<f64>("fps", p.value()?)?.clamp(1.0, 60.0);
            }
            Long("speed") => {
                motion.get_or_insert_with(Motion::default).speed =
                    number::<f64>("speed", p.value()?)?.clamp(0.1, 20.0);
            }
            Long("low") => colors.0 = color(p.value()?)?,
            Long("high") => colors.1 = color(p.value()?)?,
            Long("out") | Short('o') => out = Some(PathBuf::from(p.value()?)),
            Value(v) if out.is_none() => out = Some(PathBuf::from(v)),
            other => return Err(other.unexpected().into()),
        }
    }
    let out =
        out.ok_or_else(|| Usage(tr("noise needs a file to write, like clouds.png").into()))?;
    Ok(Request {
        field,
        motion,
        size,
        colors,
        out,
    })
}

/// Makes the picture and writes it.
///
/// # Errors
///
/// The output's format is unknown or cannot be written.
pub fn run(p: lexopt::Parser) -> Result<bool, Usage> {
    let r = parse(p)?;
    let kind = Kind::of_path(&r.out)
        .filter(|k| k.caps().supported)
        .ok_or_else(|| {
            Usage(fill(
                tr("{0} is not a format Studio writes"),
                &[&r.out.display()],
            ))
        })?;
    let cancel = Cancel::new();
    let fail = |e: String| {
        Usage(fill(
            tr("could not write {0}: {1}"),
            &[&r.out.display(), &e],
        ))
    };
    let (frames, ms) = match &r.motion {
        Some(m) => (
            r.field.render_frames(r.size, r.colors, m, &cancel),
            m.duration_ms(),
        ),
        None => (
            r.field.render(r.size, r.colors, &cancel).map(|f| vec![f]),
            100,
        ),
    };
    let sprite = frames
        .and_then(|f| new_sprite(&f, ms))
        .map_err(|e| fail(e.to_string()))?;
    let data = options::document(kind, &r.out, &sprite, 0, &Options::default())
        .map_err(|e| fail(e.to_string()))?;
    xd_art_fmt::file::write(&r.out, &data).map_err(|e| fail(e.to_string()))?;
    println!("{}", fill(tr("wrote {0}"), &[&r.out.display()]));
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(args: &[&str]) -> Result<Request, Usage> {
        parse(lexopt::Parser::from_args(args.iter().copied()))
    }

    #[test]
    fn options_fill_the_request_and_stay_in_range() {
        let r = parsed(&[
            "--kind",
            "simplex",
            "--seed",
            "7",
            "--size",
            "128x32",
            "--octaves",
            "40",
            "--tile",
            "--frames",
            "8",
            "--low",
            "102030",
            "out.gif",
        ])
        .unwrap();
        assert_eq!(r.field.seed, 7);
        assert_eq!(r.size, (128, 32));
        assert_eq!(r.field.octaves.count, 16);
        assert!(r.field.tile);
        assert_eq!(r.motion.map(|m| m.frames), Some(8));
        assert_eq!(r.colors.0, [0x10, 0x20, 0x30]);
        assert_eq!(r.out, PathBuf::from("out.gif"));
        let g = parsed(&[
            "--kind",
            "grid",
            "--compose",
            "turbulence",
            "--repeat",
            "64x0",
            "--stretch",
            "3",
            "--loop",
            "b.png",
        ])
        .unwrap();
        assert_eq!(g.field.kind, NoiseKind::Perlin);
        assert_eq!(g.field.compose, Compose::Turbulence);
        assert_eq!(g.field.repeat, [64, 0]);
        assert!(g.field.loop_time && (g.field.stretch - 3.0).abs() < 1e-12);
        assert!(parsed(&["--kind", "worley", "a.png"]).is_err());
        assert!(parsed(&["--compose", "max", "a.png"]).is_err());
        assert!(parsed(&["--size", "0x9", "a.png"]).is_err());
        assert!(parsed(&["--seed", "7"]).is_err(), "no file");
    }
}
