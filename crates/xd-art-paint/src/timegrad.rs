//! Gradients over time: each frame of a range takes one color from a gradient, by its
//! place in the range, for color fades, sunrises and pulsing light.
//!
//! Frame `i` of `n` sits at `i / (n - 1)` along the gradient, so the first frame takes
//! the first key and the last the last; with looping the colors go there and back, the
//! middle frame at the far end and the last frame back near the first color. The color
//! then fills the frame, tints what is drawn there with a blend mode, or replaces one
//! exact color.

use xd_art_core::gradient::Gradient;
use xd_art_doc::color::{Rgba, unpack};
use xd_art_doc::image::Rect;
use xd_art_doc::layer::{Blend, LayerId};
use xd_art_doc::sprite::Sprite;

use crate::Result;

/// What a frame's color does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// Fills the whole frame (inside the selection).
    Fill,
    /// Goes over what is drawn with this blend and opacity; clear pixels stay clear.
    Tint(Blend, u8),
    /// Takes the place of this exact color.
    Replace(Rgba),
}

/// Where frame `i` of `n` sits along the gradient, 0 to 1.
#[must_use]
pub fn position(i: usize, n: usize, looped: bool) -> f32 {
    if n <= 1 {
        return 0.0;
    }
    let u = i as f32 / (n - 1) as f32;
    if looped {
        1.0 - (1.0 - 2.0 * u).abs()
    } else {
        u
    }
}

/// The new color of `c` for a frame whose color is `k`.
#[must_use]
pub fn color(c: Rgba, k: Rgba, how: Use) -> Rgba {
    match how {
        Use::Fill => k,
        Use::Tint(mode, opacity) if c[3] > 0 => {
            let mut out = crate::blend::blend(mode, c, k, opacity);
            out[3] = c[3];
            out
        }
        Use::Replace(from) if c == from => k,
        Use::Tint(..) | Use::Replace(_) => c,
    }
}

/// Runs the gradient over `frames` (in order) of `layer`, as one undo step called
/// "time gradient". Returns how many pixels changed.
///
/// # Errors
///
/// The layer cannot be drawn on or a frame is past the end; nothing changes then.
pub fn time_gradient(
    s: &mut Sprite,
    layer: LayerId,
    frames: &[usize],
    g: &Gradient,
    how: Use,
    looped: bool,
) -> Result<usize> {
    crate::stroke::drawable(s, layer)?;
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let (w, h) = s.size();
    let canvas = Rect::new(0, 0, w, h);
    let n = frames.len();
    s.begin("time gradient");
    let r = (|| {
        let mut changed = 0;
        for (i, &f) in frames.iter().enumerate() {
            let k = g.at(position(i, n, looped));
            let before = crate::filter::cel_canvas(s, layer, f);
            let writes: Vec<(i32, i32, u32)> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| s.selection().is_none_or(|m| m.contains(x, y)))
                .filter_map(|(x, y)| {
                    let c = unpack(before.at(x as u32, y as u32));
                    let d = color(c, k, how);
                    (c != d).then(|| (x, y, s.value(d)))
                })
                .collect();
            if writes.is_empty() {
                continue;
            }
            let id = s.ensure_cel(layer, f, canvas)?;
            if let Some(at) = s.cel(layer, f).copied()
                && let Some(img) = s.edit(id, Rect::new(-at.x, -at.y, w, h))
            {
                for &(x, y, v) in &writes {
                    img.set(x - at.x, y - at.y, v);
                }
            }
            changed += writes.len();
        }
        Ok(changed)
    })();
    match r {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::gradient::Key;
    use xd_art_doc::color::ColorMode;

    fn grad() -> Gradient {
        Gradient::new(vec![
            Key::new(0.0, [255, 0, 0, 255]),
            Key::new(1.0, [0, 0, 255, 255]),
        ])
    }

    #[test]
    fn the_first_frame_takes_the_first_key_and_the_last_the_last() {
        let mut s = Sprite::new(3, 3, ColorMode::Rgba).unwrap();
        for _ in 0..4 {
            let n = s.frame_count();
            s.add_frame(n);
        }
        let l = s.image_layers()[0];
        let frames: Vec<usize> = (0..5).collect();
        time_gradient(&mut s, l, &frames, &grad(), Use::Fill, false).unwrap();
        let at = |s: &Sprite, f: usize| unpack(crate::filter::cel_canvas(s, l, f).at(1, 1));
        assert_eq!(at(&s, 0), [255, 0, 0, 255]);
        assert_eq!(at(&s, 4), [0, 0, 255, 255]);
        s.undo();
        assert_eq!(at(&s, 0)[3], 0, "one undo step");
    }

    #[test]
    fn looping_comes_back_and_uses_keep_content() {
        assert_eq!(position(0, 5, true), 0.0);
        assert_eq!(position(2, 5, true), 1.0);
        assert_eq!(position(4, 5, true), 0.0);
        assert_eq!(position(0, 1, false), 0.0);
        let k = [0, 0, 255, 255];
        assert_eq!(
            color([1, 2, 3, 0], k, Use::Tint(Blend::Normal, 255)),
            [1, 2, 3, 0],
            "clear stays"
        );
        assert_eq!(
            color([9, 9, 9, 200], k, Use::Tint(Blend::Normal, 255)),
            [0, 0, 255, 200]
        );
        assert_eq!(color([9, 9, 9, 255], k, Use::Replace([9, 9, 9, 255])), k);
        assert_eq!(
            color([8, 9, 9, 255], k, Use::Replace([9, 9, 9, 255])),
            [8, 9, 9, 255]
        );
    }
}
