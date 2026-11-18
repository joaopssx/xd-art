//! Onion skin: neighbouring frames shown faintly under the current one.
//!
//! Frames before the current one are tinted one color (red unless set), frames after it
//! another (blue), so it is clear which way the motion goes. The nearest neighbour is
//! the most visible; further ones fade, by the same amount each step or by half each
//! step ([`Decay`]). Everything happens inside the area being recomposited, so the cost
//! is the dirty area times the number of frames shown.

use xd_art_doc::color::{self, ColorMode, Rgba};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::Blend;
use xd_art_doc::sprite::Sprite;

use crate::blend::blend;
use crate::compose;

/// Tint of the frames before the current one.
pub const BEFORE: [u8; 3] = [255, 70, 70];
/// Tint of the frames after the current one.
pub const AFTER: [u8; 3] = [70, 140, 255];

/// How skins further from the current frame fade.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Decay {
    /// The same amount each step, down to a share of the nearest at the farthest.
    #[default]
    Even,
    /// Half as visible as the one before, each step.
    Halving,
}

/// Onion skin settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent switches of the onion row"
)]
pub struct Onion {
    /// How many frames before the current one to show.
    pub before: u8,
    /// How many frames after it.
    pub after: u8,
    /// Opacity of the nearest neighbour.
    pub opacity: u8,
    /// Whether to tint them, or show their own colors.
    pub tint: bool,
    /// Tint of the frames before the current one.
    pub before_tint: [u8; 3],
    /// Tint of the frames after it.
    pub after_tint: [u8; 3],
    /// How further skins fade.
    pub decay: Decay,
    /// Draw only the edge of each skin's drawing (a drawn pixel next to an empty one),
    /// in the tint, so skins do not cover the current frame's shapes.
    pub outline: bool,
    /// Show only frames of the tag around the current frame (the shortest one holding
    /// it), so the skins of another animation do not show.
    pub in_tag: bool,
    /// Show only this layer in the skins (the current frame still shows everything).
    pub layer: Option<xd_art_doc::layer::LayerId>,
    /// Draw the skins over the current frame instead of under it.
    pub front: bool,
}

impl Default for Onion {
    fn default() -> Self {
        Self {
            before: 1,
            after: 1,
            opacity: 100,
            tint: true,
            before_tint: BEFORE,
            after_tint: AFTER,
            decay: Decay::Even,
            outline: false,
            in_tag: false,
            layer: None,
            front: false,
        }
    }
}

impl Onion {
    /// The frames to show under `current`, farthest first, each with its opacity and
    /// tint. Frames outside the animation are skipped, not wrapped around.
    #[must_use]
    pub fn frames(&self, current: usize, count: usize) -> Vec<(usize, u8, Option<[u8; 3]>)> {
        self.frames_within(current, (0, count.saturating_sub(1)))
    }

    /// Like [`Onion::frames`], keeping only frames from `range.0` to `range.1`.
    #[must_use]
    pub fn frames_within(
        &self,
        current: usize,
        range: (usize, usize),
    ) -> Vec<(usize, u8, Option<[u8; 3]>)> {
        let (lo, hi) = range;
        let count = hi + 1;
        let mut out = Vec::new();
        let fade = |d: u8, n: u8| -> u8 {
            match self.decay {
                Decay::Even => {
                    (u32::from(self.opacity) * u32::from(n + 1 - d) / u32::from(n)) as u8
                }
                Decay::Halving => (u32::from(self.opacity) >> (d - 1).min(31)) as u8,
            }
        };
        for d in (1..=self.before).rev() {
            if let Some(f) = current.checked_sub(usize::from(d)).filter(|&f| f >= lo) {
                out.push((
                    f,
                    fade(d, self.before),
                    self.tint.then_some(self.before_tint),
                ));
            }
        }
        for d in (1..=self.after).rev() {
            let f = current + usize::from(d);
            if f < count {
                out.push((f, fade(d, self.after), self.tint.then_some(self.after_tint)));
            }
        }
        out
    }
}

fn tinted(c: Rgba, tint: Option<[u8; 3]>) -> Rgba {
    match tint {
        // Halfway between the color and the tint: the shape stays readable and the
        // direction is still obvious.
        Some(t) => [
            u8::midpoint(c[0], t[0]),
            u8::midpoint(c[1], t[1]),
            u8::midpoint(c[2], t[2]),
            c[3],
        ],
        None => c,
    }
}

/// Composites `frame` with its onion skin into `out` inside `area`.
pub fn frame(s: &Sprite, frame: usize, area: Rect, out: &mut Image, onion: &Onion) {
    let area = area.intersect(out.rect());
    if area.is_empty() {
        return;
    }
    let all = (0, s.frame_count().saturating_sub(1));
    let range = if onion.in_tag {
        s.tags()
            .iter()
            .filter(|t| (t.from..=t.to).contains(&frame))
            .min_by_key(|t| t.to - t.from)
            .map_or(all, |t| (t.from, t.to))
    } else {
        all
    };
    let skins = onion.frames_within(frame, range);
    if skins.is_empty() {
        compose::frame(s, frame, area, out);
        return;
    }
    let Ok(mut tmp) = Image::new(out.width(), out.height(), ColorMode::Rgba) else {
        return;
    };
    let mut acc = vec![0u32; area.w as usize * area.h as usize];
    // Outlines look one pixel around each pixel, so skins are composited a little wider.
    let wide = Rect::new(area.x - 1, area.y - 1, area.w + 2, area.h + 2).intersect(out.rect());
    // Behind: skins first, the current frame over them. In front: the other way round.
    let current = [(frame, 255, None)];
    let order: Vec<(usize, u8, Option<[u8; 3]>)> = if onion.front {
        current.into_iter().chain(skins).collect()
    } else {
        skins.into_iter().chain(current).collect()
    };
    for (f, opacity, tint) in order {
        let skin = f != frame;
        let at = if skin && onion.outline { wide } else { area };
        match onion.layer.filter(|_| skin) {
            Some(l) => compose::one_layer(s, l, f, at, &mut tmp),
            None => compose::frame(s, f, at, &mut tmp),
        }
        let drawn = |x: i32, y: i32| tmp.get(x, y).is_some_and(|v| color::unpack(v)[3] != 0);
        for (i, a) in acc.iter_mut().enumerate() {
            let (x, y) = (
                area.x + (i as u32 % area.w) as i32,
                area.y + (i as u32 / area.w) as i32,
            );
            let mut src = tinted(color::unpack(tmp.at(x as u32, y as u32)), tint);
            if skin && onion.outline {
                let edge = drawn(x, y)
                    && [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)]
                        .iter()
                        .any(|&(nx, ny)| !wide.contains(nx, ny) || !drawn(nx, ny));
                src = match (edge, tint) {
                    (false, _) => [0; 4],
                    (true, Some(t)) => [t[0], t[1], t[2], 255],
                    (true, None) => [src[0], src[1], src[2], 255],
                };
            }
            *a = color::pack(blend(Blend::Normal, color::unpack(*a), src, opacity));
        }
    }
    for (i, a) in acc.into_iter().enumerate() {
        out.set(
            area.x + (i as u32 % area.w) as i32,
            area.y + (i as u32 / area.w) as i32,
            a,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_fade_with_distance() {
        let o = Onion {
            before: 2,
            after: 1,
            opacity: 120,
            ..Onion::default()
        };
        assert_eq!(
            o.frames(5, 10),
            [
                (3, 60, Some(BEFORE)),
                (4, 120, Some(BEFORE)),
                (6, 120, Some(AFTER))
            ]
        );
        assert_eq!(o.frames(0, 1), []);
        assert_eq!(o.frames(1, 2), [(0, 120, Some(BEFORE))]);
        // Halving, and tints of one's own.
        let h = Onion {
            before: 3,
            after: 0,
            opacity: 200,
            decay: Decay::Halving,
            before_tint: [0, 255, 0],
            ..Onion::default()
        };
        assert_eq!(
            h.frames(5, 10),
            [
                (2, 50, Some([0, 255, 0])),
                (3, 100, Some([0, 255, 0])),
                (4, 200, Some([0, 255, 0]))
            ]
        );
    }

    #[test]
    fn skins_can_go_in_front() {
        let mut s = Sprite::new(1, 1, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let l = s.image_layers()[0];
        for (f, c) in [(0, [255, 255, 255, 255]), (1, [0, 0, 0, 255])] {
            s.begin("draw");
            let id = s.ensure_cel(l, f, Rect::new(0, 0, 1, 1)).unwrap();
            s.edit(id, Rect::new(0, 0, 1, 1))
                .unwrap()
                .fill(color::pack(c));
            s.commit();
        }
        let o = Onion {
            before: 1,
            after: 0,
            opacity: 128,
            tint: false,
            ..Onion::default()
        };
        let mut out = compose::canvas(&s);
        frame(&s, 1, out.rect(), &mut out, &o);
        assert_eq!(
            color::unpack(out.at(0, 0)),
            [0, 0, 0, 255],
            "behind: covered"
        );
        frame(&s, 1, out.rect(), &mut out, &Onion { front: true, ..o });
        let c = color::unpack(out.at(0, 0));
        assert!(
            (120..=136).contains(&c[0]),
            "in front: the white shows at half {c:?}"
        );
    }

    #[test]
    fn skins_can_show_one_layer() {
        let mut s = Sprite::new(2, 1, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let a = s.image_layers()[0];
        let b = s.add_layer("b", None, 1).unwrap();
        for (l, x) in [(a, 0), (b, 1)] {
            s.begin("draw");
            let id = s.ensure_cel(l, 0, Rect::new(x, 0, 1, 1)).unwrap();
            s.edit(id, Rect::new(0, 0, 1, 1))
                .unwrap()
                .fill(color::pack([255, 255, 255, 255]));
            s.commit();
        }
        let o = Onion {
            before: 1,
            after: 0,
            opacity: 255,
            layer: Some(b),
            ..Onion::default()
        };
        let mut out = compose::canvas(&s);
        frame(&s, 1, out.rect(), &mut out, &o);
        assert_eq!(
            color::unpack(out.at(0, 0))[3],
            0,
            "layer a is not in the skin"
        );
        assert_ne!(color::unpack(out.at(1, 0))[3], 0, "layer b is");
    }

    #[test]
    fn skins_can_stay_inside_the_tag() {
        let o = Onion {
            before: 2,
            after: 2,
            ..Onion::default()
        };
        let f: Vec<usize> = o.frames_within(4, (3, 5)).iter().map(|x| x.0).collect();
        assert_eq!(f, [3, 5], "2 and 6 are outside the tag");
        let all: Vec<usize> = o.frames(4, 10).iter().map(|x| x.0).collect();
        assert_eq!(all, [2, 3, 6, 5]);
    }

    #[test]
    fn outlines_show_only_the_edge_of_a_skin() {
        let mut s = Sprite::new(5, 5, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let l = s.image_layers()[0];
        s.begin("draw");
        let id = s.ensure_cel(l, 0, Rect::new(1, 1, 3, 3)).unwrap();
        s.edit(id, Rect::new(0, 0, 3, 3))
            .unwrap()
            .fill(color::pack([255, 255, 255, 255]));
        s.commit();
        let o = Onion {
            before: 1,
            after: 0,
            opacity: 255,
            outline: true,
            ..Onion::default()
        };
        let mut out = compose::canvas(&s);
        frame(&s, 1, out.rect(), &mut out, &o);
        let a = |x, y| color::unpack(out.at(x, y));
        assert_eq!(
            a(1, 1),
            [BEFORE[0], BEFORE[1], BEFORE[2], 255],
            "an edge, in the tint"
        );
        assert_eq!(a(2, 2)[3], 0, "the middle of the square is left out");
        assert_eq!(a(0, 0)[3], 0, "outside stays clear");
        // Drawn in small pieces, the edges are the same as all at once.
        let mut pieces = compose::canvas(&s);
        for y in 0..5 {
            frame(&s, 1, Rect::new(0, y, 5, 1), &mut pieces, &o);
        }
        assert_eq!(pieces, out);
    }

    #[test]
    fn skins_sit_under_the_current_frame() {
        let mut s = Sprite::new(2, 1, ColorMode::Rgba).unwrap();
        s.add_frame(1);
        let l = s.image_layers()[0];
        // Frame 0 is white on both pixels, frame 1 only draws the right pixel black.
        for (f, r, c) in [
            (0, Rect::new(0, 0, 2, 1), [255, 255, 255, 255]),
            (1, Rect::new(1, 0, 1, 1), [0, 0, 0, 255]),
        ] {
            s.begin("draw");
            let id = s.ensure_cel(l, f, r).unwrap();
            let img = s.edit(id, Rect::new(0, 0, r.w, 1)).unwrap();
            img.fill(color::pack(c));
            s.commit();
        }
        let mut out = compose::canvas(&s);
        let o = Onion {
            before: 1,
            after: 0,
            opacity: 128,
            ..Onion::default()
        };
        frame(&s, 1, out.rect(), &mut out, &o);
        // Left: only the tinted white of frame 0 at half opacity. Right: frame 1 covers it.
        assert_eq!(color::unpack(out.at(0, 0)), [255, 162, 162, 128]);
        assert_eq!(color::unpack(out.at(1, 0)), [0, 0, 0, 255]);
        let off = Onion {
            before: 0,
            after: 0,
            ..o
        };
        frame(&s, 1, out.rect(), &mut out, &off);
        assert_eq!(out, compose::frame_image(&s, 1));
    }
}
