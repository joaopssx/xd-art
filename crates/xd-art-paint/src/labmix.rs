//! Blending two layers through CIELAB or LCH instead of RGB.
//!
//! Mixing in RGB goes through grays and dull colors between two hues; in LAB the
//! middle keeps a lightness between the two, and in LCH it keeps the chroma too and
//! turns the hue, the short way round, the long way, or a chosen direction. Alpha is
//! mixed straight. Where one side is transparent the other side's color is taken, so
//! edges do not darken.

use xd_art_core::cielab::{self, Lab, Lch};
use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::filter::cel_canvas;
use crate::stroke::drawable;

/// Which way round the hue turns in LCH.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Hue {
    /// The shorter way.
    #[default]
    Short,
    /// The longer way.
    Long,
    /// Toward lower angles.
    Clockwise,
    /// Toward higher angles.
    Counterclockwise,
}

/// The space two colors are mixed in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Space {
    /// Straight lines in CIELAB.
    #[default]
    Lab,
    /// Lightness, chroma and hue each on their own, the hue turning as said.
    Lch(Hue),
}

/// Below this chroma a color is gray and its hue means nothing.
const GRAY: f64 = 1e-6;

/// The degrees hue `from` turns to reach `to` the way `h` says.
#[must_use]
pub fn turn(from: f64, to: f64, h: Hue) -> f64 {
    let d = (to - from).rem_euclid(360.0);
    let short = if d > 180.0 { d - 360.0 } else { d };
    match h {
        Hue::Short => short,
        Hue::Long if short == 0.0 => 0.0,
        Hue::Long => short - 360.0 * short.signum(),
        Hue::Counterclockwise => d,
        Hue::Clockwise if d == 0.0 => 0.0,
        Hue::Clockwise => d - 360.0,
    }
}

/// `a` and `b` mixed `t` (0 is `a`, 1 is `b`) in `space`, and whether the result had
/// to be brought back inside sRGB.
#[must_use]
pub fn mix(a: Rgba, b: Rgba, t: f64, space: Space) -> (Rgba, bool) {
    let t = t.clamp(0.0, 1.0);
    let alpha = (f64::from(a[3]) + (f64::from(b[3]) - f64::from(a[3])) * t).round() as u8;
    let (a, b) = match (a[3], b[3]) {
        (0, 0) => return ([0; 4], false),
        (0, _) => (b, b),
        (_, 0) => (a, a),
        _ => (a, b),
    };
    let la = cielab::from_srgb(cielab::unit([a[0], a[1], a[2]]));
    let lb = cielab::from_srgb(cielab::unit([b[0], b[1], b[2]]));
    let lerp = |x: f64, y: f64| x + (y - x) * t;
    let out = match space {
        Space::Lab => Lab {
            l: lerp(la.l, lb.l),
            a: lerp(la.a, lb.a),
            b: lerp(la.b, lb.b),
        },
        Space::Lch(way) => {
            let (ca, cb) = (cielab::lch(la), cielab::lch(lb));
            let ha = if ca.c < GRAY { cb.h } else { ca.h };
            let hb = if cb.c < GRAY { ha } else { cb.h };
            cielab::lab(Lch {
                l: lerp(ca.l, cb.l),
                c: lerp(ca.c, cb.c),
                h: ha + turn(ha, hb, way) * t,
            })
        }
    };
    let (rgb, clipped) = cielab::to_srgb(out);
    let [r, g, bl] = cielab::bytes(rgb);
    ([r, g, bl, alpha], clipped)
}

/// How two layers are blended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    /// The space.
    pub space: Space,
    /// How much of the second layer, 0 to 1, where there is no factor layer.
    pub amount: f64,
    /// A layer whose lightness gives the amount pixel by pixel instead.
    pub factor: Option<LayerId>,
}

impl Default for Blend {
    fn default() -> Self {
        Self {
            space: Space::Lab,
            amount: 0.5,
            factor: None,
        }
    }
}

/// The lightness of `c`, 0 to 1, for a factor layer; transparent is 0.
fn amount_of(c: Rgba) -> f64 {
    let l = 0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2]);
    l / 255.0 * f64::from(c[3]) / 255.0
}

/// Blends layer `a` with layer `b` in every frame of `frames` onto a new layer "blend"
/// above `b`, as one undo step. Returns the new layer and how many pixels were cut
/// back into sRGB.
///
/// # Errors
///
/// A layer is not an image layer, a frame is past the end, or the sprite refused a
/// change; nothing changes then.
pub fn blend_layers(
    s: &mut Sprite,
    a: LayerId,
    b: LayerId,
    frames: &[usize],
    o: &Blend,
) -> Result<(LayerId, usize)> {
    for l in [Some(a), Some(b), o.factor].into_iter().flatten() {
        if s.layer(l)
            .is_none_or(|x| x.kind != xd_art_doc::layer::Kind::Image)
        {
            drawable(s, l)?;
        }
    }
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let (w, h) = s.size();
    let mut clipped = 0;
    let mut out = Vec::new();
    for &f in frames {
        let (pa, pb) = (cel_canvas(s, a, f), cel_canvas(s, b, f));
        let pf = o.factor.map(|l| cel_canvas(s, l, f));
        let mut img = pa.clone();
        for y in 0..h {
            for x in 0..w {
                let t = pf
                    .as_ref()
                    .map_or(o.amount, |p| amount_of(unpack(p.at(x, y))));
                let (c, cut) = mix(unpack(pa.at(x, y)), unpack(pb.at(x, y)), t, o.space);
                clipped += usize::from(cut);
                img.set(x as i32, y as i32, pack(c));
            }
        }
        out.push((f, img));
    }
    s.begin("lab blend");
    let made = (|| {
        let parent = s.layer(b).and_then(|l| l.parent);
        let at = s
            .children(parent)
            .iter()
            .position(|&c| c == b)
            .map_or(0, |i| i + 1);
        let layer = s.add_layer("blend", parent, at)?;
        let all = Rect::new(0, 0, w, h);
        for (f, img) in &out {
            let values: Vec<u32> = img.pixels().map(|v| s.value(unpack(v))).collect();
            let id = s.ensure_cel(layer, *f, all)?;
            if let Some(target) = s.edit(id, all) {
                for (i, v) in values.into_iter().enumerate() {
                    target.set((i as u32 % w) as i32, (i as u32 / w) as i32, v);
                }
            }
        }
        Ok(layer)
    })();
    match made {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    made.map(|l| (l, clipped))
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    #[test]
    fn hue_turns_each_way() {
        assert_eq!(turn(350.0, 10.0, Hue::Short), 20.0);
        assert_eq!(turn(350.0, 10.0, Hue::Long), -340.0);
        assert_eq!(turn(10.0, 350.0, Hue::Counterclockwise), 340.0);
        assert_eq!(turn(10.0, 350.0, Hue::Clockwise), -20.0);
        assert_eq!(turn(40.0, 40.0, Hue::Long), 0.0);
    }

    #[test]
    fn the_ends_are_the_two_colors() {
        let (a, b) = ([200, 30, 40, 255], [20, 60, 220, 255]);
        for space in [Space::Lab, Space::Lch(Hue::Short), Space::Lch(Hue::Long)] {
            assert_eq!(mix(a, b, 0.0, space).0, a, "{space:?}");
            assert_eq!(mix(a, b, 1.0, space).0, b, "{space:?}");
        }
    }

    #[test]
    fn lab_keeps_the_middle_lighter_than_rgb_does() {
        let (yellow, blue) = ([255, 255, 0, 255], [0, 0, 255, 255]);
        let (mid, _) = mix(yellow, blue, 0.5, Space::Lab);
        let l = cielab::from_srgb(cielab::unit([mid[0], mid[1], mid[2]])).l;
        let rgb_mid = cielab::from_srgb([0.5, 0.5, 0.5]).l;
        assert!(l > rgb_mid, "{l} against {rgb_mid}");
        assert!(
            (l - f64::midpoint(97.14, 32.30)).abs() < 1.0,
            "halfway in lightness: {l}"
        );
    }

    #[test]
    fn transparent_sides_take_the_other_color() {
        let (red, clear) = ([255, 0, 0, 255], [0, 0, 0, 0]);
        let (c, _) = mix(red, clear, 0.5, Space::Lab);
        assert_eq!(c, [255, 0, 0, 128]);
        assert_eq!(mix(clear, clear, 0.3, Space::Lab).0, [0; 4]);
    }

    #[test]
    fn two_layers_blend_onto_a_new_one_with_a_factor_layer() {
        let mut s = Sprite::new(2, 1, ColorMode::Rgba).unwrap();
        let a = s.image_layers()[0];
        let b = s.add_layer("b", None, 1).unwrap();
        let f = s.add_layer("f", None, 2).unwrap();
        let all = Rect::new(0, 0, 2, 1);
        for (l, px) in [
            (a, [[255, 0, 0, 255]; 2]),
            (b, [[0, 0, 255, 255]; 2]),
            (f, [[0, 0, 0, 255], [255, 255, 255, 255]]),
        ] {
            let id = s.ensure_cel(l, 0, all).unwrap();
            let img = s.edit(id, all).unwrap();
            img.set(0, 0, pack(px[0]));
            img.set(1, 0, pack(px[1]));
        }
        s.clear_history();
        let o = Blend {
            factor: Some(f),
            ..Blend::default()
        };
        let (l, _) = blend_layers(&mut s, a, b, &[0], &o).unwrap();
        let img = s.cel_image(l, 0).unwrap();
        let cel = s.cel(l, 0).copied().unwrap();
        assert_eq!(
            unpack(img.at((0 - cel.x) as u32, 0)),
            [255, 0, 0, 255],
            "black is all a"
        );
        assert_eq!(
            unpack(img.at((1 - cel.x) as u32, 0)),
            [0, 0, 255, 255],
            "white is all b"
        );
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["lab blend"]);
    }
}
