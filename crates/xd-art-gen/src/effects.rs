//! The engine's finishing steps as effects on a layer's pixels: an outline around
//! shapes, an inline on their edges, removing stray pixels, and smoothing that keeps
//! edges sharp. Each runs the engine's own code (`xd_art_core::post` and the `edge`
//! sampling mode) on the image as it is, at its own size.

use xd_art_core::buffer::Indexed;
use xd_art_core::settings::{PaletteSource, SampleMode, Settings};
use xd_art_doc::color::{ColorMode, pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::selection::Mask;
use xd_art_doc::sprite::Sprite;

use crate::convert::{apply_cel, cel_source, convert};
use crate::generator::Cancel;
use crate::{Error, Result};

/// An effect and its setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// A line of this color around opaque shapes, on the clear pixels next to them.
    Outline([u8; 3]),
    /// This color on the edge pixels inside opaque shapes.
    Inline([u8; 3]),
    /// Remove isolated pixels: 1 only dots surrounded on all sides, 2 also dots with
    /// three matching neighbours that are not part of a line.
    Cleanup(u8),
    /// Smoothing that keeps edges, with a strength from 0 to 1, keeping the image's own
    /// colors.
    EdgePreserve(f32),
}

/// `img`'s pixels as palette indexes over its own colors, with clear pixels marked.
fn index(img: &Image) -> Result<(Indexed, Vec<[u8; 3]>)> {
    let mut colors: Vec<[u8; 3]> = Vec::new();
    let n = img.width() as usize * img.height() as usize;
    let mut ix = Indexed {
        width: img.width(),
        height: img.height(),
        index: Vec::with_capacity(n),
        clear: vec![false; n],
    };
    for y in 0..img.height() {
        for x in 0..img.width() {
            let c = unpack(img.at(x, y));
            let i = (y * img.width() + x) as usize;
            if c[3] == 0 {
                ix.clear[i] = true;
                ix.index.push(0);
                continue;
            }
            let rgb = [c[0], c[1], c[2]];
            let k = if let Some(k) = colors.iter().position(|&o| o == rgb) {
                k
            } else {
                if colors.len() == 256 {
                    return Err(Error::Invalid("more than 256 colors, convert first"));
                }
                colors.push(rgb);
                colors.len() - 1
            };
            ix.index.push(u8::try_from(k).unwrap_or(u8::MAX));
        }
    }
    Ok((ix, colors))
}

/// Back to RGBA: clear pixels clear, the others opaque in their palette color.
fn unindex(ix: &Indexed, colors: &[[u8; 3]]) -> Result<Image> {
    let mut out = Image::new(ix.width, ix.height, ColorMode::Rgba)?;
    for y in 0..ix.height {
        for x in 0..ix.width {
            let i = (y * ix.width + x) as usize;
            if !ix.clear.get(i).copied().unwrap_or(false) {
                let c = colors
                    .get(usize::from(ix.index[i]))
                    .copied()
                    .unwrap_or([0; 3]);
                out.put(x, y, pack([c[0], c[1], c[2], 255]));
            }
        }
    }
    Ok(out)
}

/// `img` (RGBA) with `effect` applied, the same size.
///
/// # Errors
///
/// The image has more than 256 colors (outline, inline and cleanup work on palette
/// images), a setting is out of range, or the engine failed.
pub fn apply(img: &Image, effect: Effect) -> Result<Image> {
    match effect {
        Effect::Outline(c) | Effect::Inline(c) => {
            let (mut ix, mut colors) = index(img)?;
            let k = match colors.iter().position(|&o| o == c) {
                Some(k) => k,
                None if colors.len() < 256 => {
                    colors.push(c);
                    colors.len() - 1
                }
                None => return Err(Error::Invalid("no room for the line color")),
            };
            let k = u8::try_from(k).unwrap_or(u8::MAX);
            let (outline, inline) = if matches!(effect, Effect::Outline(_)) {
                (Some(k), None)
            } else {
                (None, Some(k))
            };
            xd_art_core::post::lines(&mut ix, outline, inline);
            unindex(&ix, &colors)
        }
        Effect::Cleanup(level) => {
            if !(1..=2).contains(&level) {
                return Err(Error::Invalid("cleanup level"));
            }
            let (mut ix, colors) = index(img)?;
            xd_art_core::post::cleanup(&mut ix, level);
            unindex(&ix, &colors)
        }
        Effect::EdgePreserve(strength) => {
            if !(0.0..=1.0).contains(&strength) {
                return Err(Error::Invalid("edge strength"));
            }
            let (_, colors) = index(img)?;
            if colors.is_empty() {
                return Ok(img.clone());
            }
            let mut s = Settings::default();
            s.sample.mode = SampleMode::Edge;
            s.sample.edge_strength = strength;
            s.colors.palette = PaletteSource::Colors(colors);
            convert(img, &s, (img.width(), img.height()), &Cancel::new())
        }
    }
}

/// `effect` on the cel of `layer` at `frame`, as one undo step; with `only`, on the
/// selected pixels alone. Returns the changed area, or `None` without a cel.
///
/// # Errors
///
/// See [`apply`].
pub fn on_cel(
    s: &mut Sprite,
    layer: LayerId,
    frame: usize,
    effect: Effect,
    only: Option<&Mask>,
) -> Result<Option<Rect>> {
    let Some(src) = cel_source(s, layer, frame)? else {
        return Ok(None);
    };
    let out = apply(&src, effect)?;
    apply_cel(s, layer, frame, &out, only).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 5x5 clear image with a red 3x3 square in the middle and one stray blue dot.
    fn shape() -> Image {
        let mut img = Image::new(7, 7, ColorMode::Rgba).unwrap();
        for y in 2..5 {
            for x in 2..5 {
                img.put(x, y, pack([200, 0, 0, 255]));
            }
        }
        img.put(3, 3, pack([0, 0, 200, 255]));
        img
    }

    #[test]
    fn outlines_go_around_and_inlines_go_inside() {
        let out = apply(&shape(), Effect::Outline([0, 0, 0])).unwrap();
        assert_eq!(out.at(1, 3), pack([0, 0, 0, 255]), "next to the shape");
        assert_eq!(out.at(0, 0), 0, "far away stays clear");
        assert_eq!(out.at(2, 2), pack([200, 0, 0, 255]), "the shape stays");
        let inl = apply(&shape(), Effect::Inline([9, 9, 9])).unwrap();
        assert_eq!(inl.at(2, 3), pack([9, 9, 9, 255]));
        assert_eq!(inl.at(1, 3), 0);
    }

    #[test]
    fn cleanup_removes_the_lonely_dot() {
        let out = apply(&shape(), Effect::Cleanup(1)).unwrap();
        assert_eq!(out.at(3, 3), pack([200, 0, 0, 255]));
        assert!(apply(&shape(), Effect::Cleanup(3)).is_err());
    }

    #[test]
    fn edge_smoothing_keeps_the_size_and_colors() {
        let out = apply(&shape(), Effect::EdgePreserve(0.6)).unwrap();
        assert_eq!((out.width(), out.height()), (7, 7));
        for y in 0..7 {
            for x in 0..7 {
                let c = unpack(out.at(x, y));
                if c[3] > 0 {
                    assert!([[200, 0, 0], [0, 0, 200]].contains(&[c[0], c[1], c[2]]));
                }
            }
        }
    }

    #[test]
    fn effects_on_a_cel_undo_in_one_step() {
        let mut s = Sprite::new(7, 7, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("draw");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 7, 7)).unwrap();
        s.edit(id, Rect::new(0, 0, 7, 7))
            .unwrap()
            .blit(&shape(), 0, 0);
        s.commit();
        let before = s.cel_image(l, 0).unwrap().clone();
        on_cel(&mut s, l, 0, Effect::Outline([0, 0, 0]), None).unwrap();
        assert_ne!(s.cel_image(l, 0).unwrap(), &before);
        s.undo();
        assert_eq!(s.cel_image(l, 0).unwrap(), &before);
    }
}
