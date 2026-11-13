//! Onion skin: neighbouring frames shown faintly under the current one.
//!
//! Frames before the current one are tinted red, frames after it blue, so it is clear
//! which way the motion goes. The nearest neighbour is the most visible; each step
//! further away fades by the same amount. Everything happens inside the area being
//! recomposited, so the cost is the dirty area times the number of frames shown.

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

/// Onion skin settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Onion {
    /// How many frames before the current one to show.
    pub before: u8,
    /// How many frames after it.
    pub after: u8,
    /// Opacity of the nearest neighbour.
    pub opacity: u8,
    /// Whether to tint them red and blue, or show their own colors.
    pub tint: bool,
}

impl Default for Onion {
    fn default() -> Self {
        Self {
            before: 1,
            after: 1,
            opacity: 100,
            tint: true,
        }
    }
}

impl Onion {
    /// The frames to show under `current`, farthest first, each with its opacity and
    /// tint. Frames outside the animation are skipped, not wrapped around.
    #[must_use]
    pub fn frames(&self, current: usize, count: usize) -> Vec<(usize, u8, Option<[u8; 3]>)> {
        let mut out = Vec::new();
        let fade = |d: u8, n: u8| -> u8 {
            (u32::from(self.opacity) * u32::from(n + 1 - d) / u32::from(n)) as u8
        };
        for d in (1..=self.before).rev() {
            if let Some(f) = current.checked_sub(usize::from(d)) {
                out.push((f, fade(d, self.before), self.tint.then_some(BEFORE)));
            }
        }
        for d in (1..=self.after).rev() {
            let f = current + usize::from(d);
            if f < count {
                out.push((f, fade(d, self.after), self.tint.then_some(AFTER)));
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
    let skins = onion.frames(frame, s.frame_count());
    if skins.is_empty() {
        compose::frame(s, frame, area, out);
        return;
    }
    let Ok(mut tmp) = Image::new(out.width(), out.height(), ColorMode::Rgba) else {
        return;
    };
    let mut acc = vec![0u32; area.w as usize * area.h as usize];
    for (f, opacity, tint) in skins.into_iter().chain([(frame, 255, None)]) {
        compose::frame(s, f, area, &mut tmp);
        for (i, a) in acc.iter_mut().enumerate() {
            let (x, y) = (
                area.x + (i as u32 % area.w) as i32,
                area.y + (i as u32 / area.w) as i32,
            );
            let src = tinted(color::unpack(tmp.at(x as u32, y as u32)), tint);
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
            tint: true,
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
            tint: true,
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
