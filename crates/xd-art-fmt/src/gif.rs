//! Animated GIF: importing every frame with its duration, exporting frames or a tag.
//!
//! Import composites the frames the way a browser shows them (each frame drawn over the
//! previous one, then cleared or restored as its disposal says), so every frame of the
//! sprite holds the whole picture. A GIF with only a global palette opens as an indexed
//! sprite with that palette; one with local palettes opens as RGBA.
//!
//! Export writes full frames, each cleared before the next, so transparency works the
//! same in every viewer. An indexed sprite keeps its palette and indices. RGBA and gray
//! sprites get one palette for all frames, built from the colors of every frame, or a
//! palette per frame, which suits frames with very different colors.

use std::borrow::Cow;
use std::io::Cursor;
use std::num::NonZeroU64;

use ::gif as codec;
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::Image;
use xd_art_doc::palette::Palette;
use xd_art_doc::sprite::{Sprite, convert};
use xd_art_paint::{compose, scale};

use crate::container::Limits;
use crate::{Error, Result};

fn bad(e: impl std::fmt::Display) -> Error {
    Error::Format(format!("gif: {e}"))
}

/// Palettes for exporting an RGBA or gray sprite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Palettes {
    /// One palette for the whole animation.
    #[default]
    Global,
    /// A palette for each frame.
    Local,
}

/// Reads an animated (or still) GIF as a sprite with one frame per GIF frame.
///
/// # Errors
///
/// Not a GIF, damaged, or larger than `limits`.
pub fn read(bytes: &[u8], limits: &Limits) -> Result<Sprite> {
    let mut opts = codec::DecodeOptions::new();
    opts.set_color_output(codec::ColorOutput::RGBA);
    if let Some(n) = NonZeroU64::new(limits.bytes as u64) {
        opts.set_memory_limit(codec::MemoryLimit::Bytes(n));
    }
    let mut dec = opts.read_info(Cursor::new(bytes)).map_err(bad)?;
    let (w, h) = (u32::from(dec.width()), u32::from(dec.height()));
    if w == 0 || h == 0 || w > limits.side || h > limits.side {
        return Err(Error::TooLarge);
    }
    let global = dec.global_palette().map(<[u8]>::to_vec);
    let mut canvas = vec![0u8; w as usize * h as usize * 4];
    let mut frames: Vec<(Vec<u8>, u16)> = Vec::new();
    let mut local = false;
    while let Some(f) = dec.read_next_frame().map_err(bad)? {
        if (frames.len() + 1) * canvas.len() > limits.bytes || frames.len() >= limits.chunks {
            return Err(Error::TooLarge);
        }
        local |= f.palette.is_some();
        let before = (f.dispose == codec::DisposalMethod::Previous).then(|| canvas.clone());
        let (fx, fy, fw, fh) = (
            u32::from(f.left),
            u32::from(f.top),
            u32::from(f.width),
            u32::from(f.height),
        );
        for y in 0..fh {
            for x in 0..fw {
                let (cx, cy) = (fx + x, fy + y);
                let s = ((y * fw + x) * 4) as usize;
                let Some(px) = f.buffer.get(s..s + 4) else {
                    continue;
                };
                if cx < w && cy < h && px[3] != 0 {
                    let d = ((cy * w + cx) * 4) as usize;
                    canvas[d..d + 4].copy_from_slice(px);
                }
            }
        }
        let ms = if f.delay == 0 {
            100
        } else {
            f.delay.saturating_mul(10)
        };
        frames.push((canvas.clone(), ms));
        match f.dispose {
            codec::DisposalMethod::Background => {
                for y in fy..(fy + fh).min(h) {
                    for x in fx..(fx + fw).min(w) {
                        let d = ((y * w + x) * 4) as usize;
                        canvas[d..d + 4].fill(0);
                    }
                }
            }
            codec::DisposalMethod::Previous => {
                if let Some(b) = before {
                    canvas = b;
                }
            }
            _ => {}
        }
    }
    if frames.is_empty() {
        return Err(Error::Format("gif without frames".into()));
    }
    let mut s = Sprite::bare(w, h, ColorMode::Rgba, limits.side)?;
    s.begin("open");
    let result = (|| {
        let l = s.add_layer("Layer 1", None, 0)?;
        for (i, (rgba, ms)) in frames.into_iter().enumerate() {
            if i > 0 {
                s.add_frame(i);
            }
            s.set_duration(i..=i, ms)?;
            let img = Image::from_bytes(w, h, ColorMode::Rgba, rgba)?;
            if img.content(0).is_some() {
                s.put_cel(l, i, img, (0, 0), 255)?;
            }
        }
        Ok::<(), Error>(())
    })();
    s.commit();
    result?;
    if let (Some(g), false) = (global, local) {
        // Keep the file's palette when every frame used it; a full palette with no room
        // for a transparent entry stays RGBA.
        let mut indexed = s.clone();
        let p = Palette::new(g.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]));
        if indexed.set_palette(p).is_ok() && indexed.set_mode(ColorMode::Indexed).is_ok() {
            s = indexed;
        }
    }
    s.clear_history();
    Ok(s)
}

/// The frames `frames` of `s` as an animated GIF that loops forever, scaled up `factor`
/// times.
///
/// # Errors
///
/// No frames, a frame index past the end, or the image is larger than a GIF allows.
pub fn write(s: &Sprite, frames: &[usize], palettes: Palettes, factor: u32) -> Result<Vec<u8>> {
    write_with(s, frames, palettes, factor, true)
}

/// Like [`fn@write`]; with `looping` false the GIF plays once (it has no loop block, which
/// players take as "once").
///
/// # Errors
///
/// See [`fn@write`].
pub fn write_with(
    s: &Sprite,
    frames: &[usize],
    palettes: Palettes,
    factor: u32,
    looping: bool,
) -> Result<Vec<u8>> {
    if frames.is_empty() || frames.iter().any(|&f| f >= s.frame_count()) {
        return Err(Error::Format("gif needs frames that exist".into()));
    }
    let (sw, sh) = s.size();
    let (w, h) = (sw * factor.max(1), sh * factor.max(1));
    let (gw, gh) = (
        u16::try_from(w).map_err(|_| Error::TooLarge)?,
        u16::try_from(h).map_err(|_| Error::TooLarge)?,
    );
    let up = |img: Image| -> Result<Image> {
        if factor > 1 {
            Ok(scale::nearest(&img, w, h)?)
        } else {
            Ok(img)
        }
    };
    // Each frame as indices, its palette (None: the global one) and its duration.
    let mut out: Vec<(Image, Option<Palette>, u16)> = Vec::new();
    let global: Palette;
    if s.mode() == ColorMode::Indexed {
        global = s.palette().clone();
        for &f in frames {
            out.push((
                up(compose::frame_native(s, f))?,
                None,
                s.frames()[f].duration,
            ));
        }
    } else {
        let rgba: Vec<Image> = frames
            .iter()
            .map(|&f| up(compose::frame_image(s, f)))
            .collect::<Result<_>>()?;
        match palettes {
            Palettes::Global => {
                let all: Vec<&Image> = rgba.iter().collect();
                let (idx, p) = convert(&all, &Palette::default(), ColorMode::Indexed)?;
                global = p;
                for (img, &f) in idx.into_iter().zip(frames) {
                    out.push((img, None, s.frames()[f].duration));
                }
            }
            Palettes::Local => {
                global = Palette::default();
                for (img, &f) in rgba.iter().zip(frames) {
                    let (mut idx, p) = convert(&[img], &Palette::default(), ColorMode::Indexed)?;
                    out.push((idx.remove(0), Some(p), s.frames()[f].duration));
                }
            }
        }
    }
    let rgb = |p: &Palette| -> Vec<u8> {
        let mut v: Vec<u8> = p.colors().flat_map(|c| [c[0], c[1], c[2]]).collect();
        if v.is_empty() {
            v = vec![0, 0, 0];
        }
        v
    };
    let mut bytes = Vec::new();
    {
        let mut enc = codec::Encoder::new(&mut bytes, gw, gh, &rgb(&global)).map_err(bad)?;
        if looping {
            enc.set_repeat(codec::Repeat::Infinite).map_err(bad)?;
        }
        for (img, local, ms) in &out {
            let p = local.as_ref().unwrap_or(&global);
            let frame = codec::Frame {
                width: gw,
                height: gh,
                delay: ms.div_ceil(10),
                dispose: codec::DisposalMethod::Background,
                transparent: p.transparent(),
                palette: local.as_ref().map(rgb),
                buffer: Cow::Borrowed(img.bytes()),
                ..codec::Frame::default()
            };
            enc.write_frame(&frame).map_err(bad)?;
        }
    }
    Ok(bytes)
}

/// Tag `tag` as its own looping GIF, frames in the tag's play order (a ping-pong tag
/// plays forward and back within the one file).
///
/// # Errors
///
/// No such tag, or see [`write()`].
pub fn write_tag(s: &Sprite, tag: usize, palettes: Palettes, factor: u32) -> Result<Vec<u8>> {
    let t = s
        .tags()
        .get(tag)
        .ok_or_else(|| Error::Format("no such tag".into()))?;
    write(s, &t.sequence(), palettes, factor)
}

/// Every frame, in order.
///
/// # Errors
///
/// See [`write()`].
pub fn write_all(s: &Sprite, palettes: Palettes, factor: u32) -> Result<Vec<u8>> {
    let frames: Vec<usize> = (0..s.frame_count()).collect();
    write(s, &frames, palettes, factor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color;
    use xd_art_doc::image::Rect;
    use xd_art_doc::tag::{Direction, Tag};

    fn pixels(s: &Sprite, f: usize) -> Vec<[u8; 4]> {
        compose::frame_image(s, f)
            .pixels()
            .map(color::unpack)
            .collect()
    }

    /// Three frames: a red pixel moving right over transparency, 30, 60, 90 ms.
    fn moving(mode: ColorMode) -> Sprite {
        let mut s = Sprite::new(3, 1, mode).unwrap();
        if mode == ColorMode::Indexed {
            let mut p = Palette::new([[0, 0, 0, 0], [255, 0, 0, 255], [0, 255, 0, 255]]);
            p.set_transparent(Some(0));
            s.set_palette(p).unwrap();
        }
        let l = s.image_layers()[0];
        for f in 0..3 {
            if f > 0 {
                s.add_frame(f);
            }
            s.set_duration(f..=f, 30 * (f as u16 + 1)).unwrap();
            s.begin("x");
            let id = s.ensure_cel(l, f, Rect::new(f as i32, 0, 1, 1)).unwrap();
            let v = s.value([255, 0, 0, 255]);
            s.edit(id, Rect::new(0, 0, 1, 1)).unwrap().fill(v);
            s.commit();
        }
        s
    }

    #[test]
    fn animations_round_trip() {
        for mode in [ColorMode::Indexed, ColorMode::Rgba, ColorMode::Gray] {
            let s = moving(mode);
            for palettes in [Palettes::Global, Palettes::Local] {
                let back = read(&write_all(&s, palettes, 1).unwrap(), &Limits::default()).unwrap();
                assert_eq!(back.frame_count(), 3, "{mode:?}");
                let ms: Vec<u16> = back.frames().iter().map(|f| f.duration).collect();
                assert_eq!(ms, [30, 60, 90]);
                for f in 0..3 {
                    let px = pixels(&back, f);
                    assert_eq!(
                        px.iter().filter(|p| p[3] == 255).count(),
                        1,
                        "{mode:?} frame {f}"
                    );
                    assert_eq!(px[f][3], 255, "transparency works, {mode:?} frame {f}");
                }
                if palettes == Palettes::Global {
                    assert_eq!(back.mode(), ColorMode::Indexed, "{mode:?}");
                }
            }
        }
    }

    #[test]
    fn tags_export_as_their_own_loop() {
        let mut s = moving(ColorMode::Indexed);
        s.add_tag(Tag {
            name: "bounce".into(),
            from: 0,
            to: 2,
            color: [0; 3],
            direction: Direction::PingPong,
            repeat: 0,
        })
        .unwrap();
        let back = read(
            &write_tag(&s, 0, Palettes::Global, 2).unwrap(),
            &Limits::default(),
        )
        .unwrap();
        assert_eq!(back.frame_count(), 4);
        assert_eq!(back.size(), (6, 2));
        assert!(write_tag(&s, 3, Palettes::Global, 1).is_err());
        assert!(write(&s, &[7], Palettes::Global, 1).is_err());
    }

    #[test]
    fn broken_files_are_errors() {
        let bytes = write_all(&moving(ColorMode::Rgba), Palettes::Global, 1).unwrap();
        for cut in [0, 6, 13, bytes.len() / 2] {
            assert!(
                read(&bytes[..cut], &Limits::default()).is_err(),
                "cut at {cut}"
            );
        }
        let small = Limits {
            side: 2,
            ..Limits::default()
        };
        assert!(matches!(read(&bytes, &small), Err(Error::TooLarge)));
    }
}
