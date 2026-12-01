//! PNG files: importing as a sprite or a layer, exporting frames, layers and numbered
//! sequences.
//!
//! An indexed PNG becomes an indexed sprite with the file's palette and its indices as
//! they are; the first fully transparent palette entry becomes the transparent index.
//! Gray PNGs become gray sprites and everything else RGBA, with 16 bit channels cut to
//! 8 bits. Exports are RGBA, except [`indexed`], which writes the sprite's own indices
//! and palette.
//!
//! Color profiles: an `sRGB` chunk means sRGB, which is what a sprite is anyway. An
//! embedded ICC profile is named from its description (sRGB, Display P3, linear sRGB)
//! and its bytes are kept with the sprite, so `.xda` files carry them and a PNG export
//! writes them back as long as the sprite still has that profile. A profile not
//! recognised makes the sprite "no profile", and its bytes are kept all the same.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use ::png as codec;
use xd_art_core::profile::Profile;
use xd_art_doc::color::{self, ColorMode};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::{Sprite, convert};
use xd_art_paint::{compose, scale};

use crate::container::Limits;
use crate::{Error, Result};

fn bad(e: impl std::fmt::Display) -> Error {
    Error::Format(format!("png: {e}"))
}

/// A decoded PNG: pixels in a sprite color mode, and the palette for indexed ones.
#[derive(Debug)]
pub struct Decoded {
    /// The pixels.
    pub image: Image,
    /// The file's palette when it is indexed, empty otherwise.
    pub palette: Palette,
}

/// Decodes a PNG file's bytes, refusing images larger than `limits`.
///
/// # Errors
///
/// Not a PNG, damaged, or too large.
pub fn decode(bytes: &[u8], limits: &Limits) -> Result<Decoded> {
    let mut dec = codec::Decoder::new_with_limits(
        Cursor::new(bytes),
        codec::Limits {
            bytes: limits.bytes,
        },
    );
    let indexed = {
        let probe = codec::Decoder::new(Cursor::new(bytes))
            .read_info()
            .map_err(bad)?;
        probe.info().color_type == codec::ColorType::Indexed
    };
    dec.set_transformations(if indexed {
        codec::Transformations::IDENTITY
    } else {
        codec::Transformations::normalize_to_color8()
    });
    let mut reader = dec.read_info().map_err(bad)?;
    let (w, h) = reader.info().size();
    if w > limits.side || h > limits.side {
        return Err(Error::TooLarge);
    }
    let size = reader.output_buffer_size().ok_or(Error::TooLarge)?;
    if size > limits.bytes {
        return Err(Error::TooLarge);
    }
    let mut buf = vec![0; size];
    let out = reader.next_frame(&mut buf).map_err(bad)?;
    let info = reader.info();
    let stride = out.line_size;
    if indexed {
        let depth = info.bit_depth as u8;
        let mut data = Vec::with_capacity(w as usize * h as usize);
        for y in 0..h as usize {
            let row = &buf[y * stride..(y + 1) * stride];
            for x in 0..w as usize {
                let bit = x * usize::from(depth);
                let byte = row[bit / 8];
                let shift = 8 - usize::from(depth) - bit % 8;
                data.push((byte >> shift) & ((1u16 << depth) - 1) as u8);
            }
        }
        let pal = info.palette.as_deref().unwrap_or(&[]);
        let trns = info.trns.as_deref().unwrap_or(&[]);
        let colors = pal
            .chunks_exact(3)
            .enumerate()
            .map(|(i, c)| [c[0], c[1], c[2], trns.get(i).copied().unwrap_or(255)]);
        let mut palette = Palette::new(colors);
        let clear = trns.iter().position(|&a| a == 0).map(|i| i as u8);
        palette.set_transparent(clear);
        let image = Image::from_bytes(w, h, ColorMode::Indexed, data)?;
        return Ok(Decoded { image, palette });
    }
    let (mode, n) = match out.color_type {
        codec::ColorType::Grayscale => (ColorMode::Gray, 1),
        codec::ColorType::GrayscaleAlpha => (ColorMode::Gray, 2),
        codec::ColorType::Rgb => (ColorMode::Rgba, 3),
        _ => (ColorMode::Rgba, 4),
    };
    let mut image = Image::new(w, h, mode)?;
    for y in 0..h as usize {
        let row = &buf[y * stride..y * stride + w as usize * n];
        for (x, p) in row.chunks_exact(n).enumerate() {
            let v = match n {
                1 => color::gray(p[0], 255),
                2 => color::gray(p[0], p[1]),
                3 => color::pack([p[0], p[1], p[2], 255]),
                _ => color::pack([p[0], p[1], p[2], p[3]]),
            };
            image.set(x as i32, y as i32, v);
        }
    }
    Ok(Decoded {
        image,
        palette: Palette::default(),
    })
}

/// A new one frame sprite from a PNG file's bytes, with its color profile.
///
/// # Errors
///
/// See [`decode`].
pub fn sprite(bytes: &[u8], limits: &Limits) -> Result<Sprite> {
    let mut s = crate::formats::kind::sprite_from(decode(bytes, limits)?, limits)?;
    if let Ok(reader) = codec::Decoder::new(Cursor::new(bytes)).read_info() {
        let info = reader.info();
        if let Some(icc) = info.icc_profile.as_deref() {
            let p = identify(icc);
            s.keep(ICC, icc.to_vec());
            if p != Profile::Srgb {
                s.set_meta(xd_art_paint::profile::KEY, p.name());
            }
        }
        s.clear_history();
    }
    Ok(s)
}

/// The kind of the chunk an ICC profile is kept under in a sprite.
pub const ICC: [u8; 4] = *b"ICCP";

/// The profile an ICC profile is, by the words in its description: "Display P3" (or
/// "P3"), "linear" with "sRGB", or "sRGB"; anything else is [`Profile::None`].
#[must_use]
pub fn identify(icc: &[u8]) -> Profile {
    let d = description(icc).to_ascii_lowercase();
    if d.contains("p3") {
        Profile::DisplayP3
    } else if d.contains("srgb") && d.contains("linear") {
        Profile::LinearSrgb
    } else if d.contains("srgb") {
        Profile::Srgb
    } else {
        Profile::None
    }
}

/// The text of an ICC profile's description tag: `desc` (version 2, ASCII) or `mluc`
/// (version 4, the first record in UTF-16). Empty when there is none.
#[must_use]
pub fn description(icc: &[u8]) -> String {
    let be32 = |at: usize| -> Option<usize> {
        Some(u32::from_be_bytes(icc.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let read = || -> Option<String> {
        let count = be32(128)?;
        for i in 0..count.min(256) {
            let e = 132 + i * 12;
            if icc.get(e..e + 4)? != b"desc" {
                continue;
            }
            let (at, size) = (be32(e + 4)?, be32(e + 8)?);
            let tag = icc.get(at..at.checked_add(size)?)?;
            return match tag.get(0..4)? {
                b"desc" => {
                    let n = u32::from_be_bytes(tag.get(8..12)?.try_into().ok()?) as usize;
                    let text = tag.get(12..12 + n)?;
                    Some(
                        text.iter()
                            .take_while(|&&b| b != 0)
                            .map(|&b| b as char)
                            .collect(),
                    )
                }
                b"mluc" => {
                    let len = u32::from_be_bytes(tag.get(20..24)?.try_into().ok()?) as usize;
                    let off = u32::from_be_bytes(tag.get(24..28)?.try_into().ok()?) as usize;
                    let raw = tag.get(off..off + len)?;
                    let units: Vec<u16> = raw
                        .chunks_exact(2)
                        .map(|c| u16::from_be_bytes([c[0], c[1]]))
                        .collect();
                    Some(String::from_utf16_lossy(&units))
                }
                _ => None,
            };
        }
        None
    };
    read().unwrap_or_default()
}

/// The ICC profile a PNG export of `s` should carry: the kept one, when the sprite
/// still has the profile it describes.
#[must_use]
pub fn icc_to_write(s: &Sprite) -> Option<&[u8]> {
    let kept = s.kept().iter().find(|(k, _)| *k == ICC)?;
    let now = xd_art_paint::profile::profile(s);
    (identify(&kept.1) == now && now != Profile::None).then_some(kept.1.as_slice())
}

/// `png` (a PNG file) written again with `icc` embedded.
///
/// # Errors
///
/// `png` is not a PNG this module wrote.
pub fn with_icc(png: &[u8], icc: &[u8]) -> Result<Vec<u8>> {
    let mut reader = codec::Decoder::new(Cursor::new(png))
        .read_info()
        .map_err(bad)?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or(Error::TooLarge)?];
    reader.next_frame(&mut buf).map_err(bad)?;
    let mut info = reader.info().clone();
    info.icc_profile = Some(std::borrow::Cow::Borrowed(icc));
    info.srgb = None;
    let mut out = Vec::new();
    let enc = codec::Encoder::with_info(&mut out, info).map_err(bad)?;
    let mut w = enc.write_header().map_err(bad)?;
    w.write_image_data(&buf).map_err(bad)?;
    w.finish().map_err(bad)?;
    Ok(out)
}

/// Adds a PNG as a new layer on top of `s`, in `frame`, at the top left corner,
/// converted to the sprite's mode and cut to the canvas. One undo step.
///
/// # Errors
///
/// See [`decode`], or the colors do not fit the sprite's palette.
pub fn layer(
    s: &mut Sprite,
    bytes: &[u8],
    name: &str,
    frame: usize,
    limits: &Limits,
) -> Result<LayerId> {
    let d = decode(bytes, limits)?;
    let (w, h) = s.size();
    let part = d.image.crop(Rect::new(
        0,
        0,
        w.min(d.image.width()),
        h.min(d.image.height()),
    ))?;
    let palette = if part.mode() == ColorMode::Indexed {
        d.palette
    } else {
        s.palette().clone()
    };
    let rgba: Image = convert(&[&part], &palette, ColorMode::Rgba)?.0.remove(0);
    let img = rgba_to_mode(s, &rgba)?;
    s.begin("import layer");
    let result = (|| {
        let at = s.children(None).len();
        let l = s.add_layer(name, None, at)?;
        s.put_cel(l, frame, img, (0, 0), 255)?;
        Ok(l)
    })();
    match result {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    result
}

fn rgba_to_mode(s: &Sprite, rgba: &Image) -> Result<Image> {
    let mut out = Image::new(rgba.width(), rgba.height(), s.mode())?;
    for y in 0..rgba.height() {
        for x in 0..rgba.width() {
            out.set(x as i32, y as i32, s.value(color::unpack(rgba.at(x, y))));
        }
    }
    Ok(out)
}

/// Encodes an RGBA image as a PNG, scaled up `scale` times with hard pixel edges.
///
/// # Errors
///
/// The scaled image is too large.
pub fn encode(rgba: &Image, factor: u32) -> Result<Vec<u8>> {
    let img = if factor > 1 {
        scale::nearest(rgba, rgba.width() * factor, rgba.height() * factor)?
    } else {
        rgba.clone()
    };
    let data: Vec<u8> = img.pixels().flat_map(color::unpack).collect();
    let mut out = Vec::new();
    let mut enc = codec::Encoder::new(&mut out, img.width(), img.height());
    enc.set_color(codec::ColorType::Rgba);
    enc.set_depth(codec::BitDepth::Eight);
    let mut w = enc.write_header().map_err(bad)?;
    w.write_image_data(&data).map_err(bad)?;
    w.finish().map_err(bad)?;
    Ok(out)
}

/// Frame `f` as everyone sees it, as a PNG.
///
/// # Errors
///
/// See [`encode`].
pub fn frame(s: &Sprite, f: usize, factor: u32) -> Result<Vec<u8>> {
    encode(&compose::frame_image(s, f), factor)
}

/// Frame `f` repeated the way tiled mode shows it, as a PNG: `n` copies across for
/// [`Wrap::Horizontal`](xd_art_paint::tiled::Wrap), `n` down for `Vertical`, and `n` by
/// `n` otherwise. For checking a texture's seams outside Studio; the sprite itself is
/// not changed.
///
/// # Errors
///
/// The repeated picture would be too large; see [`encode`].
pub fn tiled(
    s: &Sprite,
    f: usize,
    n: u32,
    wrap: xd_art_paint::tiled::Wrap,
    factor: u32,
) -> Result<Vec<u8>> {
    use xd_art_paint::tiled::{Wrap, mosaic};
    let n = n.max(1);
    let (cols, rows) = match wrap {
        Wrap::Horizontal => (n, 1),
        Wrap::Vertical => (1, n),
        Wrap::Both | Wrap::Off => (n, n),
    };
    encode(&mosaic(&compose::frame_image(s, f), cols, rows)?, factor)
}

/// One layer of frame `f` on its own (its opacity and blend mode applied over
/// nothing), as a PNG the size of the sprite.
///
/// # Errors
///
/// See [`encode`].
pub fn layer_png(s: &Sprite, layer: LayerId, f: usize, factor: u32) -> Result<Vec<u8>> {
    let mut out = compose::canvas(s);
    if let (Some(c), Some(img), Some(l)) = (s.cel(layer, f), s.cel_image(layer, f), s.layer(layer))
    {
        let opacity = compose::mul(l.opacity, c.opacity);
        for y in 0..img.height() {
            for x in 0..img.width() {
                let mut p = s.rgba(img.at(x, y));
                p[3] = compose::mul(p[3], opacity);
                out.set(c.x + x as i32, c.y + y as i32, color::pack(p));
            }
        }
    }
    encode(&out, factor)
}

/// Frame `f` of an indexed sprite as an indexed PNG with the sprite's palette, indices
/// kept as they are (see `compose::frame_native`).
///
/// # Errors
///
/// The sprite is not indexed or has an empty palette.
pub fn indexed(s: &Sprite, f: usize, factor: u32) -> Result<Vec<u8>> {
    if s.mode() != ColorMode::Indexed || s.palette().is_empty() {
        return Err(Error::Format(
            "indexed png needs an indexed sprite with a palette".into(),
        ));
    }
    let native = compose::frame_native(s, f);
    let img = if factor > 1 {
        scale::nearest(&native, native.width() * factor, native.height() * factor)?
    } else {
        native
    };
    let p = s.palette();
    let rgb: Vec<u8> = p.colors().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let trns: Vec<u8> = (0..p.len()).map(|i| s.rgba(i as u32)[3]).collect();
    let mut out = Vec::new();
    let mut enc = codec::Encoder::new(&mut out, img.width(), img.height());
    enc.set_color(codec::ColorType::Indexed);
    enc.set_depth(codec::BitDepth::Eight);
    enc.set_palette(rgb);
    if trns.iter().any(|&a| a < 255) {
        enc.set_trns(trns);
    }
    let mut w = enc.write_header().map_err(bad)?;
    w.write_image_data(img.bytes()).map_err(bad)?;
    w.finish().map_err(bad)?;
    Ok(out)
}

/// The file name of frame `i` of `count` in a numbered sequence: `stem_007.png`, with
/// at least three digits and more when the count needs them.
#[must_use]
pub fn numbered(stem: &str, i: usize, count: usize) -> String {
    let digits = count.saturating_sub(1).to_string().len().max(3);
    format!("{stem}_{i:0digits$}.png")
}

/// Writes every frame of `s` into `dir` as a numbered sequence and returns the files.
///
/// # Errors
///
/// A file cannot be written.
pub fn sequence(s: &Sprite, dir: &Path, stem: &str, factor: u32) -> Result<Vec<PathBuf>> {
    let n = s.frame_count();
    (0..n)
        .map(|f| {
            let path = dir.join(numbered(stem, f, n));
            crate::file::write(&path, &frame(s, f, factor)?)?;
            Ok(path)
        })
        .collect()
}

/// A sprite with one frame per file, in the order of the names' numbers (`a_2` before
/// `a_10`). The sprite is as large as the largest file; each image sits at the top left.
///
/// # Errors
///
/// No files, a file that cannot be read or decoded, or frames of different modes.
pub fn read_sequence(paths: &[PathBuf], limits: &Limits) -> Result<Sprite> {
    let mut paths = paths.to_vec();
    paths.sort_by_key(|p| natural_key(p));
    let frames: Vec<Decoded> = paths
        .iter()
        .map(|p| decode(&std::fs::read(p)?, limits))
        .collect::<Result<_>>()?;
    let first = frames
        .first()
        .ok_or_else(|| Error::Format("no files".into()))?;
    let mode = if frames
        .iter()
        .all(|d| d.image.mode() == ColorMode::Indexed && d.palette == first.palette)
    {
        ColorMode::Indexed
    } else {
        ColorMode::Rgba
    };
    let w = frames.iter().map(|d| d.image.width()).max().unwrap_or(1);
    let h = frames.iter().map(|d| d.image.height()).max().unwrap_or(1);
    let mut s = Sprite::bare(w, h, mode, limits.side)?;
    s.begin("open");
    let result = (|| {
        if mode == ColorMode::Indexed {
            s.set_palette(first.palette.clone())?;
        }
        let l = s.add_layer("Layer 1", None, 0)?;
        for (i, d) in frames.iter().enumerate() {
            if i > 0 {
                s.add_frame(i);
            }
            let img = if mode == ColorMode::Indexed {
                d.image.clone()
            } else {
                convert(&[&d.image], &d.palette, ColorMode::Rgba)?
                    .0
                    .remove(0)
            };
            s.put_cel(l, i, img, (0, 0), 255)?;
        }
        Ok(())
    })();
    s.commit();
    s.clear_history();
    result.map(|()| s)
}

/// Sorts names with numbers by value: the text, then the last run of digits as a number.
fn natural_key(p: &Path) -> (String, u64, String) {
    let name = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let digits: String = name
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let head = name[..name.len() - digits.len()].to_owned();
    (head, digits.parse().unwrap_or(0), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tiny ICC profile with only a version 2 description tag.
    fn icc(text: &str) -> Vec<u8> {
        let mut v = vec![0u8; 128];
        v.extend(1u32.to_be_bytes());
        let tag_at = 128 + 4 + 12;
        let mut tag = b"desc".to_vec();
        tag.extend([0; 4]);
        tag.extend((text.len() as u32 + 1).to_be_bytes());
        tag.extend(text.as_bytes());
        tag.push(0);
        v.extend(b"desc");
        v.extend((tag_at as u32).to_be_bytes());
        v.extend((tag.len() as u32).to_be_bytes());
        v.extend(tag);
        v
    }

    #[test]
    fn icc_profiles_are_named_kept_and_written_back_while_they_hold() {
        use crate::formats::kind::Kind;
        use crate::formats::options::{Options, encode as write};
        assert_eq!(description(&icc("Display P3")), "Display P3");
        assert_eq!(identify(&icc("sRGB IEC61966-2.1")), Profile::Srgb);
        assert_eq!(identify(&icc("Linear sRGB")), Profile::LinearSrgb);
        assert_eq!(identify(&icc("Camera RGB")), Profile::None);
        assert_eq!(identify(&[1, 2, 3]), Profile::None, "damaged");

        let mut img = Image::new(2, 2, ColorMode::Rgba).unwrap();
        img.set(1, 1, color::pack([200, 10, 10, 255]));
        let p3 = icc("Display P3");
        let file = with_icc(&encode(&img, 1).unwrap(), &p3).unwrap();
        let mut s = sprite(&file, &Limits::default()).unwrap();
        assert_eq!(xd_art_paint::profile::profile(&s), Profile::DisplayP3);
        assert_eq!(s.history().done().count(), 0);
        let out = write(Kind::Png, &s, 0, &Options::default()).unwrap();
        let r = codec::Decoder::new(Cursor::new(&out)).read_info().unwrap();
        assert_eq!(
            r.info().icc_profile.as_deref(),
            Some(p3.as_slice()),
            "written back"
        );
        assert!(crate::formats::kind::losses(Kind::Png, &s).is_empty());

        xd_art_paint::profile::convert_to(&mut s, Profile::Srgb).unwrap();
        assert!(
            icc_to_write(&s).is_none(),
            "it no longer describes the sprite"
        );
        let plain = sprite(&encode(&img, 1).unwrap(), &Limits::default()).unwrap();
        assert_eq!(xd_art_paint::profile::profile(&plain), Profile::Srgb);
        let mut odd = sprite(
            &with_icc(&encode(&img, 1).unwrap(), &icc("Camera RGB")).unwrap(),
            &Limits::default(),
        )
        .unwrap();
        assert_eq!(xd_art_paint::profile::profile(&odd), Profile::None);
        xd_art_paint::profile::assign(&mut odd, Profile::DisplayP3);
        assert!(
            !crate::formats::kind::losses(Kind::Png, &odd).is_empty(),
            "said when not saved"
        );
    }

    #[test]
    fn a_tiled_preview_repeats_the_frame_the_way_tiled_mode_does() {
        use xd_art_paint::tiled::Wrap;
        let mut s = Sprite::new(2, 1, xd_art_doc::color::ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("dot");
        let id = s
            .ensure_cel(l, 0, xd_art_doc::image::Rect::new(0, 0, 2, 1))
            .unwrap();
        s.edit(id, xd_art_doc::image::Rect::new(0, 0, 2, 1))
            .unwrap()
            .set(1, 0, color::pack([9, 8, 7, 255]));
        s.commit();
        for (wrap, size) in [
            (Wrap::Horizontal, (6, 1)),
            (Wrap::Vertical, (2, 3)),
            (Wrap::Both, (6, 3)),
            (Wrap::Off, (6, 3)),
        ] {
            let png = tiled(&s, 0, 3, wrap, 1).unwrap();
            let img = decode(&png, &Limits::default()).unwrap().image;
            assert_eq!((img.width(), img.height()), size, "{wrap:?}");
            for c in 0..size.0 / 2 {
                assert_eq!(color::unpack(img.at(c * 2 + 1, 0)), [9, 8, 7, 255]);
                assert_eq!(color::unpack(img.at(c * 2, 0))[3], 0);
            }
        }
    }

    fn indexed_sprite() -> Sprite {
        let mut s = Sprite::new(5, 3, ColorMode::Indexed).unwrap();
        let mut p = Palette::new([
            [0, 0, 0, 0],
            [255, 0, 0, 255],
            [255, 0, 0, 255],
            [0, 0, 255, 128],
        ]);
        p.set_transparent(Some(0));
        s.set_palette(p).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 5, 3)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 5, 3)).unwrap();
        for (i, v) in [1, 2, 3, 0, 1].into_iter().enumerate() {
            img.set(i as i32, 1, v);
        }
        s.commit();
        s
    }

    #[test]
    fn indexed_png_keeps_indices_and_palette() {
        let s = indexed_sprite();
        let bytes = indexed(&s, 0, 1).unwrap();
        let back = sprite(&bytes, &Limits::default()).unwrap();
        assert_eq!(back.mode(), ColorMode::Indexed);
        assert_eq!(
            back.palette().colors().collect::<Vec<_>>(),
            s.palette().colors().collect::<Vec<_>>()
        );
        assert_eq!(back.palette().transparent(), Some(0));
        let row: Vec<u32> = (0..5)
            .map(|x| back.cel_image(back.image_layers()[0], 0).unwrap().at(x, 1))
            .collect();
        assert_eq!(row, [1, 2, 3, 0, 1], "duplicate reds stay apart");
    }

    #[test]
    fn rgba_export_and_import() {
        let s = indexed_sprite();
        let bytes = frame(&s, 0, 2).unwrap();
        let back = sprite(&bytes, &Limits::default()).unwrap();
        assert_eq!((back.mode(), back.size()), (ColorMode::Rgba, (10, 6)));
        let img = back.cel_image(back.image_layers()[0], 0).unwrap();
        assert_eq!(color::unpack(img.at(4, 2)), [0, 0, 255, 128]);
        assert_eq!(color::unpack(img.at(6, 2)), [0, 0, 0, 0]);
    }

    #[test]
    fn importing_as_a_layer_converts_to_the_sprite() {
        let mut s = indexed_sprite();
        let mut other = Sprite::new(8, 2, ColorMode::Rgba).unwrap();
        let l = other.image_layers()[0];
        other.begin("x");
        let id = other.ensure_cel(l, 0, Rect::new(0, 0, 8, 2)).unwrap();
        other
            .edit(id, Rect::new(0, 0, 8, 2))
            .unwrap()
            .fill(color::pack([250, 10, 10, 255]));
        other.commit();
        let n = layer(
            &mut s,
            &frame(&other, 0, 1).unwrap(),
            "photo",
            0,
            &Limits::default(),
        )
        .unwrap();
        let img = s.cel_image(n, 0).unwrap();
        assert_eq!((img.width(), img.height()), (5, 2), "cut to the canvas");
        assert_eq!(img.at(0, 0), 1, "closest palette color");
        s.undo();
        assert!(s.layer(n).is_none());
    }

    #[test]
    fn sequences_round_trip_in_number_order() {
        let mut s = indexed_sprite();
        s.add_frame(1);
        let dir = std::env::temp_dir().join(format!("xd-art-png-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = sequence(&s, &dir, "walk", 1).unwrap();
        assert_eq!(files[1].file_name().unwrap(), "walk_001.png");
        let back =
            read_sequence(&[files[1].clone(), files[0].clone()], &Limits::default()).unwrap();
        assert_eq!(back.frame_count(), 2);
        assert!(
            back.cel_image(back.image_layers()[0], 0)
                .unwrap()
                .content(0)
                .is_some()
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(numbered("a", 5, 1500), "a_0005.png");
        let mut names = [PathBuf::from("f_10.png"), PathBuf::from("f_2.png")];
        names.sort_by_key(|p| natural_key(p));
        assert_eq!(names[0], PathBuf::from("f_2.png"));
    }

    #[test]
    fn broken_files_are_errors() {
        let s = indexed_sprite();
        let bytes = frame(&s, 0, 1).unwrap();
        // A cut inside the final end marker leaves every pixel there, and decodes.
        for cut in [0, 8, 20, bytes.len() / 2] {
            assert!(
                sprite(&bytes[..cut], &Limits::default()).is_err(),
                "cut at {cut}"
            );
        }
        let small = Limits {
            side: 4,
            ..Limits::default()
        };
        assert!(matches!(sprite(&bytes, &small), Err(Error::TooLarge)));
    }
}
