//! Palette files: GIMP `.gpl`, `.hex`, JASC `.pal` and PNG.
//!
//! Parsing and writing the text formats is the engine's code (`xd_art_core::palette`),
//! the same that Convert uses, so a palette file means the same thing in both modes.
//! A PNG palette is the image's distinct opaque colors in reading order, and is written
//! as a one pixel high strip. None of these formats store alpha or a transparent index:
//! colors read from them are opaque, and the transparent entry of a sprite's palette is
//! left out when writing.

use std::path::Path;

use xd_art_core::buffer::Image as CoreImage;
use xd_art_core::palette::Palette as CorePalette;
use xd_art_doc::color;
use xd_art_doc::image::Image;
use xd_art_doc::palette::Palette;

use crate::container::Limits;
use crate::png;
use crate::{Error, Result};

/// A palette file format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// GIMP palette.
    Gpl,
    /// One `rrggbb` per line.
    Hex,
    /// JASC-PAL, as Paint Shop Pro wrote it.
    Pal,
    /// An image whose colors are the palette.
    Png,
}

impl Format {
    /// The format a file name's extension names, if it is a palette format. PNG counts
    /// only when `png` is true, since a dropped PNG is usually a picture.
    #[must_use]
    pub fn of(path: &Path, png: bool) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "gpl" => Some(Self::Gpl),
            "hex" => Some(Self::Hex),
            "pal" => Some(Self::Pal),
            "png" if png => Some(Self::Png),
            _ => None,
        }
    }
}

fn from_core(p: &CorePalette) -> Palette {
    Palette::new(p.colors().iter().map(|c| [c[0], c[1], c[2], 255]))
}

/// Reads a palette from a file's bytes.
///
/// # Errors
///
/// The data does not parse, or has no colors or more than 256.
pub fn read(bytes: &[u8], format: Format, limits: &Limits) -> Result<Palette> {
    let text = || String::from_utf8_lossy(bytes).into_owned();
    let core = match format {
        Format::Gpl => CorePalette::parse_gpl(&text()),
        Format::Hex => CorePalette::parse_hex(&text()),
        Format::Pal => CorePalette::parse_pal(&text()),
        Format::Png => {
            let d = png::decode(bytes, limits)?;
            let rgba: Vec<u8> =
                xd_art_doc::sprite::convert(&[&d.image], &d.palette, color::ColorMode::Rgba)?.0[0]
                    .pixels()
                    .flat_map(color::unpack)
                    .collect();
            let img = CoreImage::from_rgba(d.image.width(), d.image.height(), &rgba)
                .map_err(Error::from)?;
            CorePalette::from_image(&img)
        }
    };
    core.map(|p| from_core(&p)).map_err(Error::from)
}

/// `p` written in `format`, without its transparent entry. Names are kept in `.gpl`.
///
/// # Errors
///
/// The palette has no opaque color.
pub fn write(p: &Palette, format: Format) -> Result<Vec<u8>> {
    let keep: Vec<(usize, [u8; 3])> = p
        .colors()
        .enumerate()
        .filter(|(i, _)| p.transparent() != Some(*i as u8))
        .map(|(i, c)| (i, [c[0], c[1], c[2]]))
        .collect();
    let core = CorePalette::new("", keep.iter().map(|(_, c)| *c).collect()).map_err(Error::from)?;
    Ok(match format {
        Format::Gpl => {
            // The engine writes the colors; names go after them on each line, which is
            // where GIMP keeps them.
            let text = core.to_gpl();
            let mut lines = text.lines();
            let mut out = String::new();
            for _ in 0..2 {
                if let Some(l) = lines.next() {
                    out += l;
                    out.push('\n');
                }
            }
            for ((i, _), line) in keep.iter().zip(lines) {
                let name = p.entries()[*i].name.as_deref().unwrap_or("");
                let line = if name.is_empty() {
                    line.to_owned()
                } else {
                    format!("{line} {name}")
                };
                out += &line;
                out.push('\n');
            }
            out.into_bytes()
        }
        Format::Hex => core.to_hex().into_bytes(),
        Format::Pal => core.to_pal().into_bytes(),
        Format::Png => {
            let mut strip = Image::new(keep.len() as u32, 1, color::ColorMode::Rgba)?;
            for (x, (_, c)) in keep.iter().enumerate() {
                strip.set(x as i32, 0, color::pack([c[0], c[1], c[2], 255]));
            }
            png::encode(&strip, 1)?
        }
    })
}

/// Loads a palette file, the format taken from the extension (PNG included).
///
/// # Errors
///
/// An unknown extension, or see [`read`].
pub fn load(path: &Path, limits: &Limits) -> Result<Palette> {
    let format = Format::of(path, true)
        .ok_or_else(|| Error::Format(format!("not a palette file: {}", path.display())))?;
    read(&std::fs::read(path)?, format, limits)
}

/// Saves a palette, the format taken from the extension.
///
/// # Errors
///
/// An unknown extension, or the file cannot be written.
pub fn save(p: &Palette, path: &Path) -> Result<()> {
    let format = Format::of(path, true)
        .ok_or_else(|| Error::Format(format!("not a palette file: {}", path.display())))?;
    crate::file::write(path, &write(p, format)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Palette {
        let mut p = Palette::new([
            [0, 0, 0, 0],
            [12, 34, 56, 255],
            [255, 255, 255, 255],
            [1, 2, 3, 255],
        ]);
        p.set_transparent(Some(0));
        p.rename(1, "deep sea");
        p
    }

    fn rgb(p: &Palette) -> Vec<[u8; 4]> {
        p.colors().collect()
    }

    #[test]
    fn every_format_round_trips_the_opaque_colors() {
        let want = vec![[12, 34, 56, 255], [255, 255, 255, 255], [1, 2, 3, 255]];
        for f in [Format::Gpl, Format::Hex, Format::Pal, Format::Png] {
            let bytes = write(&sample(), f).unwrap();
            assert_eq!(
                rgb(&read(&bytes, f, &Limits::default()).unwrap()),
                want,
                "{f:?}"
            );
        }
    }

    #[test]
    fn jasc_text_matches_the_format() {
        let text = String::from_utf8(write(&sample(), Format::Pal).unwrap()).unwrap();
        assert_eq!(text, "JASC-PAL\n0100\n3\n12 34 56\n255 255 255\n1 2 3\n");
        let gpl = String::from_utf8(write(&sample(), Format::Gpl).unwrap()).unwrap();
        assert!(gpl.starts_with("GIMP Palette\n"));
        assert!(gpl.contains("deep sea"), "{gpl}");
    }

    #[test]
    fn formats_by_extension_and_bad_input() {
        assert_eq!(Format::of(Path::new("a.GPL"), false), Some(Format::Gpl));
        assert_eq!(Format::of(Path::new("a.png"), false), None);
        assert_eq!(Format::of(Path::new("a.png"), true), Some(Format::Png));
        assert!(read(b"not a palette", Format::Pal, &Limits::default()).is_err());
        assert!(read(b"zz0000\n", Format::Hex, &Limits::default()).is_err());
        let only_clear = {
            let mut p = Palette::new([[0; 4]]);
            p.set_transparent(Some(0));
            p
        };
        assert!(write(&only_clear, Format::Hex).is_err());
    }
}
