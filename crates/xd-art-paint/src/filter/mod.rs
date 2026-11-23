//! Filters: whole-image changes such as replacing a color.
//!
//! Every filter is a pure function from an RGBA image and its parameters to a new RGBA
//! image of the same size, and does nothing until called. [`apply`] runs one on the
//! cels a [`Target`] names, as one undo step: each cel is laid on a transparent image
//! the size of the canvas, filtered, and only the pixels that changed (inside the
//! selection, when there is one) are written back in the sprite's own mode. Indexed
//! sprites take the closest palette color; filters that can do better there (change the
//! palette instead) say so in their own module.

pub mod convolve;
pub mod curve;
pub mod invert;
pub mod kernels;
pub mod median;
pub mod replace;

use std::collections::HashSet;

use xd_art_doc::color::{pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::stroke::drawable;

/// The cels a filter changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// Image layers to filter.
    pub layers: Vec<LayerId>,
    /// Frames to filter.
    pub frames: Vec<usize>,
}

impl Target {
    /// One layer in one frame.
    #[must_use]
    pub fn cel(layer: LayerId, frame: usize) -> Self {
        Self {
            layers: vec![layer],
            frames: vec![frame],
        }
    }
}

/// The cel of `layer` in `frame` laid on a transparent RGBA image the size of the
/// canvas. Transparent everywhere when there is no cel.
#[must_use]
pub fn cel_canvas(s: &Sprite, layer: LayerId, frame: usize) -> Image {
    let (w, h) = s.size();
    let mut out = crate::compose::canvas(s);
    if let (Some(cel), Some(img)) = (s.cel(layer, frame), s.cel_image(layer, frame)) {
        let r = cel.rect(img).intersect(Rect::new(0, 0, w, h));
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let v = img.at((x - cel.x) as u32, (y - cel.y) as u32);
                out.set(x, y, pack(s.rgba(v)));
            }
        }
    }
    out
}

/// Runs `filter` on every cel of `target` as one undo step called `label`, and returns
/// how many pixels changed. Cels that share pixels (linked cels) are filtered once.
/// Empty cels are left empty.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on, or a frame is past the end. Nothing changes
/// then.
pub fn apply(
    s: &mut Sprite,
    label: &str,
    target: &Target,
    filter: impl Fn(&Image) -> Image,
) -> Result<usize> {
    for &l in &target.layers {
        drawable(s, l)?;
    }
    if let Some(&f) = target.frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let (w, h) = s.size();
    let canvas = Rect::new(0, 0, w, h);
    s.begin(label);
    let mut seen = HashSet::new();
    let mut changed = 0;
    for &l in &target.layers {
        for &f in &target.frames {
            let Some(cel) = s.cel(l, f).copied() else {
                continue;
            };
            if !seen.insert(cel.image) {
                continue;
            }
            let before = cel_canvas(s, l, f);
            let after = filter(&before);
            let sel = s.selection();
            let writes: Vec<(i32, i32, u32)> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| sel.is_none_or(|m| m.contains(x, y)))
                .filter_map(|(x, y)| {
                    let (a, b) = (before.at(x as u32, y as u32), after.get(x, y)?);
                    (a != b).then(|| (x, y, s.value(unpack(b))))
                })
                .collect();
            if writes.is_empty() {
                continue;
            }
            let id = match s.ensure_cel(l, f, canvas) {
                Ok(id) => id,
                Err(e) => {
                    s.rollback();
                    return Err(e.into());
                }
            };
            let Some(at) = s.cel(l, f).copied() else {
                continue;
            };
            seen.insert(id);
            if let Some(img) = s.edit(id, Rect::new(-at.x, -at.y, w, h)) {
                for &(x, y, v) in &writes {
                    img.set(x - at.x, y - at.y, v);
                }
            }
            changed += writes.len();
        }
    }
    s.commit();
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, Rgba};
    use xd_art_doc::selection::{Mask, Op};

    /// Every pixel black, `w` by 1, in a small cel at x = 1 on frame 0.
    fn sprite(w: u32) -> (Sprite, LayerId) {
        let mut s = Sprite::new(w, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.add_frame(1);
        s.begin("dots");
        let id = s.ensure_cel(l, 0, Rect::new(1, 0, 2, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 2, 1)).unwrap();
        img.set(0, 0, pack([0, 0, 0, 255]));
        img.set(1, 0, pack([0, 0, 0, 255]));
        s.commit();
        (s, l)
    }

    fn white_where_black(img: &Image) -> Image {
        let mut out = img.clone();
        for y in 0..img.height() {
            for x in 0..img.width() {
                if unpack(img.at(x, y)) == [0, 0, 0, 255] {
                    out.put(x, y, pack([255; 4]));
                }
            }
        }
        out
    }

    fn seen(s: &Sprite, l: LayerId, f: usize) -> Vec<Rgba> {
        cel_canvas(s, l, f).pixels().map(unpack).collect()
    }

    #[test]
    fn a_filter_is_one_undo_step_inside_the_selection() {
        let (mut s, l) = sprite(4);
        s.select(&Mask::rect(4, 1, Rect::new(2, 0, 2, 1)), Op::Replace)
            .unwrap();
        let steps_sel = s.history().done().count();
        let n = apply(&mut s, "whiten", &Target::cel(l, 0), white_where_black).unwrap();
        assert_eq!(n, 1, "only the selected black pixel");
        assert_eq!(seen(&s, l, 0), [[0; 4], [0, 0, 0, 255], [255; 4], [0; 4]]);
        assert_eq!(s.history().done().count(), steps_sel + 1);
        s.undo();
        assert_eq!(seen(&s, l, 0)[2], [0, 0, 0, 255]);
    }

    #[test]
    fn linked_cels_are_filtered_once_and_empty_cels_stay_empty() {
        let (mut s, l) = sprite(4);
        s.link_cel(l, 0, 1).unwrap();
        // A filter that would darken twice if it ran twice.
        let n = apply(
            &mut s,
            "darker",
            &Target {
                layers: vec![l],
                frames: vec![0, 1],
            },
            |img| {
                let mut out = img.clone();
                for y in 0..img.height() {
                    for x in 0..img.width() {
                        let c = unpack(img.at(x, y));
                        if c[3] > 0 {
                            out.put(x, y, pack([c[0].saturating_add(10), 0, 0, 255]));
                        }
                    }
                }
                out
            },
        )
        .unwrap();
        assert_eq!(n, 2);
        assert_eq!(seen(&s, l, 1)[1], [10, 0, 0, 255]);
        assert_eq!(seen(&s, l, 0), seen(&s, l, 1));
        let (mut s, l) = sprite(4);
        let n = apply(&mut s, "x", &Target::cel(l, 1), white_where_black).unwrap();
        assert_eq!(n, 0);
        assert!(s.cel(l, 1).is_none());
        assert!(apply(&mut s, "x", &Target::cel(l, 9), white_where_black).is_err());
    }
}
