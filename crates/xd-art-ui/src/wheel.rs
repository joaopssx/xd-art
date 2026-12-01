//! A color wheel: the angle is the hue, the distance from the middle the saturation
//! (or chroma), and the whole disc shows one lightness. What a place on the disc means
//! is a [`Map`]: Okhsl, where every place is a color sRGB can show, or CIE LCH, where
//! some are not; those are drawn dim, and the edge of sRGB is drawn as a light line.
//!
//! Drawing the disc means converting every pixel, so the picture for a lightness is
//! made once and kept: [`Textures`] holds the last few, keyed by size and lightness
//! rounded to a hundredth, and moving the point on the wheel only moves the marker.
//!
//! Positions are in a unit square, `(0, 0)` the top left corner, the wheel touching
//! all four sides. Hue 0 points right and grows counterclockwise, as on paper.

use std::f32::consts::TAU;
use std::sync::Arc;

use gpui::{
    App, Bounds, Corners, Hsla, Pixels, RenderImage, Window, canvas, div, prelude::*, px, relative,
};
use image::{Frame, RgbaImage};
use xd_art_core::ok::{self, Hsl};

/// The place of hue `h` (a turn) and saturation `s` in the unit square.
#[must_use]
pub fn spot(h: f32, s: f32) -> (f32, f32) {
    let s = s.clamp(0.0, 1.0);
    let a = h * TAU;
    (0.5 + 0.5 * s * a.cos(), 0.5 - 0.5 * s * a.sin())
}

/// The hue and saturation under `(x, y)` in the unit square; outside the disc the
/// saturation stays 1, so a drag past the edge follows the rim.
#[must_use]
pub fn at(x: f32, y: f32) -> (f32, f32) {
    let (dx, dy) = (2.0 * x - 1.0, 1.0 - 2.0 * y);
    let s = dx.hypot(dy).min(1.0);
    if s < 1e-6 {
        return (0.0, 0.0);
    }
    ((dy.atan2(dx) / TAU).rem_euclid(1.0), s)
}

/// What a place on the wheel means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Map {
    /// Okhsl: hue, saturation from gray to the edge of sRGB, lightness.
    #[default]
    Okhsl,
    /// CIE LCH: hue, chroma from 0 to [`MAX_CHROMA`], lightness from 0 to 100.
    Lch,
}

/// The chroma at the rim of an LCH wheel: room for the most saturated sRGB colors.
pub const MAX_CHROMA: f64 = 150.0;

impl Map {
    /// The color at hue `h` (a turn), radius `s` and lightness `l` (both `0..=1`), and
    /// whether sRGB can show it as it is.
    #[must_use]
    pub fn color(self, h: f32, s: f32, l: f32) -> ([u8; 3], bool) {
        match self {
            Self::Okhsl => (ok::bytes(ok::okhsl_to_srgb(Hsl { h, s, l })), true),
            Self::Lch => {
                let lab = xd_art_core::cielab::lab(xd_art_core::cielab::Lch {
                    l: f64::from(l) * 100.0,
                    c: f64::from(s) * MAX_CHROMA,
                    h: f64::from(h) * 360.0,
                });
                let (rgb, clipped) = xd_art_core::cielab::to_srgb(lab);
                (xd_art_core::cielab::bytes(rgb), !clipped)
            }
        }
    }
}

/// The disc at lightness `l`, `size` pixels across, as BGRA bytes row by row (the
/// order gpui's images take). Outside the disc is transparent, with the rim's pixels
/// partly covered so the edge is not jagged.
#[must_use]
pub fn texture(size: u32, l: f32) -> Vec<u8> {
    texture_for(Map::Okhsl, size, l)
}

/// [`texture`] for any map: places sRGB cannot show are drawn at a third of their
/// opacity, and the in-range pixels next to them are drawn light, as an outline.
#[must_use]
pub fn texture_for(map: Map, size: u32, l: f32) -> Vec<u8> {
    let n = size.max(1);
    let half = n as f32 / 2.0;
    let count = (n * n) as usize;
    let mut out = vec![0; count * 4];
    let mut inside = vec![true; count];
    for i in 0..count {
        let (x, y) = ((i as u32 % n) as f32 + 0.5, (i as u32 / n) as f32 + 0.5);
        let (dx, dy) = ((x - half) / half, (half - y) / half);
        let r = dx.hypot(dy);
        let cover = ((1.0 - r) * half + 0.5).clamp(0.0, 1.0);
        if cover <= 0.0 {
            continue;
        }
        let h = (dy.atan2(dx) / TAU).rem_euclid(1.0);
        let ([red, green, blue], fits) = map.color(h, r.min(1.0), l);
        inside[i] = fits;
        let alpha = cover * if fits { 1.0 } else { 0.33 };
        out[i * 4..i * 4 + 4].copy_from_slice(&[blue, green, red, (alpha * 255.0).round() as u8]);
    }
    if map != Map::Okhsl {
        let n = n as usize;
        for i in 0..count {
            let (x, y) = (i % n, i / n);
            let near_out = [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)]
                .iter()
                .any(|(dx, dy)| {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    nx >= 0
                        && ny >= 0
                        && (nx as usize) < n
                        && (ny as usize) < n
                        && !inside[ny as usize * n + nx as usize]
                });
            if inside[i] && near_out && out[i * 4 + 3] > 0 {
                out[i * 4..i * 4 + 3].copy_from_slice(&[230, 230, 230]);
            }
        }
    }
    out
}

/// `bgra` bytes, `size` pixels square, as an image gpui can paint.
#[must_use]
pub fn image(size: u32, bgra: Vec<u8>) -> Arc<RenderImage> {
    let buf = RgbaImage::from_raw(size, size, bgra).unwrap_or_else(|| RgbaImage::new(size, size));
    Arc::new(RenderImage::new(vec![Frame::new(buf)]))
}

/// The lightness a texture is kept under: hundredths.
#[must_use]
pub fn key(l: f32) -> u16 {
    (l.clamp(0.0, 1.0) * 100.0).round() as u16
}

/// The last few wheel pictures, newest last.
#[derive(Default)]
pub struct Textures {
    kept: Vec<((Map, u32, u16), Arc<RenderImage>)>,
}

impl Textures {
    /// How many pictures are kept; dragging the lightness bar back and forth over a
    /// short range then costs nothing.
    pub const KEEP: usize = 8;

    /// The picture `size` pixels across for lightness `l`, made if it is not kept, and
    /// the pictures dropped to make room (to be freed with `Window::drop_image`).
    pub fn get(&mut self, size: u32, l: f32) -> (Arc<RenderImage>, Vec<Arc<RenderImage>>) {
        self.get_for(Map::Okhsl, size, l)
    }

    /// [`Textures::get`] for any map.
    pub fn get_for(
        &mut self,
        map: Map,
        size: u32,
        l: f32,
    ) -> (Arc<RenderImage>, Vec<Arc<RenderImage>>) {
        let k = (map, size, key(l));
        if let Some(i) = self.kept.iter().position(|(at, _)| *at == k) {
            let hit = self.kept.remove(i);
            let img = hit.1.clone();
            self.kept.push(hit);
            return (img, Vec::new());
        }
        let img = image(size, texture_for(map, size, f32::from(k.2) / 100.0));
        self.kept.push((k, img.clone()));
        let extra = self.kept.len().saturating_sub(Self::KEEP);
        let old = self.kept.drain(..extra).map(|(_, i)| i).collect();
        (img, old)
    }

    /// How many pictures are kept now.
    #[must_use]
    pub fn len(&self) -> usize {
        self.kept.len()
    }

    /// Whether nothing is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kept.is_empty()
    }
}

/// The wheel `img` filling its square, with a ring of color `ring` at `mark` (unit
/// square coordinates); `retired` pictures are freed when it paints.
pub fn wheel(
    img: Arc<RenderImage>,
    retired: Vec<Arc<RenderImage>>,
    mark: (f32, f32),
    ring: Hsla,
) -> gpui::Div {
    div()
        .relative()
        .child(
            canvas(
                |_, _, _| {},
                move |b: Bounds<Pixels>, (), window: &mut Window, _: &mut App| {
                    for old in retired {
                        window.drop_image(old).ok();
                    }
                    window
                        .paint_image(b, Corners::default(), img, 0, false)
                        .ok();
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(relative(mark.0))
                .top(relative(mark.1))
                .ml(px(-6.0))
                .mt(px(-6.0))
                .size(px(12.0))
                .rounded_full()
                .border_2()
                .border_color(ring),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spots_and_positions_agree() {
        for (h, s) in [(0.0, 1.0), (0.25, 0.5), (0.6, 0.9), (0.99, 0.1)] {
            let (x, y) = spot(h, s);
            let (h2, s2) = at(x, y);
            assert!((h2 - h).abs() < 1e-4 && (s2 - s).abs() < 1e-4, "{h} {s}");
        }
        assert_eq!(spot(0.0, 1.0), (1.0, 0.5), "hue 0 points right");
        let (x, y) = spot(0.25, 1.0);
        assert!(
            (x - 0.5).abs() < 1e-6 && y.abs() < 1e-6,
            "a quarter turn points up"
        );
        assert_eq!(at(0.5, 0.5), (0.0, 0.0));
        assert_eq!(at(3.0, 0.5).1, 1.0, "past the rim stays on it");
    }

    #[test]
    fn the_texture_shows_the_okhsl_colors_inside_the_disc() {
        let n = 41;
        let t = texture(n, 0.6);
        let px = |x: u32, y: u32| {
            let i = ((y * n + x) * 4) as usize;
            [t[i + 2], t[i + 1], t[i], t[i + 3]]
        };
        assert_eq!(px(0, 0)[3], 0, "a corner is outside");
        let gray = ok::bytes(ok::okhsl_to_srgb(Hsl {
            h: 0.0,
            s: 0.0,
            l: 0.6,
        }));
        assert_eq!(
            px(20, 20),
            [gray[0], gray[1], gray[2], 255],
            "the middle is gray"
        );
        let (h, s) = at(36.5 / 41.0, 20.5 / 41.0);
        let c = ok::bytes(ok::okhsl_to_srgb(Hsl { h, s, l: 0.6 }));
        assert_eq!(px(36, 20), [c[0], c[1], c[2], 255]);
    }

    #[test]
    fn an_lch_wheel_dims_what_srgb_cannot_show_and_outlines_the_edge() {
        let n = 61;
        let t = texture_for(Map::Lch, n, 0.5);
        let px = |x: u32, y: u32| {
            let i = ((y * n + x) * 4) as usize;
            [t[i + 2], t[i + 1], t[i], t[i + 3]]
        };
        assert_eq!(px(30, 30)[3], 255, "gray in the middle fits");
        // At chroma 150 almost nothing fits: the rim is dim.
        assert!(px(59, 30)[3] < 100, "{:?}", px(59, 30));
        let light = (0..n * n).filter(|&i| {
            let i = (i * 4) as usize;
            t[i..i + 3] == [230, 230, 230] && t[i + 3] == 255
        });
        assert!(light.count() > 20, "an outline");
        assert_eq!(Map::Lch.color(0.0, 0.0, 1.0), ([255; 3], true));
        assert!(!Map::Lch.color(0.4, 1.0, 0.5).1);
        assert_eq!(texture_for(Map::Okhsl, 9, 0.3), texture(9, 0.3));
    }

    #[test]
    fn textures_are_kept_and_old_ones_handed_back() {
        let mut t = Textures::default();
        let (a, old) = t.get(8, 0.5);
        assert!(old.is_empty());
        let (b, _) = t.get(8, 0.504);
        assert!(Arc::ptr_eq(&a, &b), "the same hundredth reuses the picture");
        let mut dropped = 0;
        for i in 0..Textures::KEEP {
            dropped += t.get(8, i as f32 / 100.0).1.len();
        }
        assert_eq!(t.len(), Textures::KEEP);
        assert_eq!(dropped, 1, "the oldest made room");
    }
}
