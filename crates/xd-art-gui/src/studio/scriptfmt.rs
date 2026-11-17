//! Formats from Lua scripts in the `formats` folder next to the config file. The folder
//! is only read when a file's format is not one Studio knows, so Lua never starts for
//! ordinary files.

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

/// The script format for `path`'s extension, if a script in `dir` registers one that
/// can `read` (or write, with `write`).
#[must_use]
pub fn find(dir: &Path, path: &Path, write: bool) -> Option<Format> {
    formats::load_dir(dir)
        .0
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
        let f = find(&d, Path::new("x.RGBA"), false).unwrap();
        let s = open(&f, &[9, 8, 7, 255], &Limits::default()).unwrap();
        assert_eq!(s.size(), (1, 1));
        let w = find(&d, Path::new("y.rgba"), true).unwrap();
        assert_eq!(write(&w, &s, 0).unwrap(), vec![9, 8, 7, 255]);
        assert!(find(&d, Path::new("z.png"), false).is_none());
        std::fs::remove_dir_all(&d).ok();
    }
}
