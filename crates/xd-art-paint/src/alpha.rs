//! Alpha tools: transparency turned into gray, taken away over a color, or taken from
//! another layer.
//!
//! Each runs on the cels of a [`Target`] as one undo step, inside the selection when
//! there is one, like a filter.

use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::filter::{Target, apply, cel_canvas};
use crate::stroke::drawable;

/// What [`alpha_to_gray`] does to a pixel: its alpha as an opaque gray.
#[must_use]
pub fn gray_of_alpha(c: Rgba) -> Rgba {
    [c[3], c[3], c[3], 255]
}

/// What [`remove_alpha`] does to a pixel: laid over `back`, opaque.
#[must_use]
pub fn over(c: Rgba, back: [u8; 3]) -> Rgba {
    let a = u32::from(c[3]);
    let mix = |i: usize| ((u32::from(c[i]) * a + u32::from(back[i]) * (255 - a) + 127) / 255) as u8;
    [mix(0), mix(1), mix(2), 255]
}

fn map(img: &Image, f: impl Fn(Rgba) -> Rgba) -> Image {
    let mut out = img.clone();
    for y in 0..img.height() {
        for x in 0..img.width() {
            out.set(x as i32, y as i32, pack(f(unpack(img.at(x, y)))));
        }
    }
    out
}

/// Every pixel of the target's cels becomes the gray of its alpha, opaque: a picture of
/// where the sprite is see-through. One undo step. Returns how many pixels changed.
///
/// # Errors
///
/// A layer cannot be drawn on, or a frame is past the end.
pub fn alpha_to_gray(s: &mut Sprite, target: &Target) -> Result<usize> {
    apply(s, "alpha to gray", target, |img| map(img, gray_of_alpha))
}

/// Every pixel of the target's cels laid over `back` and made opaque, as one undo step.
/// Returns how many pixels changed.
///
/// # Errors
///
/// A layer cannot be drawn on, or a frame is past the end.
pub fn remove_alpha(s: &mut Sprite, target: &Target, back: [u8; 3]) -> Result<usize> {
    apply(s, "remove alpha", target, |img| map(img, |c| over(c, back)))
}

/// Which part of the mask layer's pixels is the mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MaskBy {
    /// The lightness, times the alpha: black and clear hide, white shows.
    #[default]
    Lightness,
    /// The alpha alone.
    Alpha,
}

/// How much of a pixel shows where the mask is `m`, 0 to 255.
#[must_use]
pub fn mask_amount(m: Rgba, by: MaskBy, invert: bool) -> u8 {
    let v = match by {
        MaskBy::Lightness => {
            let l =
                (2126 * u32::from(m[0]) + 7152 * u32::from(m[1]) + 722 * u32::from(m[2]) + 5000)
                    / 10000;
            (l * u32::from(m[3]) + 127) / 255
        }
        MaskBy::Alpha => u32::from(m[3]),
    } as u8;
    if invert { 255 - v } else { v }
}

/// Uses layer `mask` as the alpha of layer `layer` in every frame of `frames`: each
/// pixel's alpha is multiplied by the mask's amount there, as one undo step. Returns
/// how many pixels changed.
///
/// # Errors
///
/// `layer` cannot be drawn on, `mask` is not a layer, or a frame is past the end;
/// nothing changes then.
pub fn mask_with(
    s: &mut Sprite,
    layer: LayerId,
    mask: LayerId,
    frames: &[usize],
    by: MaskBy,
    invert: bool,
) -> Result<usize> {
    drawable(s, layer)?;
    if s.layer(mask).is_none() {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoLayer(mask.0)));
    }
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let (w, h) = s.size();
    let all = Rect::new(0, 0, w, h);
    let mut writes = Vec::new();
    for &f in frames {
        let (img, m) = (cel_canvas(s, layer, f), cel_canvas(s, mask, f));
        let sel = s.selection();
        let px: Vec<(i32, i32, u32)> = (0..h as i32)
            .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| sel.is_none_or(|sm| sm.contains(x, y)))
            .filter_map(|(x, y)| {
                let c = unpack(img.at(x as u32, y as u32));
                let k = u32::from(mask_amount(unpack(m.at(x as u32, y as u32)), by, invert));
                let a = ((u32::from(c[3]) * k + 127) / 255) as u8;
                (a != c[3]).then(|| (x, y, s.value([c[0], c[1], c[2], a])))
            })
            .collect();
        if !px.is_empty() {
            writes.push((f, px));
        }
    }
    let changed = writes.iter().map(|(_, p)| p.len()).sum();
    s.begin("layer as mask");
    for (f, px) in writes {
        let id = match s.ensure_cel(layer, f, all) {
            Ok(id) => id,
            Err(e) => {
                s.rollback();
                return Err(e.into());
            }
        };
        let Some(at) = s.cel(layer, f).copied() else {
            continue;
        };
        if let Some(img) = s.edit(id, Rect::new(-at.x, -at.y, w, h)) {
            for (x, y, v) in px {
                img.set(x - at.x, y - at.y, v);
            }
        }
    }
    s.commit();
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn sprite(px: &[Rgba]) -> (Sprite, LayerId) {
        let mut s = Sprite::new(px.len() as u32, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        let all = Rect::new(0, 0, px.len() as u32, 1);
        let id = s.ensure_cel(l, 0, all).unwrap();
        let img = s.edit(id, all).unwrap();
        for (x, c) in px.iter().enumerate() {
            img.set(x as i32, 0, pack(*c));
        }
        s.clear_history();
        (s, l)
    }

    fn row(s: &Sprite, l: LayerId) -> Vec<Rgba> {
        let cel = s.cel(l, 0).copied().unwrap();
        let img = s.cel_image(l, 0).unwrap();
        (0..s.size().0 as i32)
            .map(|x| unpack(img.get(x - cel.x, -cel.y).unwrap_or(0)))
            .collect()
    }

    #[test]
    fn alpha_becomes_gray_and_opaque() {
        let (mut s, l) = sprite(&[[9, 9, 9, 0], [200, 1, 1, 128], [5, 5, 5, 255]]);
        alpha_to_gray(&mut s, &Target::cel(l, 0)).unwrap();
        assert_eq!(
            row(&s, l),
            [[0, 0, 0, 255], [128, 128, 128, 255], [255, 255, 255, 255]]
        );
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["alpha to gray"]);
    }

    #[test]
    fn removing_alpha_lays_pixels_over_the_color() {
        assert_eq!(over([255, 0, 0, 0], [0, 0, 255]), [0, 0, 255, 255]);
        assert_eq!(over([255, 0, 0, 255], [0, 0, 255]), [255, 0, 0, 255]);
        assert_eq!(over([255, 0, 0, 128], [0, 0, 0]), [128, 0, 0, 255]);
        let (mut s, l) = sprite(&[[0, 0, 0, 0]; 2]);
        remove_alpha(&mut s, &Target::cel(l, 0), [10, 20, 30]).unwrap();
        assert_eq!(
            row(&s, l),
            [[10, 20, 30, 255]; 2],
            "all transparent becomes all color"
        );
        let (mut s, l) = sprite(&[[1, 2, 3, 255]]);
        assert_eq!(
            remove_alpha(&mut s, &Target::cel(l, 0), [0; 3]).unwrap(),
            0,
            "nothing to do"
        );
    }

    #[test]
    fn a_layer_masks_another() {
        let (mut s, l) = sprite(&[[200, 0, 0, 255]; 3]);
        let m = s.add_layer("mask", None, 1).unwrap();
        let all = Rect::new(0, 0, 3, 1);
        let id = s.ensure_cel(m, 0, all).unwrap();
        let img = s.edit(id, all).unwrap();
        for (x, v) in [0u8, 128, 255].into_iter().enumerate() {
            img.set(x as i32, 0, pack([v, v, v, 255]));
        }
        s.clear_history();
        mask_with(&mut s, l, m, &[0], MaskBy::Lightness, false).unwrap();
        let a: Vec<u8> = row(&s, l).iter().map(|c| c[3]).collect();
        assert_eq!(a, [0, 128, 255]);
        s.undo();
        mask_with(&mut s, l, m, &[0], MaskBy::Lightness, true).unwrap();
        let a: Vec<u8> = row(&s, l).iter().map(|c| c[3]).collect();
        assert_eq!(a, [255, 127, 0], "inverted");
        assert_eq!(mask_amount([0, 0, 0, 77], MaskBy::Alpha, false), 77);
        assert!(mask_with(&mut s, l, m, &[5], MaskBy::Alpha, false).is_err());
    }
}
