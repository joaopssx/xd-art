//! Filters: whole-image changes such as replacing a color.
//!
//! Every filter is a pure function from an RGBA image and its parameters to a new RGBA
//! image of the same size, and does nothing until called. [`apply`] runs one on the
//! cels a [`Target`] names, as one undo step: each cel is laid on a transparent image
//! the size of the canvas, filtered, and only the pixels that changed (inside the
//! selection, when there is one) are written back in the sprite's own mode. Indexed
//! sprites take the closest palette color; filters that can do better there (change the
//! palette instead) say so in their own module.
//!
//! A target also names the channels a filter may change. The others keep the values
//! they had, on pixels and on palette colors alike, so a blur of the alpha alone or a
//! curve on the red alone is the same filter with a narrower target.

pub mod adjust;
pub mod convolve;
pub mod curve;
pub mod hue;
pub mod invert;
pub mod kernels;
pub mod lab;
pub mod median;
pub mod replace;

use std::collections::HashSet;

use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::stroke::drawable;

/// Which of red, green, blue and alpha a filter may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Channels(pub [bool; 4]);

impl Default for Channels {
    fn default() -> Self {
        Self([true; 4])
    }
}

impl Channels {
    /// `after` in the channels that may change, `before` in the others.
    #[must_use]
    pub fn mix(self, before: Rgba, after: Rgba) -> Rgba {
        [0, 1, 2, 3].map(|i| if self.0[i] { after[i] } else { before[i] })
    }
}

/// The cels a filter changes, and which channels.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// Image layers to filter.
    pub layers: Vec<LayerId>,
    /// Frames to filter.
    pub frames: Vec<usize>,
    /// The channels that may change.
    pub channels: Channels,
}

impl Target {
    /// One layer in one frame, every channel.
    #[must_use]
    pub fn cel(layer: LayerId, frame: usize) -> Self {
        Self {
            layers: vec![layer],
            frames: vec![frame],
            channels: Channels::default(),
        }
    }
}

/// Recolors every palette color but the transparent index with `f`, within the
/// target's channels, as one undo step called `label`. Returns how many changed.
///
/// # Errors
///
/// A layer of `target` cannot be drawn on.
pub fn recolor_palette(
    s: &mut Sprite,
    label: &str,
    target: &Target,
    f: impl Fn(Rgba) -> Rgba,
) -> Result<usize> {
    for &l in &target.layers {
        drawable(s, l)?;
    }
    let clear = s.palette().transparent().map(usize::from);
    let changes: Vec<(usize, Rgba)> = s
        .palette()
        .colors()
        .enumerate()
        .filter(|&(i, _)| Some(i) != clear)
        .filter_map(|(i, old)| {
            let new = target.channels.mix(old, f(old));
            (new != old).then_some((i, new))
        })
        .collect();
    s.begin(label);
    for &(i, c) in &changes {
        s.set_palette_color(i, c);
    }
    s.commit();
    Ok(changes.len())
}

/// One of the filters with its settings, so a dialog or a script can hold any of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    /// Replace colors.
    Replace(Vec<replace::Replace>),
    /// Invert colors, and how in an indexed sprite.
    Invert(invert::Invert, invert::Indexed),
    /// Color curves.
    Curves(curve::Curves),
    /// Convolution.
    Convolve(convolve::Convolution),
    /// Median despeckle.
    Despeckle(median::Despeckle),
    /// Hue, saturation and lightness shift, and what it changes.
    Hue(hue::Shift, hue::Scope),
    /// Exposure, gamma, contrast, brightness, hue, saturation and lightness.
    Adjust(adjust::Adjust),
    /// Fewer colors, dithered, and where the palette comes from.
    Reduce(crate::reduce::Reduce, crate::reduce::Source),
    /// Inversion in CIELAB.
    LabInvert(lab::Flip),
    /// Seeded grain in LCH.
    Grain(lab::Grain),
}

impl Filter {
    /// The name of its undo step.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Replace(_) => "replace color",
            Self::Invert(..) => "invert",
            Self::Curves(_) => "curves",
            Self::Convolve(_) => "convolution",
            Self::Despeckle(_) => "despeckle",
            Self::Hue(..) => "hue and saturation",
            Self::Adjust(_) => "color adjust",
            Self::Reduce(..) => "reduce colors",
            Self::LabInvert(_) => "lab invert",
            Self::Grain(_) => "lch noise",
        }
    }

    /// Runs on the cels of `target` as one undo step, each filter its own way in an
    /// indexed sprite. Returns how many pixels or palette colors changed.
    ///
    /// # Errors
    ///
    /// A layer of `target` cannot be drawn on, or a frame is past the end.
    pub fn run(&self, s: &mut Sprite, target: &Target) -> Result<usize> {
        match self {
            Self::Replace(rules) => replace::replace_in(s, target, rules).map(|d| match d {
                replace::Done::Palette(n) | replace::Done::Pixels(n) => n,
            }),
            Self::Invert(how, way) => invert::invert_in(s, target, *how, *way),
            Self::Curves(c) => curve::curves_in(s, target, c),
            Self::Convolve(c) => apply(s, self.name(), target, |img| convolve::convolve(img, c)),
            Self::Despeckle(d) => median::despeckle_in(s, target, d),
            Self::Hue(sh, scope) => hue::shift_in(s, target, sh, *scope),
            Self::Adjust(a) => adjust::adjust_in(s, target, a),
            Self::Reduce(r, source) => {
                let first = target.frames.first().copied().unwrap_or(0);
                let palette = crate::reduce::palette_of(*source, s, first);
                apply(s, self.name(), target, |img| {
                    crate::reduce::reduce(img, &palette, r)
                })
            }
            Self::LabInvert(flip) => lab::invert_in(s, target, *flip),
            Self::Grain(g) => lab::grain_in(s, target, g),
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
                    let a = before.at(x as u32, y as u32);
                    let b = pack(target.channels.mix(unpack(a), unpack(after.get(x, y)?)));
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
    fn only_the_target_channels_change() {
        let (mut s, l) = sprite(3);
        let alpha_only = Target {
            channels: Channels([false, false, false, true]),
            ..Target::cel(l, 0)
        };
        Filter::Invert(invert::Invert::Channels, invert::Indexed::Pixels)
            .run(&mut s, &alpha_only)
            .unwrap();
        assert_eq!(
            seen(&s, l, 0)[1],
            [0, 0, 0, 255],
            "invert keeps alpha anyway"
        );
        let blur = convolve::Convolution {
            alpha: true,
            ..convolve::Convolution::new(convolve::Kernel::grid(3, vec![1.0; 9]).unwrap())
        };
        Filter::Convolve(blur).run(&mut s, &alpha_only).unwrap();
        let px = seen(&s, l, 0);
        assert_eq!(px[0], [0, 0, 0, 85], "the alpha spread, the color did not");
        // On a palette, the red curve alone leaves green and blue.
        let mut s = Sprite::new(1, 1, ColorMode::Indexed).unwrap();
        s.set_palette(xd_art_doc::palette::Palette::new([[100, 100, 100, 255]]))
            .unwrap();
        let red = Target {
            channels: Channels([true, false, false, false]),
            ..Target::cel(s.image_layers()[0], 0)
        };
        let darker = curve::Curves {
            rgb: curve::Curve::new(vec![(0, 0), (255, 128)]),
            ..curve::Curves::default()
        };
        Filter::Curves(darker).run(&mut s, &red).unwrap();
        assert_eq!(s.palette().get(0), [50, 100, 100, 255]);
    }

    #[test]
    fn every_filter_names_its_step() {
        let (mut s, l) = sprite(3);
        let all = [
            Filter::Replace(vec![replace::Replace::new([0, 0, 0, 255], [9, 9, 9, 255])]),
            Filter::Invert(invert::Invert::Lightness, invert::Indexed::Palette),
            Filter::Curves(curve::Curves::default()),
            Filter::Convolve(convolve::Convolution::new(
                convolve::Kernel::grid(1, vec![1.0]).unwrap(),
            )),
            Filter::Despeckle(median::Despeckle::default()),
        ];
        for f in all {
            let before = s.history().done().count();
            let changed = f.run(&mut s, &Target::cel(l, 0)).unwrap();
            let after = s.history().done().count();
            assert!(after <= before + 1, "{}: one step at most", f.name());
            if changed > 0 {
                assert_eq!(s.history().done().last(), Some(f.name()));
            }
        }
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
                channels: Channels::default(),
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
