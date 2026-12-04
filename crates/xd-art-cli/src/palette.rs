//! `manifest`: a document's palette listed as Markdown, CSV or JSON, with how many
//! pixels of every frame use each color.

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_picks_the_format() {
        assert_eq!(format_of("a.MD".as_ref()), Some(Format::Markdown));
        assert_eq!(format_of("a.csv".as_ref()), Some(Format::Csv));
        assert_eq!(format_of("a.json".as_ref()), Some(Format::Json));
        assert_eq!(format_of("a.txt".as_ref()), None);
    }
}
