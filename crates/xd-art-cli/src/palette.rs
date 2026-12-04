//! Palette commands. `manifest`: a document's palette listed as Markdown, CSV or JSON,
//! with how many pixels of every frame use each color. `extract`: the colors a frame
//! or a layer of a document shows, written as a palette file. `swatches`: a document's
//! palette drawn as a PNG of swatches.

use std::path::PathBuf;

use lexopt::prelude::*;
use xd_art_core::manifest::{Format, Row, render, uses};
use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::kind;
use xd_art_text::{fill, tr};

use crate::Usage;

/// The format a file name asks for.
fn format_of(path: &std::path::Path) -> Option<Format> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "md" | "markdown" => Some(Format::Markdown),
        "csv" => Some(Format::Csv),
        "json" => Some(Format::Json),
        _ => None,
    }
}

/// Runs `manifest <file> [-o out.md|.csv|.json]`; without `-o` Markdown goes to the
/// standard output.
///
/// # Errors
///
/// No input, an output that is not one of the three formats, or a file that cannot be
/// read or opened.
pub fn manifest(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let mut input: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    while let Some(arg) = p.next()? {
        match arg {
            Short('o') | Long("out") => out = Some(p.value()?.into()),
            Value(v) if input.is_none() => input = Some(v.into()),
            other => return Err(other.unexpected().into()),
        }
    }
    let input = input.ok_or_else(|| Usage(tr("manifest needs a file").into()))?;
    let format = match &out {
        Some(o) => format_of(o)
            .ok_or_else(|| Usage(fill(tr("{0} is not .md, .csv or .json"), &[&o.display()])))?,
        None => Format::Markdown,
    };
    let bytes = std::fs::read(&input)
        .map_err(|e| Usage(fill(tr("could not read {0}: {1}"), &[&input.display(), &e])))?;
    let s = kind::open(&bytes, &input, &Limits::default())
        .map_err(|e| Usage(fill(tr("could not open {0}: {1}"), &[&input.display(), &e])))?;
    let pal = s.palette();
    let colors: Vec<[u8; 4]> = pal.colors().collect();
    let names: Vec<Option<String>> = pal.entries().iter().map(|e| e.name.clone()).collect();
    let pixels = (0..s.frame_count()).flat_map(|f| {
        xd_art_paint::compose::frame_image(&s, f)
            .pixels()
            .map(xd_art_doc::color::unpack)
            .collect::<Vec<_>>()
    });
    let counts = uses(&colors, pixels);
    let title = input
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let text = render(&Row::list(&colors, &names, &counts), &title, format);
    match out {
        Some(o) => std::fs::write(&o, text)
            .map_err(|e| Usage(fill(tr("could not write {0}: {1}"), &[&o.display(), &e])))?,
        None => print!("{text}"),
    }
    Ok(true)
}

/// The sort a name asks for.
fn sort_of(name: &str) -> Option<xd_art_core::palops::Sort> {
    use xd_art_core::palops::Sort;
    Some(match name {
        "seen" => Sort::Seen,
        "lightness" => Sort::Lightness,
        "hue" => Sort::Hue,
        "frequency" => Sort::Frequency,
        _ => return None,
    })
}

/// Runs `extract <file> -o out.gpl [--frame N] [--layer NAME] [--sort S] [--limit N]`:
/// the distinct colors the frame shows (or the layer has in it) as a palette file of
/// any palette format, by its extension.
///
/// # Errors
///
/// Bad options, a file that cannot be opened, a frame or layer that does not exist,
/// no colors, or a file that cannot be written.
pub fn extract(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let mut input: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut frame = 0usize;
    let mut layer: Option<String> = None;
    let mut sort = xd_art_core::palops::Sort::Seen;
    let mut limit = 256usize;
    while let Some(arg) = p.next()? {
        match arg {
            Short('o') | Long("out") => out = Some(p.value()?.into()),
            Long("frame") => {
                let v = p.value()?.string()?;
                frame = v.parse().map_err(|_| {
                    Usage(fill(tr("{0} is not a number for --{1}"), &[&v, &"frame"]))
                })?;
            }
            Long("layer") => layer = Some(p.value()?.string()?),
            Long("sort") => {
                let v = p.value()?.string()?;
                sort = sort_of(&v).ok_or_else(|| {
                    Usage(fill(
                        tr("{0} is not seen, lightness, hue or frequency"),
                        &[&v],
                    ))
                })?;
            }
            Long("limit") => {
                let v = p.value()?.string()?;
                limit = v
                    .parse::<usize>()
                    .ok()
                    .filter(|n| (1..=256).contains(n))
                    .ok_or_else(|| {
                        Usage(fill(tr("{0} is not a number for --{1}"), &[&v, &"limit"]))
                    })?;
            }
            Value(v) if input.is_none() => input = Some(v.into()),
            other => return Err(other.unexpected().into()),
        }
    }
    let input = input.ok_or_else(|| Usage(tr("extract needs a file").into()))?;
    let out = out.ok_or_else(|| Usage(tr("extract needs -o and a palette file").into()))?;
    let format = xd_art_fmt::palette::Format::of(&out, true)
        .ok_or_else(|| Usage(fill(tr("{0} is not a palette format"), &[&out.display()])))?;
    let bytes = std::fs::read(&input)
        .map_err(|e| Usage(fill(tr("could not read {0}: {1}"), &[&input.display(), &e])))?;
    let s = kind::open(&bytes, &input, &Limits::default())
        .map_err(|e| Usage(fill(tr("could not open {0}: {1}"), &[&input.display(), &e])))?;
    if frame >= s.frame_count() {
        return Err(Usage(fill(
            tr("frame {0} does not exist: the sprite has {1}"),
            &[&frame, &s.frame_count()],
        )));
    }
    let img = match &layer {
        None => xd_art_paint::compose::frame_image(&s, frame),
        Some(name) => {
            let id = s
                .image_layers()
                .into_iter()
                .find(|&l| s.layer(l).is_some_and(|x| &x.name == name))
                .ok_or_else(|| Usage(fill(tr("no layer is called {0}"), &[name])))?;
            xd_art_paint::filter::cel_canvas(&s, id, frame)
        }
    };
    let (colors, more) =
        xd_art_core::palops::extract(img.pixels().map(xd_art_doc::color::unpack), limit, sort);
    if colors.is_empty() {
        return Err(Usage(tr("there are no visible colors there").into()));
    }
    let pal = xd_art_doc::palette::Palette::new(colors.iter().map(|c| [c[0], c[1], c[2], 255]));
    let data = xd_art_fmt::palette::write(&pal, format).map_err(|e| Usage(e.to_string()))?;
    std::fs::write(&out, data)
        .map_err(|e| Usage(fill(tr("could not write {0}: {1}"), &[&out.display(), &e])))?;
    if more {
        eprintln!(
            "{}",
            fill(
                tr("more than {0} colors: the rest were left out"),
                &[&limit]
            )
        );
    }
    Ok(true)
}

/// Runs `swatches <file> -o out.png [--columns N] [--cell N] [--gap N] [--labels]`.
///
/// # Errors
///
/// Bad options, a file that cannot be opened, an empty palette, or a file that
/// cannot be written.
pub fn swatches(mut p: lexopt::Parser) -> Result<bool, Usage> {
    let mut input: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut layout = xd_art_paint::swatches::Layout::default();
    let number = |p: &mut lexopt::Parser, name: &str| -> Result<u32, Usage> {
        let v = p.value()?.string()?;
        v.parse::<u32>()
            .ok()
            .filter(|n| *n <= 64)
            .ok_or_else(|| Usage(fill(tr("{0} is not a number for --{1}"), &[&v, &name])))
    };
    while let Some(arg) = p.next()? {
        match arg {
            Short('o') | Long("out") => out = Some(p.value()?.into()),
            Long("columns") => layout.columns = number(&mut p, "columns")?.max(1),
            Long("cell") => layout.cell = number(&mut p, "cell")?.max(1),
            Long("gap") => layout.gap = number(&mut p, "gap")?,
            Long("labels") => layout.labels = true,
            Value(v) if input.is_none() => input = Some(v.into()),
            other => return Err(other.unexpected().into()),
        }
    }
    let input = input.ok_or_else(|| Usage(tr("swatches needs a file").into()))?;
    let out = out.ok_or_else(|| Usage(tr("swatches needs -o and a .png file").into()))?;
    let bytes = std::fs::read(&input)
        .map_err(|e| Usage(fill(tr("could not read {0}: {1}"), &[&input.display(), &e])))?;
    let s = kind::open(&bytes, &input, &Limits::default())
        .map_err(|e| Usage(fill(tr("could not open {0}: {1}"), &[&input.display(), &e])))?;
    let colors: Vec<[u8; 4]> = s.palette().colors().collect();
    if colors.is_empty() {
        return Err(Usage(tr("the palette is empty").into()));
    }
    let img = xd_art_paint::swatches::render(&colors, &layout).map_err(|e| Usage(e.to_string()))?;
    let data = xd_art_fmt::png::encode(&img, 1).map_err(|e| Usage(e.to_string()))?;
    std::fs::write(&out, data)
        .map_err(|e| Usage(fill(tr("could not write {0}: {1}"), &[&out.display(), &e])))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_picks_the_format() {
        assert_eq!(format_of("a.MD".as_ref()), Some(Format::Markdown));
        assert_eq!(format_of("a.csv".as_ref()), Some(Format::Csv));
        assert_eq!(format_of("a.json".as_ref()), Some(Format::Json));
        assert_eq!(format_of("a.txt".as_ref()), None);
        assert_eq!(sort_of("hue"), Some(xd_art_core::palops::Sort::Hue));
        assert_eq!(sort_of("rainbow"), None);
    }
}
