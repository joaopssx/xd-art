//! Which format a file is in, found from its bytes, and what each format can hold.

use std::path::Path;

use xd_art_doc::sprite::Sprite;

use super::{Raster, bmp, ico, pcx, qoi, tga};
use crate::container::{Limits, MAGIC};
use crate::png::Decoded;
use crate::{Error, Result};

/// A file format Studio knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Studio's own documents.
    Xda,
    /// PNG.
    Png,
    /// GIF, still or animated.
    Gif,
    /// Windows bitmap.
    Bmp,
    /// Truevision TGA.
    Tga,
    /// PCX.
    Pcx,
    /// Windows icon or cursor.
    Ico,
    /// QOI.
    Qoi,
    /// JPEG.
    Jpeg,
    /// WebP.
    Webp,
    /// FLI or FLC animation.
    Fli,
}

/// What a format can store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // four independent yes or no facts
pub struct Caps {
    /// Partly or fully transparent pixels.
    pub alpha: bool,
    /// A palette with indices.
    pub indexed: bool,
    /// More than one frame.
    pub frames: bool,
    /// This build reads and writes it.
    pub supported: bool,
}

impl Kind {
    /// Every format, in menu order.
    pub const ALL: [Self; 11] = [
        Self::Xda,
        Self::Png,
        Self::Gif,
        Self::Bmp,
        Self::Tga,
        Self::Pcx,
        Self::Ico,
        Self::Qoi,
        Self::Jpeg,
        Self::Webp,
        Self::Fli,
    ];

    /// Short name, as in menus.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Xda => "xda",
            Self::Png => "png",
            Self::Gif => "gif",
            Self::Bmp => "bmp",
            Self::Tga => "tga",
            Self::Pcx => "pcx",
            Self::Ico => "ico",
            Self::Qoi => "qoi",
            Self::Jpeg => "jpeg",
            Self::Webp => "webp",
            Self::Fli => "fli",
        }
    }

    /// File extensions, the usual one first.
    #[must_use]
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Xda => &["xda"],
            Self::Png => &["png"],
            Self::Gif => &["gif"],
            Self::Bmp => &["bmp", "dib"],
            Self::Tga => &["tga", "icb", "vda", "vst"],
            Self::Pcx => &["pcx"],
            Self::Ico => &["ico", "cur"],
            Self::Qoi => &["qoi"],
            Self::Jpeg => &["jpg", "jpeg", "jpe"],
            Self::Webp => &["webp"],
            Self::Fli => &["flc", "fli"],
        }
    }

    /// The format an extension stands for, any case.
    #[must_use]
    pub fn from_extension(ext: &str) -> Option<Self> {
        let ext = ext.to_ascii_lowercase();
        Self::ALL
            .into_iter()
            .find(|k| k.extensions().contains(&ext.as_str()))
    }

    /// The format of `path`'s extension.
    #[must_use]
    pub fn of_path(path: &Path) -> Option<Self> {
        Self::from_extension(path.extension()?.to_str()?)
    }

    /// What the format can store, and whether this build handles it.
    #[must_use]
    pub fn caps(self) -> Caps {
        let (alpha, indexed, frames) = match self {
            Self::Xda | Self::Gif | Self::Webp => (true, self != Self::Webp, true),
            Self::Png | Self::Tga | Self::Bmp => (true, true, false),
            Self::Pcx => (false, true, false),
            Self::Fli => (false, true, true),
            Self::Ico | Self::Qoi => (true, false, false),
            Self::Jpeg => (false, false, false),
        };
        Caps {
            alpha,
            indexed,
            frames,
            supported: (cfg!(feature = "jpeg") || self != Self::Jpeg)
                && (cfg!(feature = "webp") || self != Self::Webp),
        }
    }
}

/// The format of a file from its first bytes. TGA has no signature: it is only taken
/// when `name` says so or when nothing else matched and the header is plausible.
#[must_use]
pub fn detect(bytes: &[u8], name: Option<&Path>) -> Option<Kind> {
    let by_content = if bytes.starts_with(&MAGIC) {
        Some(Kind::Xda)
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Kind::Png)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(Kind::Gif)
    } else if bmp::is_bmp(bytes) {
        Some(Kind::Bmp)
    } else if qoi::is_qoi(bytes) {
        Some(Kind::Qoi)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(Kind::Jpeg)
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(Kind::Webp)
    } else if crate::fli::is_fli(bytes) {
        Some(Kind::Fli)
    } else if ico::is_ico(bytes) {
        Some(Kind::Ico)
    } else if pcx::is_pcx(bytes) {
        Some(Kind::Pcx)
    } else {
        None
    };
    let by_name = name.and_then(Kind::of_path);
    by_content
        .or_else(|| by_name.filter(|k| *k == Kind::Tga))
        .or_else(|| tga::is_tga(bytes).then_some(Kind::Tga))
}

/// A message when the extension of `path` names another format than the bytes hold.
#[must_use]
pub fn mismatch(bytes: &[u8], path: &Path) -> Option<String> {
    let named = Kind::of_path(path)?;
    let found = detect(bytes, Some(path))?;
    (named != found).then(|| {
        format!(
            "{} is named .{} but holds a {} file",
            path.display(),
            named.extensions()[0],
            found.name()
        )
    })
}

/// Reads a single image format.
///
/// # Errors
///
/// A format that is not a single image one, or the reader's error.
pub fn read_raster(kind: Kind, bytes: &[u8], limits: &Limits) -> Result<Raster> {
    match kind {
        Kind::Bmp => bmp::read(bytes, limits),
        Kind::Tga => tga::read(bytes, limits),
        Kind::Pcx => pcx::read(bytes, limits),
        Kind::Ico => ico::read(bytes, limits),
        Kind::Qoi => qoi::read(bytes, limits),
        Kind::Png => {
            let d = crate::png::decode(bytes, limits)?;
            Raster::from_image(&d.image, &d.palette)
        }
        #[cfg(feature = "jpeg")]
        Kind::Jpeg => super::photo::read_jpeg(bytes, limits),
        #[cfg(feature = "webp")]
        Kind::Webp => super::photo::read_webp(bytes, limits),
        k => Err(unsupported(k)),
    }
}

/// Writes a single image format.
///
/// # Errors
///
/// A format that is not a single image one, or a raster the format cannot hold.
pub fn write_raster(kind: Kind, img: &Raster) -> Result<Vec<u8>> {
    match kind {
        Kind::Bmp => Ok(bmp::write(img)),
        Kind::Tga => Ok(tga::write(img)),
        Kind::Pcx => Ok(pcx::write(img)),
        Kind::Qoi => Ok(qoi::write(img)),
        Kind::Ico => ico::write(img),
        Kind::Png => crate::png::encode(&raster_image(img)?, 1),
        #[cfg(feature = "jpeg")]
        Kind::Jpeg => super::photo::write_jpeg(img, 90, [255; 3]),
        #[cfg(feature = "webp")]
        Kind::Webp => super::photo::write_webp(img),
        k => Err(unsupported(k)),
    }
}

/// An RGBA document image of a raster.
fn raster_image(img: &Raster) -> Result<xd_art_doc::image::Image> {
    let mut out =
        xd_art_doc::image::Image::new(img.width, img.height, xd_art_doc::color::ColorMode::Rgba)?;
    for (i, p) in img.rgba().into_iter().enumerate() {
        let i = i as u32;
        out.put(i % img.width, i / img.width, xd_art_doc::color::pack(p));
    }
    Ok(out)
}

/// Writes frame `f` of `s` in a single image format.
///
/// # Errors
///
/// See [`write_raster`].
pub fn write_frame(kind: Kind, s: &Sprite, f: usize) -> Result<Vec<u8>> {
    write_raster(kind, &Raster::of_frame(s, f))
}

fn unsupported(k: Kind) -> Error {
    Error::Format(format!(
        "{} files are not supported by this build",
        k.name()
    ))
}

/// Opens any file Studio reads as a sprite: `.xda` documents, GIF animations and every
/// single image format. The format comes from the bytes; the name only settles TGA and
/// the error message.
///
/// # Errors
///
/// An unknown or unsupported format, or the reader's error.
pub fn open(bytes: &[u8], path: &Path, limits: &Limits) -> Result<Sprite> {
    let Some(kind) = detect(bytes, Some(path)) else {
        return Err(Error::Format(format!(
            "{}: not a file format Studio reads",
            path.display()
        )));
    };
    match kind {
        Kind::Xda => crate::xda::load(bytes, limits),
        Kind::Gif => crate::gif::read(bytes, limits),
        Kind::Fli => crate::fli::read(bytes, limits),
        Kind::Png => crate::png::sprite(bytes, limits),
        k => sprite_from(read_raster(k, bytes, limits)?.into_decoded()?, limits),
    }
}

/// A one frame, one layer sprite holding `d`.
///
/// # Errors
///
/// The image is larger than the limits allow.
pub fn sprite_from(d: Decoded, limits: &Limits) -> Result<Sprite> {
    let mut s = Sprite::bare(
        d.image.width(),
        d.image.height(),
        d.image.mode(),
        limits.side,
    )?;
    s.begin("open");
    let result = (|| {
        s.set_palette(d.palette)?;
        let l = s.add_layer("Layer 1", None, 0)?;
        s.put_cel(l, 0, d.image, (0, 0), 255)?;
        Ok(())
    })();
    s.commit();
    s.clear_history();
    result.map(|()| s)
}

/// What would be lost writing a sprite to `kind`, one short sentence each. Empty when
/// nothing is.
#[must_use]
pub fn losses(kind: Kind, s: &Sprite) -> Vec<&'static str> {
    let caps = kind.caps();
    let mut out = Vec::new();
    if !caps.supported {
        out.push("this build cannot write the format");
    }
    if !caps.frames && s.frame_count() > 1 {
        out.push("only one frame fits: the others need numbered files or a sheet");
    }
    if !caps.alpha && (0..s.frame_count()).any(|f| Raster::of_frame(s, f).has_alpha()) {
        out.push("no transparency: clear pixels need a solid background");
    }
    if kind != Kind::Xda && s.image_layers().len() > 1 {
        out.push("layers are flattened");
    }
    let profile = xd_art_paint::profile::profile(s);
    let carried = kind == Kind::Xda || (kind == Kind::Png && crate::png::icc_to_write(s).is_some());
    if profile != xd_art_core::profile::Profile::Srgb && !carried {
        out.push("the color profile is not saved: viewers will read the colors as sRGB");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample;
    use super::*;

    #[test]
    fn every_format_is_found_by_its_bytes() {
        let img = sample();
        for k in [Kind::Bmp, Kind::Pcx, Kind::Ico, Kind::Qoi] {
            let bytes = write_raster(k, &img).unwrap();
            assert_eq!(detect(&bytes, None), Some(k), "{k:?}");
            assert_eq!(read_raster(k, &bytes, &Limits::default()).unwrap().width, 7);
        }
        let tga = write_raster(Kind::Tga, &img).unwrap();
        assert_eq!(detect(&tga, Some(Path::new("a.tga"))), Some(Kind::Tga));
        assert_eq!(detect(b"GIF89a....", None), Some(Kind::Gif));
        assert_eq!(detect(b"\xff\xd8\xff\xe0", None), Some(Kind::Jpeg));
        assert_eq!(detect(b"RIFF\0\0\0\0WEBPVP8 ", None), Some(Kind::Webp));
        assert_eq!(detect(b"hello", Some(Path::new("a.txt"))), None);
        let mut s = Sprite::new(4, 4, xd_art_doc::color::ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let (fli, _) = crate::fli::write(&s, true).unwrap();
        assert_eq!(detect(&fli, None), Some(Kind::Fli));
        assert_eq!(
            open(&fli, Path::new("a.flc"), &Limits::default())
                .unwrap()
                .frame_count(),
            2
        );
    }

    #[test]
    fn a_wrong_extension_is_reported() {
        let bytes = write_raster(Kind::Bmp, &sample()).unwrap();
        let msg = mismatch(&bytes, Path::new("x.png")).unwrap();
        assert!(msg.contains("bmp"), "{msg}");
        assert!(mismatch(&bytes, Path::new("x.bmp")).is_none());
        // Opening still works: the bytes decide.
        let s = open(&bytes, Path::new("x.png"), &Limits::default()).unwrap();
        assert_eq!(s.size(), (7, 5));
    }

    #[test]
    fn extensions_map_both_ways() {
        for k in Kind::ALL {
            for e in k.extensions() {
                assert_eq!(Kind::from_extension(e), Some(k));
                assert_eq!(Kind::from_extension(&e.to_uppercase()), Some(k));
            }
        }
    }

    #[test]
    fn losses_name_what_does_not_fit() {
        let mut s = Sprite::new(4, 4, xd_art_doc::color::ColorMode::Rgba).unwrap();
        assert!(losses(Kind::Png, &s).is_empty());
        s.add_frame(1);
        assert!(losses(Kind::Png, &s).iter().any(|l| l.contains("frame")));
        assert!(losses(Kind::Gif, &s).iter().all(|l| !l.contains("frame")));
        let pcx = losses(Kind::Pcx, &s);
        assert!(pcx.iter().any(|l| l.contains("transparency")), "{pcx:?}");
    }
}
