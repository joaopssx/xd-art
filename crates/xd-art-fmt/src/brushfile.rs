//! Brush files: a custom brush saved as a PNG, with its settings in a text chunk.
//!
//! The picture is the brush as RGBA: a colored brush in its own colors, a shape brush
//! as opaque black where it covers and clear elsewhere. An `iTXt` chunk with the keyword
//! `xd-art-brush` holds the settings as `key=value` lines:
//!
//! ```text
//! version=1
//! kind=colored        (or shape)
//! tinted=0            (1: paint in the current color, as light or dark as each pixel)
//! center=3,3          (the pixel that sits under the pointer)
//! name=Moss tuft
//! ```
//!
//! Any other PNG opens as a colored brush made of its drawn pixels, trimmed to them,
//! centered; unknown keys are ignored, so later versions can add settings.

use std::io::Cursor;

use ::png as codec;
use xd_art_doc::color::{self, ColorMode};
use xd_art_doc::image::Image;
use xd_art_paint::brush::{MAX_CUSTOM, Mask};

use crate::container::Limits;
use crate::{Error, Result};

/// The text chunk's keyword.
pub const KEYWORD: &str = "xd-art-brush";

fn bad(e: impl std::fmt::Display) -> Error {
    Error::Format(format!("brush: {e}"))
}

/// A brush read from a file, with its name (empty when the file has none).
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    /// The brush.
    pub mask: Mask,
    /// Its name.
    pub name: String,
}

/// Writes `mask` as a brush PNG named `name`.
///
/// # Errors
///
/// The brush is empty or the PNG cannot be written.
pub fn write(mask: &Mask, name: &str) -> Result<Vec<u8>> {
    if mask.w == 0 || mask.h == 0 {
        return Err(bad("empty brush"));
    }
    let colored = !mask.colors.is_empty();
    let data: Vec<u8> = (0..mask.on.len())
        .flat_map(|i| {
            if !mask.on[i] {
                [0; 4]
            } else if colored {
                mask.colors.get(i).copied().unwrap_or([0, 0, 0, 255])
            } else {
                [0, 0, 0, 255]
            }
        })
        .collect();
    // Line breaks would end the name's line early.
    let name: String = name.chars().filter(|c| !c.is_control()).collect();
    let meta = format!(
        "version=1\nkind={}\ntinted={}\ncenter={},{}\nname={name}\n",
        if colored { "colored" } else { "shape" },
        u8::from(mask.tinted),
        mask.cx,
        mask.cy,
    );
    let mut out = Vec::new();
    let mut enc = codec::Encoder::new(&mut out, mask.w, mask.h);
    enc.set_color(codec::ColorType::Rgba);
    enc.set_depth(codec::BitDepth::Eight);
    enc.add_itxt_chunk(KEYWORD.to_owned(), meta).map_err(bad)?;
    let mut w = enc.write_header().map_err(bad)?;
    w.write_image_data(&data).map_err(bad)?;
    w.finish().map_err(bad)?;
    Ok(out)
}

/// Reads a brush PNG, or any PNG as a colored brush.
///
/// # Errors
///
/// Not a PNG, damaged, larger than `limits` or than a brush may be, or with nothing
/// drawn in it.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Loaded> {
    let mut dec = codec::Decoder::new_with_limits(
        Cursor::new(bytes),
        codec::Limits {
            bytes: limits.bytes,
        },
    );
    dec.set_transformations(codec::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(bad)?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w > MAX_CUSTOM || h > MAX_CUSTOM {
        return Err(bad(format!(
            "{w} x {h} is larger than {MAX_CUSTOM} on a side"
        )));
    }
    let meta: Vec<(String, String)> = reader
        .info()
        .utf8_text
        .iter()
        .filter(|c| c.keyword == KEYWORD)
        .filter_map(|c| c.get_text().ok())
        .flat_map(|t| {
            t.lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.trim().to_owned(), v.to_owned()))
                .collect::<Vec<_>>()
        })
        .collect();
    let get = |k: &str| {
        meta.iter()
            .find(|(key, _)| key == k)
            .map(|(_, v)| v.as_str())
    };
    let mut buf = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or_else(|| bad("too large"))?
    ];
    let frame = reader.next_frame(&mut buf).map_err(bad)?;
    let raw = &buf[..frame.buffer_size()];
    let rgba: Vec<[u8; 4]> = match frame.color_type {
        codec::ColorType::Rgba => raw
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect(),
        codec::ColorType::Rgb => raw
            .chunks_exact(3)
            .map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        codec::ColorType::GrayscaleAlpha => raw
            .chunks_exact(2)
            .map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        codec::ColorType::Grayscale => raw.iter().map(|&v| [v, v, v, 255]).collect(),
        codec::ColorType::Indexed => return Err(bad("indexed data left unexpanded")),
    };
    let name = get("name").unwrap_or_default().to_owned();
    let tinted = get("tinted") == Some("1");
    let mask = if get("kind").is_some() {
        // Our own file: the picture is the whole brush, kept at its size.
        let on: Vec<bool> = rgba.iter().map(|c| c[3] != 0).collect();
        if !on.iter().any(|&b| b) {
            return Err(bad("nothing drawn"));
        }
        let mut m = Mask::custom(w, h, on);
        if get("kind") == Some("colored") {
            m.colors = rgba;
            m.tinted = tinted;
        }
        if let Some((x, y)) = get("center").and_then(|c| c.split_once(','))
            && let (Ok(x), Ok(y)) = (x.trim().parse::<i32>(), y.trim().parse::<i32>())
            && (0..w as i32).contains(&x)
            && (0..h as i32).contains(&y)
        {
            (m.cx, m.cy) = (x, y);
        }
        m
    } else {
        let mut img = Image::new(w, h, ColorMode::Rgba)?;
        for (i, c) in rgba.iter().enumerate() {
            img.set(
                (i as u32 % w) as i32,
                (i as u32 / w) as i32,
                color::pack(*c),
            );
        }
        Mask::from_colors(&img, false).ok_or_else(|| bad("nothing drawn"))?
    };
    Ok(Loaded { mask, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored() -> Mask {
        let mut img = Image::new(3, 2, ColorMode::Rgba).unwrap();
        img.set(0, 0, color::pack([200, 10, 10, 255]));
        img.set(1, 0, color::pack([10, 200, 10, 128]));
        img.set(2, 1, color::pack([10, 10, 200, 255]));
        Mask::from_colors(&img, true).unwrap()
    }

    #[test]
    fn brushes_come_back_as_they_went() {
        let lim = Limits::default();
        let mut m = colored();
        m.cx = 2;
        m.cy = 0;
        let back = read(&write(&m, "Moss tuft").unwrap(), &lim).unwrap();
        assert_eq!(back.mask, m);
        assert_eq!(back.name, "Moss tuft");
        // A shape brush, with a name outside Latin-1 and a line break in it.
        let shape = Mask::custom(2, 2, vec![true, false, false, true]);
        let back = read(&write(&shape, "Musgo 苔\nx").unwrap(), &lim).unwrap();
        assert_eq!(back.mask, shape);
        assert_eq!(back.name, "Musgo 苔x");
    }

    #[test]
    fn any_png_opens_as_a_colored_brush() {
        let mut img = Image::new(5, 4, ColorMode::Rgba).unwrap();
        img.set(1, 1, color::pack([1, 2, 3, 255]));
        img.set(3, 2, color::pack([4, 5, 6, 255]));
        let png = crate::png::encode(&img, 1).unwrap();
        let b = read(&png, &Limits::default()).unwrap();
        assert_eq!((b.mask.w, b.mask.h), (3, 2), "trimmed to what is drawn");
        assert_eq!(b.mask.count(), 2);
        assert!(!b.mask.colors.is_empty());
        assert_eq!(b.name, "");
    }

    #[test]
    fn bad_files_are_refused() {
        let lim = Limits::default();
        assert!(read(b"not a png", &lim).is_err());
        let empty = crate::png::encode(&Image::new(3, 3, ColorMode::Rgba).unwrap(), 1).unwrap();
        assert!(read(&empty, &lim).is_err(), "nothing drawn");
        let big = crate::png::encode(&Image::new(MAX_CUSTOM + 1, 1, ColorMode::Rgba).unwrap(), 1)
            .unwrap();
        assert!(read(&big, &lim).is_err(), "too large");
        // A center outside the brush is ignored; one inside is kept.
        let with = |center: &str| {
            let mut out = Vec::new();
            let mut enc = codec::Encoder::new(&mut out, 2, 1);
            enc.set_color(codec::ColorType::Rgba);
            enc.set_depth(codec::BitDepth::Eight);
            enc.add_itxt_chunk(
                KEYWORD.to_owned(),
                format!(
                    "kind=shape
center={center}
"
                ),
            )
            .unwrap();
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[0, 0, 0, 255, 0, 0, 0, 255]).unwrap();
            w.finish().unwrap();
            read(&out, &lim).unwrap().mask
        };
        assert_eq!((with("1,0").cx, with("1,0").cy), (1, 0));
        let def = Mask::custom(2, 1, vec![true, true]);
        assert_eq!((with("9,9").cx, with("9,9").cy), (def.cx, def.cy));
    }
}
