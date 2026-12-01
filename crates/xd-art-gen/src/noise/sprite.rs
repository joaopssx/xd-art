//! Noise pictures put into documents: as a new sprite, or onto a layer of one.

use xd_art_doc::color::{ColorMode, Rgba};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::{Kind, LayerId};
use xd_art_doc::sprite::Sprite;

use super::field::mix_linear;
use crate::{Error, Result};

/// Where values go in a sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    /// This layer, or a new one above the active one when `None`.
    pub layer: Option<LayerId>,
    /// The active layer, which a new layer goes above.
    pub above: Option<LayerId>,
    /// The first frame written; an animation goes on into the frames after it, which
    /// are added when the sprite has too few.
    pub frame: usize,
    /// Each level takes a palette color, in palette order, instead of a mix of the two
    /// colors.
    pub palette: bool,
}

/// The color for value `v` (`0..=1`): a palette color by its place, or the two colors
/// mixed in linear light.
fn color(s: &Sprite, v: f32, colors: ([u8; 3], [u8; 3]), palette: bool) -> Rgba {
    let n = s.palette().len();
    if palette && n > 0 {
        let i = ((f64::from(v) * n as f64).floor() as usize).min(n - 1);
        return s.palette().get(i);
    }
    let [r, g, b] = mix_linear(colors.0, colors.1, f64::from(v));
    [r, g, b, 255]
}

/// Writes `frames` of values, each the canvas's size row by row, into the sprite as
/// `target` says, as one undo step called "generate noise", only inside the selection
/// when there is one. Returns the layer written.
///
/// # Errors
///
/// A frame's values are not the canvas's size, the layer cannot be drawn on, or the
/// sprite refused a change; nothing changes then.
pub fn put(
    s: &mut Sprite,
    frames: &[Vec<f32>],
    colors: ([u8; 3], [u8; 3]),
    target: Target,
) -> Result<LayerId> {
    let (w, h) = s.size();
    if frames.iter().any(|f| f.len() != w as usize * h as usize) {
        return Err(Error::Invalid("noise size"));
    }
    if let Some(l) = target.layer
        && !s
            .layer(l)
            .is_some_and(|x| x.kind == Kind::Image && !x.locked)
    {
        return Err(Error::Invalid("layer to draw on"));
    }
    s.begin("generate noise");
    let r = write(s, frames, colors, target);
    match r {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    r
}

fn write(
    s: &mut Sprite,
    frames: &[Vec<f32>],
    colors: ([u8; 3], [u8; 3]),
    target: Target,
) -> Result<LayerId> {
    let (w, h) = s.size();
    let layer = if let Some(l) = target.layer {
        l
    } else {
        let parent = target.above.and_then(|l| s.layer(l)).and_then(|l| l.parent);
        let at = target
            .above
            .and_then(|a| s.children(parent).iter().position(|&c| c == a))
            .map_or_else(|| s.children(parent).len(), |i| i + 1);
        s.add_layer("noise", parent, at)?
    };
    let all = Rect::new(0, 0, w, h);
    for (i, values) in frames.iter().enumerate() {
        let f = target.frame + i;
        while s.frame_count() <= f {
            let end = s.frame_count();
            s.add_frame(end);
        }
        let pixels: Vec<(i32, i32, u32)> = (0..h as i32)
            .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
            .filter(|&(x, y)| s.selection().is_none_or(|m| m.contains(x, y)))
            .map(|(x, y)| {
                let v = values[(y as u32 * w + x as u32) as usize];
                (x, y, s.value(color(s, v, colors, target.palette)))
            })
            .collect();
        let id = s.ensure_cel(layer, f, all)?;
        let Some(at) = s.cel(layer, f).copied() else {
            continue;
        };
        if let Some(img) = s.edit(id, Rect::new(-at.x, -at.y, w, h)) {
            for &(x, y, v) in &pixels {
                img.set(x - at.x, y - at.y, v);
            }
        }
    }
    Ok(layer)
}

/// A new RGBA sprite with one frame per picture of `frames` (all the same size), each
/// lasting `ms` milliseconds, its history empty.
///
/// # Errors
///
/// There are no frames, or the sprite refuses their size.
pub fn new_sprite(frames: &[Image], ms: u32) -> Result<Sprite> {
    let first = frames.first().ok_or(crate::Error::Invalid("frame count"))?;
    let (w, h) = (first.width(), first.height());
    let mut s = Sprite::new(w, h, ColorMode::Rgba)?;
    let l = s.image_layers()[0];
    let all = Rect::new(0, 0, w, h);
    for (i, img) in frames.iter().enumerate() {
        if i > 0 {
            s.add_frame(i);
        }
        let id = s.ensure_cel(l, i, all)?;
        if let Some(target) = s.edit(id, all) {
            target.blit(img, 0, 0);
        }
    }
    let ms = u16::try_from(ms.max(1)).unwrap_or(u16::MAX);
    s.set_duration(0..=frames.len() - 1, ms)?;
    s.clear_history();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::field::{Field, Motion};
    use xd_art_core::cancel::Cancel;

    fn canvas(w: u32, h: u32, mode: ColorMode) -> Sprite {
        let mut s = Sprite::new(w, h, mode).unwrap();
        s.clear_history();
        s
    }

    #[test]
    fn noise_goes_onto_a_new_layer_as_one_step() {
        let mut s = canvas(4, 2, ColorMode::Rgba);
        let base = s.image_layers()[0];
        let values = vec![vec![0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0]];
        let t = Target {
            layer: None,
            above: Some(base),
            frame: 0,
            palette: false,
        };
        let l = put(&mut s, &values, ([0; 3], [255; 3]), t).unwrap();
        assert_ne!(l, base);
        assert_eq!(s.image_layers(), vec![base, l], "above the active one");
        let img = s.cel_image(l, 0).unwrap();
        assert_eq!(img.at(1, 0), xd_art_doc::color::pack([255; 4]));
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["generate noise"]);
        s.undo();
        assert_eq!(s.image_layers(), vec![base]);
    }

    #[test]
    fn an_animation_adds_the_frames_it_needs_and_keeps_to_the_selection() {
        let mut s = canvas(3, 1, ColorMode::Rgba);
        let base = s.image_layers()[0];
        let m = xd_art_doc::selection::Mask::rect(3, 1, Rect::new(1, 0, 2, 1));
        s.select(&m, xd_art_doc::selection::Op::Replace).unwrap();
        let frames = vec![vec![1.0; 3], vec![1.0; 3], vec![1.0; 3]];
        let t = Target {
            layer: Some(base),
            above: Some(base),
            frame: 0,
            palette: false,
        };
        put(&mut s, &frames, ([0; 3], [9, 9, 9]), t).unwrap();
        assert_eq!(s.frame_count(), 3);
        let img = s.cel_image(base, 2).unwrap();
        let cel = s.cel(base, 2).copied().unwrap();
        let at = |x: i32| img.get(x - cel.x, -cel.y).unwrap_or(0);
        assert_eq!(at(0), 0, "outside the selection");
        assert_eq!(at(2), xd_art_doc::color::pack([9, 9, 9, 255]));
    }

    #[test]
    fn levels_take_palette_colors_in_an_indexed_sprite() {
        use xd_art_doc::palette::Palette;
        let mut s = canvas(3, 1, ColorMode::Indexed);
        s.set_palette(Palette::new([
            [0, 0, 0, 0],
            [10, 0, 0, 255],
            [20, 0, 0, 255],
        ]))
        .unwrap();
        s.clear_history();
        let base = s.image_layers()[0];
        let t = Target {
            layer: Some(base),
            above: None,
            frame: 0,
            palette: true,
        };
        put(&mut s, &[vec![0.0, 0.5, 0.99]], ([0; 3], [0; 3]), t).unwrap();
        let img = s.cel_image(base, 0).unwrap();
        let cel = s.cel(base, 0).copied().unwrap();
        let got: Vec<u32> = (0..3).map(|x| img.at((x - cel.x) as u32, 0)).collect();
        assert_eq!(got, [0, 1, 2], "each level is an index");
    }

    #[test]
    fn a_wrong_size_or_a_locked_layer_changes_nothing() {
        let mut s = canvas(2, 2, ColorMode::Rgba);
        let base = s.image_layers()[0];
        let t = Target {
            layer: Some(base),
            above: None,
            frame: 0,
            palette: false,
        };
        assert!(put(&mut s, &[vec![0.0; 3]], ([0; 3], [0; 3]), t).is_err());
        s.set_layer(base, None, Some(true), None, None).unwrap();
        s.clear_history();
        assert!(put(&mut s, &[vec![0.0; 4]], ([0; 3], [0; 3]), t).is_err());
        assert_eq!(s.history().done().count(), 0);
    }

    #[test]
    fn every_frame_becomes_a_frame_of_the_sprite() {
        let m = Motion {
            frames: 3,
            fps: 10.0,
            ..Motion::default()
        };
        let frames = Field::default()
            .render_frames((8, 6), ([0; 3], [255; 3]), &m, &Cancel::new())
            .unwrap();
        let s = new_sprite(&frames, m.duration_ms()).unwrap();
        assert_eq!(s.size(), (8, 6));
        assert_eq!(s.frame_count(), 3);
        assert!(s.frames().iter().all(|x| x.duration == 100));
        let l = s.image_layers()[0];
        assert_eq!(s.cel_image(l, 2).unwrap().at(3, 3), frames[2].at(3, 3));
        assert_eq!(s.history().done().count(), 0);
        assert!(new_sprite(&[], 10).is_err());
    }
}
