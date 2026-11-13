//! Gradients, linear or radial, in a fixed number of bands with ordered dithering
//! between them.
//!
//! Pixel art gradients are made of a few flat bands. The position along the gradient is
//! cut into `steps` bands; between two bands, the engine's ordered dither matrix decides
//! pixel by pixel which of the two shows, so the transition is a pattern instead of a
//! hard edge. Without dithering each pixel takes the nearest band.
//!
//! The colors are either two end colors, mixed in RGBA for the bands in between (and
//! brought back to the closest palette color in indexed sprites), or a ramp of palette
//! colors used as they are, one band each.

use xd_art_core::dither::threshold_map;
use xd_art_core::settings::DitherMode;
use xd_art_doc::color::Rgba;
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::stroke::{Options, Stroke};

/// The shape of a gradient.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// Bands across the line from start to end.
    #[default]
    Linear,
    /// Rings around the start, reaching the end at the outside.
    Radial,
}

/// A gradient.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gradient {
    /// Linear or radial.
    pub shape: Shape,
    /// Where the first color is.
    pub start: (i32, i32),
    /// Where the last color is.
    pub end: (i32, i32),
    /// Pixel values: two ends to mix between, or a palette ramp to use as it is.
    pub colors: Vec<u32>,
    /// Number of bands, at least 2. With a ramp, its length makes every color one band.
    pub steps: u32,
    /// An ordered mode for the transitions, or `None` for hard band edges.
    pub dither: DitherMode,
}

impl Gradient {
    /// Where `(x, y)` is along the gradient, 0 at the start, 1 at the end and beyond.
    fn position(&self, x: i32, y: i32) -> f64 {
        let (sx, sy) = (f64::from(self.start.0) + 0.5, f64::from(self.start.1) + 0.5);
        let (dx, dy) = (
            f64::from(self.end.0 - self.start.0),
            f64::from(self.end.1 - self.start.1),
        );
        let (px, py) = (f64::from(x) + 0.5 - sx, f64::from(y) + 0.5 - sy);
        let len2 = dx * dx + dy * dy;
        if len2 == 0.0 {
            return 0.0;
        }
        let t = match self.shape {
            Shape::Linear => (px * dx + py * dy) / len2,
            Shape::Radial => (px * px + py * py).sqrt() / len2.sqrt(),
        };
        t.clamp(0.0, 1.0)
    }

    /// The band of `(x, y)`, dither included.
    fn band(&self, x: i32, y: i32) -> u32 {
        let steps = self.steps.max(2);
        let p = self.position(x, y) * f64::from(steps - 1);
        let low = p.floor();
        let frac = p - low;
        let up = match threshold_map(self.dither) {
            Some((n, values)) => {
                // Matrix values are k / n^2; centering them on their cell keeps a band
                // edge at 0 and 1 free of stray pixels from the next band.
                let half = 0.5 / values.len() as f64;
                let n = n as i32;
                f64::from(values[(y.rem_euclid(n) * n + x.rem_euclid(n)) as usize]) + half < frac
            }
            None => frac >= 0.5,
        };
        (low as u32 + u32::from(up)).min(steps - 1)
    }

    /// The pixel value at `(x, y)`.
    #[must_use]
    pub fn value(&self, s: &Sprite, x: i32, y: i32) -> u32 {
        let band = self.band(x, y);
        let steps = self.steps.max(2);
        match self.colors.len() {
            0 => s.clear(),
            1 => self.colors[0],
            n if n as u32 == steps => self.colors[band as usize],
            n => {
                // Mix between the two colors around this band's place on the list.
                let u = f64::from(band) / f64::from(steps - 1) * (n - 1) as f64;
                let i = (u.floor() as usize).min(n - 2);
                let f = u - i as f64;
                let (a, b) = (s.rgba(self.colors[i]), s.rgba(self.colors[i + 1]));
                s.value(mix(a, b, f))
            }
        }
    }
}

fn mix(a: Rgba, b: Rgba, f: f64) -> Rgba {
    let mut out = [0; 4];
    for i in 0..4 {
        out[i] = (f64::from(a[i]) * (1.0 - f) + f64::from(b[i]) * f).round() as u8;
    }
    out
}

/// Draws `g` on `layer` in `frame` over the selection, or the whole canvas without one,
/// as one undo step. Returns the area changed.
///
/// # Errors
///
/// The layer cannot be drawn on, or there is no such frame.
pub fn draw(
    s: &mut Sprite,
    layer: LayerId,
    frame: usize,
    g: &Gradient,
    opts: &Options,
) -> Result<Rect> {
    let (w, h) = s.size();
    let area = s
        .selection()
        .and_then(xd_art_doc::selection::Mask::bounds)
        .unwrap_or(Rect::new(0, 0, w, h));
    let px: Vec<(i32, i32)> = (area.y..area.bottom())
        .flat_map(|y| (area.x..area.right()).map(move |x| (x, y)))
        .collect();
    let values: std::collections::HashMap<(i32, i32), u32> = px
        .iter()
        .map(|&(x, y)| ((x, y), g.value(s, x, y)))
        .collect();
    let mut st = Stroke::begin(s, layer, frame, opts, "gradient")?;
    st.pixels_with(s, &px, &|x, y| values.get(&(x, y)).copied().unwrap_or(0));
    Ok(st.end(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stroke::tests::{blank, text};
    use xd_art_doc::color::{ColorMode, pack};
    use xd_art_doc::palette::Palette;

    fn ramp() -> Gradient {
        Gradient {
            shape: Shape::Linear,
            start: (0, 0),
            end: (7, 0),
            colors: vec![1, 2, 3, 4],
            steps: 4,
            dither: DitherMode::None,
        }
    }

    #[test]
    fn ramps_make_flat_bands() {
        let (mut s, l) = blank(8, 1);
        draw(&mut s, l, 0, &ramp(), &Options::default()).unwrap();
        assert_eq!(text(&s, l), ["11223344"]);
    }

    #[test]
    fn dithered_transitions_mix_neighbouring_bands() {
        let (mut s, l) = blank(16, 2);
        let g = Gradient {
            end: (15, 0),
            colors: vec![1, 2],
            steps: 2,
            dither: DitherMode::Bayer2,
            ..ramp()
        };
        draw(&mut s, l, 0, &g, &Options::default()).unwrap();
        let rows = text(&s, l);
        let column = |x: usize| [rows[0].as_bytes()[x], rows[1].as_bytes()[x]];
        assert_eq!(column(0), *b"11", "{rows:?}");
        assert_eq!(column(15), *b"22", "{rows:?}");
        let mixed = (4..12).filter(|&x| column(x).contains(&b'1') && column(x).contains(&b'2'));
        assert!(mixed.count() >= 4, "the middle is a pattern: {rows:?}");
    }

    #[test]
    fn two_rgba_ends_mix() {
        let s = Sprite::new(5, 1, ColorMode::Rgba).unwrap();
        let g = Gradient {
            end: (4, 0),
            colors: vec![pack([0, 0, 0, 255]), pack([200, 100, 0, 255])],
            steps: 3,
            ..ramp()
        };
        let row: Vec<u32> = (0..5).map(|x| g.value(&s, x, 0)).collect();
        assert_eq!(row[0], pack([0, 0, 0, 255]));
        assert_eq!(row[2], pack([100, 50, 0, 255]));
        assert_eq!(row[4], pack([200, 100, 0, 255]));
    }

    #[test]
    fn radial_rings() {
        let mut s = Sprite::new(5, 5, ColorMode::Indexed).unwrap();
        s.set_palette(Palette::new([[0; 4], [1, 1, 1, 255], [2, 2, 2, 255]]))
            .unwrap();
        let g = Gradient {
            shape: Shape::Radial,
            start: (2, 2),
            end: (4, 2),
            colors: vec![1, 2],
            steps: 2,
            dither: DitherMode::None,
        };
        assert_eq!(g.value(&s, 2, 2), 1);
        assert_eq!(g.value(&s, 0, 0), 2);
    }
}
