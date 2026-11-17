//! Formats from Lua scripts: the `formats` folder next to the config file and the
//! format scripts of enabled extensions. They are only read when a file's format is not
//! one Studio knows, so Lua never starts for ordinary files.

use std::path::{Path, PathBuf};

use xd_art_doc::sprite::Sprite;
use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::{Pixels, Raster};
use xd_art_lua::formats::{self, Format, Image};

/// The folder format scripts live in.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("formats")))
}

/// Every script format: the formats folder first, then extensions by name.
#[must_use]
pub fn all() -> Vec<Format> {
    let mut v = dir().map(|d| formats::load_dir(&d).0).unwrap_or_default();
    if let Some(root) = super::extdlg::root() {
        for script in xd_art_lua::extensions::format_scripts(&root) {
            v.extend(formats::load(&script).unwrap_or_default());
        }
    }
    v
}

/// The first of `among` that handles `path`'s extension and can read it (or write it,
/// with `write`).
#[must_use]
pub fn find(among: Vec<Format>, path: &Path, write: bool) -> Option<Format> {
    among
        .into_iter()
        .find(|f| f.matches(path) && if write { f.writes } else { f.reads })
}

/// Opens `path` with a script format.
///
/// # Errors
///
/// The script fails, or its image is larger than the limits.
pub fn open(f: &Format, bytes: &[u8], limits: &Limits) -> Result<Sprite, String> {
    let img = formats::read(f, bytes)?;
    if img.width > limits.side || img.height > limits.side {
        return Err("the image is larger than the limit".into());
    }
    let raster = Raster {
        width: img.width,
        height: img.height,
        pixels: Pixels::Rgba(
            img.pixels
                .chunks_exact(4)
                .map(|c| [c[0], c[1], c[2], c[3]])
                .collect(),
        ),
    };
    let decoded = raster.into_decoded().map_err(|e| e.to_string())?;
    xd_art_fmt::formats::kind::sprite_from(decoded, limits).map_err(|e| e.to_string())
}

/// Frame `frame` of `s` written with a script format.
///
/// # Errors
///
/// The script fails.
pub fn write(f: &Format, s: &Sprite, frame: usize) -> Result<Vec<u8>, String> {
    let r = Raster::of_frame(s, frame);
    formats::write(
        f,
        &Image {
            width: r.width,
            height: r.height,
            pixels: r.rgba().into_iter().flatten().collect(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_in_the_folder_opens_and_saves() {
        let d = std::env::temp_dir().join(format!("xd-art-scriptfmt-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("raw.lua"),
            "xd.format { name = 'raw', extensions = { 'rgba' },\n\
             read = function(b) return { width = 1, height = 1, pixels = b } end,\n\
             write = function(img) return img.pixels end }",
        )
        .unwrap();
        let here = || formats::load_dir(&d).0;
        let f = find(here(), Path::new("x.RGBA"), false).unwrap();
        let s = open(&f, &[9, 8, 7, 255], &Limits::default()).unwrap();
        assert_eq!(s.size(), (1, 1));
        let w = find(here(), Path::new("y.rgba"), true).unwrap();
        assert_eq!(write(&w, &s, 0).unwrap(), vec![9, 8, 7, 255]);
        assert!(find(here(), Path::new("z.png"), false).is_none());
        std::fs::remove_dir_all(&d).ok();
    }
}
