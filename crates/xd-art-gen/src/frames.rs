//! Converting every frame of an animation with one palette for all of them.
//!
//! The engine already does this for animated GIFs (`xd_art_core::anim::convert`): the
//! palette is built once from all frames together, before any frame is mapped, so
//! colors do not flicker from frame to frame; frames are converted in parallel, each
//! independently, and put back in order. Here the frames come from a layer of a sprite
//! and go back into it. The number of threads can be chosen; since each frame is
//! converted on its own, the result is the same with one thread or many.

use xd_art_core::anim::{Animation, Frame, PaletteMode};
use xd_art_core::settings::{Settings, Size};
use xd_art_doc::color::ColorMode;
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::convert::{apply_cel, from_engine, to_engine};
use crate::generator::Cancel;
use crate::{Error, Result};

/// The frames of `layer` that have a cel, each drawn on a transparent image the size
/// of the sprite, in RGBA.
///
/// # Errors
///
/// A cel could not be read as RGBA.
pub fn layer_frames(s: &Sprite, layer: LayerId) -> Result<Vec<(usize, Image)>> {
    let (w, h) = s.size();
    let mut out = Vec::new();
    for f in 0..s.frame_count() {
        let (Some(cel), Some(src)) = (s.cel(layer, f), crate::convert::cel_source(s, layer, f)?)
        else {
            continue;
        };
        let mut canvas = Image::new(w, h, ColorMode::Rgba)?;
        canvas.blit(&src, cel.x, cel.y);
        out.push((f, canvas));
    }
    Ok(out)
}

/// Every image in `frames` converted with `settings` to `size`, sharing one palette
/// built from all of them when the settings build the palette from the image. Uses
/// `threads` threads, or every core for 0. Progress is counted on `cancel` in frames.
/// Returns the images, in order, and the palette.
///
/// # Errors
///
/// No frames, frames of different sizes, cancellation, or an engine failure.
pub fn convert_frames(
    frames: &[Image],
    settings: &Settings,
    size: (u32, u32),
    threads: usize,
    cancel: &Cancel,
) -> Result<(Vec<Image>, Vec<[u8; 3]>)> {
    let first = frames.first().ok_or(Error::Invalid("no frames"))?;
    let (w, h) = (first.width(), first.height());
    let anim = Animation {
        width: w,
        height: h,
        frames: frames
            .iter()
            .map(|f| {
                if (f.width(), f.height()) == (w, h) {
                    Ok(Frame {
                        image: to_engine(f)?,
                        delay: 0,
                    })
                } else {
                    Err(Error::Invalid("frames of different sizes"))
                }
            })
            .collect::<Result<_>>()?,
    };
    let mut s = settings.clone();
    s.sample.size = Size::Absolute {
        width: size.0,
        height: size.1,
        keep_aspect: false,
    };
    let run = || xd_art_core::anim::convert(&anim, &s, PaletteMode::Shared, cancel);
    let converted = if threads == 0 {
        run()?
    } else {
        rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .map_err(|_| Error::Invalid("thread pool"))?
            .install(run)?
    };
    let palette = converted.palettes.first().cloned().unwrap_or_default();
    let images = converted
        .frames
        .iter()
        .zip(&converted.palettes)
        .map(|(ix, pal)| from_engine(&ix.to_image(pal)?))
        .collect::<Result<Vec<_>>>()?;
    Ok((images, palette))
}

/// Writes converted frames back into `layer` as one undo step. Each cel grows to
/// cover the sprite first, since a converted frame fills the whole canvas.
///
/// # Errors
///
/// A frame number has no cel, or an image is not the sprite's size.
pub fn apply_frames(s: &mut Sprite, layer: LayerId, frames: &[(usize, Image)]) -> Result<()> {
    let (w, h) = s.size();
    s.begin("convert animation");
    for (f, img) in frames {
        let done = s
            .ensure_cel(layer, *f, Rect::new(0, 0, w, h))
            .map_err(Error::from)
            .and_then(|_| {
                let cel = s.cel(layer, *f).copied().ok_or(Error::Invalid("cel"))?;
                // The cel covers the canvas now; take the part of the frame under it.
                let ci = s.image(cel.image).ok_or(Error::Invalid("cel"))?;
                let mut part = Image::new(ci.width(), ci.height(), ColorMode::Rgba)?;
                part.blit(img, -cel.x, -cel.y);
                apply_cel(s, layer, *f, &part, None)
            });
        if let Err(e) = done {
            s.rollback();
            return Err(e);
        }
    }
    s.commit();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::settings::{PaletteSource, Quantizer};
    use xd_art_doc::color::pack;

    fn frames(n: u32) -> Vec<Image> {
        (0..n)
            .map(|i| {
                let mut img = Image::new(24, 16, ColorMode::Rgba).unwrap();
                for y in 0..16 {
                    for x in 0..24 {
                        let r = u8::try_from((x * 10 + i * 40) % 256).unwrap();
                        let g = u8::try_from((y * 15 + i * 7) % 256).unwrap();
                        img.put(x, y, pack([r, g, 120, 255]));
                    }
                }
                img
            })
            .collect()
    }

    fn extract() -> Settings {
        let mut s = Settings::default();
        s.colors.palette = PaletteSource::Extract {
            count: 6,
            method: Quantizer::default(),
            locked: Vec::new(),
        };
        s
    }

    #[test]
    fn one_thread_and_many_give_the_same_frames_in_order() {
        let f = frames(7);
        let (one, pal1) = convert_frames(&f, &extract(), (12, 8), 1, &Cancel::new()).unwrap();
        let (four, pal4) = convert_frames(&f, &extract(), (12, 8), 4, &Cancel::new()).unwrap();
        assert_eq!(one, four);
        assert_eq!(pal1, pal4);
        assert_eq!(one.len(), 7);
        // In order: frame i converted alone (with the shared palette) matches slot i.
        let mut fixed = Settings::default();
        fixed.colors.palette = PaletteSource::Colors(pal1.clone());
        let alone = crate::convert::convert(&f[3], &fixed, (12, 8), &Cancel::new()).unwrap();
        assert_eq!(alone, one[3]);
    }

    #[test]
    fn every_frame_uses_only_the_shared_palette() {
        let (imgs, pal) =
            convert_frames(&frames(5), &extract(), (12, 8), 2, &Cancel::new()).unwrap();
        assert!(pal.len() <= 6);
        for img in &imgs {
            for y in 0..img.height() {
                for x in 0..img.width() {
                    let c = xd_art_doc::color::unpack(img.at(x, y));
                    assert!(pal.contains(&[c[0], c[1], c[2]]));
                }
            }
        }
    }

    #[test]
    fn progress_and_cancel() {
        let c = Cancel::new();
        convert_frames(&frames(3), &Settings::default(), (6, 4), 1, &c).unwrap();
        assert_eq!(c.progress(), (3, 3));
        let stop = Cancel::new();
        stop.cancel();
        assert!(matches!(
            convert_frames(&frames(3), &Settings::default(), (6, 4), 1, &stop),
            Err(Error::Cancelled)
        ));
        assert!(convert_frames(&[], &Settings::default(), (6, 4), 1, &Cancel::new()).is_err());
    }

    #[test]
    fn a_layer_goes_out_and_comes_back_as_one_step() {
        let mut s = Sprite::new(8, 8, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.add_frame(1);
        s.add_frame(2);
        for f in [0, 2] {
            s.begin("draw");
            let id = s.ensure_cel(l, f, Rect::new(2, 2, 3, 3)).unwrap();
            s.edit(id, Rect::new(2, 2, 3, 3))
                .unwrap()
                .fill(pack([200, 10, 10, 255]));
            s.commit();
        }
        let got = layer_frames(&s, l).unwrap();
        assert_eq!(got.iter().map(|(f, _)| *f).collect::<Vec<_>>(), [0, 2]);
        let imgs: Vec<Image> = got.iter().map(|(_, i)| i.clone()).collect();
        let (out, _) =
            convert_frames(&imgs, &Settings::default(), (8, 8), 1, &Cancel::new()).unwrap();
        let back: Vec<(usize, Image)> = got.iter().map(|(f, _)| *f).zip(out).collect();
        let steps = s.history().done().count();
        apply_frames(&mut s, l, &back).unwrap();
        assert_eq!(s.history().done().count(), steps + 1);
        assert!(s.cel(l, 1).is_none(), "frames without a cel stay empty");
        assert_eq!(s.cel_image(l, 2).unwrap().width(), 8);
    }
}
