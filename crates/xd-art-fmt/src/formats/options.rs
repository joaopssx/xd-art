//! Settings for writing a copy in another format, and one function that writes it.
//!
//! Every format takes a whole number `scale` (nearest neighbor, so pixels stay sharp).
//! GIF takes one palette for the animation or one per frame, and whether it loops.
//! JPEG takes a quality from 1 to 100 and the color transparent pixels are laid on.
//! WebP is always written lossless: the encoder this build uses has no lossy mode
//! (`docs/decisions.md`).
//!
//! The settings turn into a line of `key=value` pairs, the form the command line takes
//! too, so a document can keep them.

use xd_art_doc::sprite::Sprite;

use super::kind::{Kind, write_raster};
use super::{Pixels, Raster};
use crate::gif::Palettes;
use crate::{Error, Result};

/// How a copy is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Whole number scale, 1 to 16.
    pub scale: u32,
    /// GIF: one palette or one per frame.
    pub palettes: Palettes,
    /// GIF: play over and over, or once.
    pub looping: bool,
    /// JPEG quality, 1 to 100.
    pub quality: u8,
    /// JPEG: the color under transparent pixels.
    pub background: [u8; 3],
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scale: 1,
            palettes: Palettes::Global,
            looping: true,
            quality: 90,
            background: [255; 3],
        }
    }
}

impl Options {
    /// The settings as one line, `scale=2;palette=local;loop=1;quality=80;background=ffffff`.
    #[must_use]
    pub fn to_text(&self) -> String {
        let [r, g, b] = self.background;
        format!(
            "scale={};palette={};loop={};quality={};background={r:02x}{g:02x}{b:02x}",
            self.scale,
            match self.palettes {
                Palettes::Global => "global",
                Palettes::Local => "local",
            },
            u8::from(self.looping),
            self.quality,
        )
    }

    /// Settings from a line like [`Options::to_text`] gives; `,` works as well as `;`
    /// between pairs. Values out of range are brought into it.
    ///
    /// # Errors
    ///
    /// An unknown key or a value that is not a number or a known word, named in the
    /// message, so a typo on the command line is not silently ignored.
    pub fn parse(text: &str) -> std::result::Result<Self, String> {
        let mut o = Self::default();
        o.apply(text)?;
        Ok(o)
    }

    /// Changes only the settings `text` names (same form as [`Options::parse`]).
    ///
    /// # Errors
    ///
    /// See [`Options::parse`]; nothing is changed after the pair that failed.
    pub fn apply(&mut self, text: &str) -> std::result::Result<(), String> {
        let o = self;
        for pair in text
            .split([';', ','])
            .map(str::trim)
            .filter(|p| !p.is_empty())
        {
            let (k, v) = pair
                .split_once('=')
                .ok_or_else(|| format!("{pair}: expected key=value"))?;
            let num = || {
                v.parse::<u32>()
                    .map_err(|_| format!("{k}: {v} is not a number"))
            };
            match k {
                "scale" => o.scale = num()?.clamp(1, 16),
                "quality" => o.quality = num()?.clamp(1, 100) as u8,
                "loop" => o.looping = matches!(v, "1" | "yes" | "on" | "true"),
                "palette" => {
                    o.palettes = match v {
                        "global" | "one" => Palettes::Global,
                        "local" | "frame" => Palettes::Local,
                        _ => return Err(format!("palette: {v} is not global or local")),
                    };
                }
                "background" => {
                    let hex = v.trim_start_matches('#');
                    let c = u32::from_str_radix(hex, 16)
                        .ok()
                        .filter(|_| hex.len() == 6)
                        .ok_or_else(|| format!("background: {v} is not a color like ff8800"))?;
                    o.background = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
                }
                _ => return Err(format!("unknown setting {k}")),
            }
        }
        Ok(())
    }
}

/// The metadata key a document keeps its copy settings under.
pub const META_KEY: &str = "copy";

/// `r` scaled up `k` times, nearest neighbor.
#[must_use]
pub fn scaled(r: &Raster, k: u32) -> Raster {
    let k = k.max(1);
    if k == 1 {
        return r.clone();
    }
    let (w, h) = (r.width * k, r.height * k);
    let at = |i: usize| {
        let (x, y) = (i as u32 % w / k, i as u32 / w / k);
        (y * r.width + x) as usize
    };
    let n = (w * h) as usize;
    let pixels = match &r.pixels {
        Pixels::Rgba(v) => Pixels::Rgba((0..n).map(|i| v[at(i)]).collect()),
        Pixels::Indexed { palette, index } => Pixels::Indexed {
            palette: palette.clone(),
            index: (0..n).map(|i| index[at(i)]).collect(),
        },
    };
    Raster {
        width: w,
        height: h,
        pixels,
    }
}

/// Frame `frame` of `s` (every frame for GIF) written as `kind` with `o`. The length of
/// the result is the file's size, which is how the copy dialog shows it before saving.
///
/// # Errors
///
/// `kind` is not written by this build, or the image is too large for it.
pub fn encode(kind: Kind, s: &Sprite, frame: usize, o: &Options) -> Result<Vec<u8>> {
    let k = o.scale.clamp(1, 16);
    match kind {
        Kind::Gif => {
            let frames: Vec<usize> = (0..s.frame_count()).collect();
            crate::gif::write_with(s, &frames, o.palettes, k, o.looping)
        }
        Kind::Xda | Kind::Fli => Err(Error::Format(format!(
            "{} has no copy settings",
            kind.name()
        ))),
        #[cfg(feature = "jpeg")]
        Kind::Jpeg => super::photo::write_jpeg(
            &scaled(&Raster::of_frame(s, frame), k),
            o.quality,
            o.background,
        ),
        Kind::Png => {
            let bytes = write_raster(kind, &scaled(&Raster::of_frame(s, frame), k))?;
            match crate::png::icc_to_write(s) {
                Some(icc) => crate::png::with_icc(&bytes, icc),
                None => Ok(bytes),
            }
        }
        _ => write_raster(kind, &scaled(&Raster::of_frame(s, frame), k)),
    }
}

/// The whole document written as `kind` with `o`, as a save writes it: xd-art's own
/// format keeps everything, FLI and FLC (picked by `path`'s extension) and GIF every
/// frame, and the single image formats frame `frame`.
///
/// # Errors
///
/// `kind` is not written by this build, or the image is too large for it.
pub fn document(
    kind: Kind,
    path: &std::path::Path,
    s: &Sprite,
    frame: usize,
    o: &Options,
) -> Result<Vec<u8>> {
    match kind {
        Kind::Xda => Ok(crate::xda::save(s)),
        Kind::Fli => {
            let flc = !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("fli"));
            crate::fli::write(s, flc).map(|(bytes, _)| bytes)
        }
        _ => encode(kind, s, frame, o),
    }
}

/// Which settings mean something for `kind`: scale, GIF palette and loop, JPEG quality
/// and background.
#[must_use]
pub fn applies(kind: Kind) -> (bool, bool, bool) {
    match kind {
        Kind::Xda | Kind::Fli => (false, false, false),
        Kind::Gif => (true, true, false),
        Kind::Jpeg => (true, false, true),
        _ => (true, false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{self, ColorMode};
    use xd_art_doc::image::Rect;

    fn sprite() -> Sprite {
        let mut s = Sprite::new(4, 2, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let l = s.image_layers()[0];
        for f in 0..2 {
            s.begin("x");
            let id = s.ensure_cel(l, f, Rect::new(0, 0, 4, 2)).unwrap();
            let img = s.edit(id, Rect::new(0, 0, 4, 2)).unwrap();
            img.fill(color::pack([10, 200, 30, 255]));
            img.set(f as i32, 0, color::pack([0, 0, 0, 0]));
            s.commit();
        }
        s
    }

    #[test]
    fn text_round_trips_and_typos_are_errors() {
        let o = Options {
            scale: 3,
            palettes: Palettes::Local,
            looping: false,
            quality: 40,
            background: [1, 2, 255],
        };
        assert_eq!(Options::parse(&o.to_text()).unwrap(), o);
        assert_eq!(Options::parse("").unwrap(), Options::default());
        assert_eq!(Options::parse("scale=99, quality=0").unwrap().scale, 16);
        assert_eq!(Options::parse("quality=0").unwrap().quality, 1);
        assert!(Options::parse("scal=2").unwrap_err().contains("scal"));
        assert!(Options::parse("scale=two").is_err());
        assert!(Options::parse("background=red").is_err());
        assert!(Options::parse("palette=many").is_err());
        let mut o = Options::parse("quality=50").unwrap();
        o.apply("scale=2").unwrap();
        assert_eq!(
            (o.quality, o.scale),
            (50, 2),
            "apply keeps what it does not name"
        );
        o.apply("quality=90").unwrap();
        assert_eq!(o.quality, 90);
    }

    #[test]
    fn scale_and_gif_settings_change_the_file() {
        let s = sprite();
        let r = scaled(&Raster::of_frame(&s, 0), 3);
        assert_eq!((r.width, r.height), (12, 6));
        assert_eq!(r.rgba()[2], r.rgba()[0], "a pixel repeats three times");
        let png1 = encode(Kind::Png, &s, 0, &Options::default()).unwrap();
        let png3 = encode(
            Kind::Png,
            &s,
            0,
            &Options {
                scale: 3,
                ..Options::default()
            },
        )
        .unwrap();
        let back = crate::png::sprite(&png3, &crate::container::Limits::default()).unwrap();
        assert_eq!(back.size(), (12, 6));
        assert!(png3.len() >= png1.len());
        let looping = encode(Kind::Gif, &s, 0, &Options::default()).unwrap();
        let once = encode(
            Kind::Gif,
            &s,
            0,
            &Options {
                looping: false,
                ..Options::default()
            },
        )
        .unwrap();
        assert_ne!(looping, once);
        // The loop setting is a NETSCAPE application block; playing once has none.
        assert!(looping.windows(8).any(|w| w == b"NETSCAPE"));
        assert!(!once.windows(8).any(|w| w == b"NETSCAPE"));
        assert!(encode(Kind::Xda, &s, 0, &Options::default()).is_err());
        assert_eq!(applies(Kind::Gif), (true, true, false));
    }

    #[cfg(feature = "jpeg")]
    #[test]
    fn jpeg_quality_changes_the_size() {
        let mut s = Sprite::new(32, 32, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 32, 32)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 32, 32)).unwrap();
        for y in 0..32 {
            for x in 0..32 {
                img.set(
                    x,
                    y,
                    color::pack([(x * 8) as u8, (y * 8) as u8, ((x ^ y) * 8) as u8, 255]),
                );
            }
        }
        s.commit();
        let low = encode(
            Kind::Jpeg,
            &s,
            0,
            &Options {
                quality: 10,
                ..Options::default()
            },
        )
        .unwrap();
        let high = encode(
            Kind::Jpeg,
            &s,
            0,
            &Options {
                quality: 95,
                ..Options::default()
            },
        )
        .unwrap();
        assert!(low.len() < high.len(), "{} vs {}", low.len(), high.len());
    }
}
