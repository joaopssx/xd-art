//! The eyedropper: which pixels it reads, how many, and what it takes from them.
//!
//! A pick reads a square of 1, 3 or 5 pixels centred on the pointer, from the active
//! layer, from everything seen, or from everything seen but the active layer, and
//! averages it. The average weighs each pixel's color by its alpha, so transparent
//! pixels do not pull the color toward black. In an indexed sprite an average of more
//! than one pixel is a color the palette may not have, so it becomes the closest
//! palette color.
//!
//! ```
//! use xd_art_paint::pick::{Channel, take};
//!
//! let current = [10, 20, 30, 255];
//! let picked = [200, 100, 0, 64];
//! assert_eq!(take(Channel::Both, picked, current), picked);
//! assert_eq!(take(Channel::Color, picked, current), [200, 100, 0, 255]);
//! assert_eq!(take(Channel::Alpha, picked, current), [10, 20, 30, 64]);
//! ```

use xd_art_doc::color::{ColorMode, Rgba};
use xd_art_doc::image::Rect;
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::compose;

/// Which pixels a pick reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Source {
    /// The active layer alone, as stored.
    Layer,
    /// Every shown layer together, as seen.
    #[default]
    Seen,
    /// Every shown layer together except the active one.
    Others,
}

impl Source {
    /// Every source, in menu order.
    pub const ALL: [Self; 3] = [Self::Layer, Self::Seen, Self::Others];
}

/// What a pick changes in the color it goes to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Channel {
    /// Red, green and blue; the current alpha stays.
    Color,
    /// Only the alpha; the current color stays.
    Alpha,
    /// All four.
    #[default]
    Both,
}

impl Channel {
    /// Every channel, in menu order.
    pub const ALL: [Self; 3] = [Self::Color, Self::Alpha, Self::Both];
}

/// The sides of the square a pick may average.
pub const SIZES: [u8; 3] = [1, 3, 5];

/// What `current` becomes when `picked` is taken with `channel`.
#[must_use]
pub fn take(channel: Channel, picked: Rgba, current: Rgba) -> Rgba {
    match channel {
        Channel::Color => [picked[0], picked[1], picked[2], current[3]],
        Channel::Alpha => [current[0], current[1], current[2], picked[3]],
        Channel::Both => picked,
    }
}

/// The average of `pixels`, each color weighed by its alpha. Transparent black when
/// there are none or all are fully transparent.
#[must_use]
pub fn average(pixels: impl IntoIterator<Item = Rgba>) -> Rgba {
    let (mut n, mut a, mut rgb) = (0u64, 0u64, [0u64; 3]);
    for p in pixels {
        n += 1;
        let w = u64::from(p[3]);
        a += w;
        for (sum, c) in rgb.iter_mut().zip(p) {
            *sum += u64::from(c) * w;
        }
    }
    if a == 0 {
        return [0; 4];
    }
    let div = |sum: u64, by: u64| ((sum + by / 2) / by) as u8;
    [div(rgb[0], a), div(rgb[1], a), div(rgb[2], a), div(a, n)]
}

/// The color picked at `(x, y)` of `frame`: the average of the `size` by `size`
/// square around it (1, 3 or 5; other sizes count as the nearest smaller one), from
/// `source`, with `layer` the active layer. Pixels of the square outside the sprite are
/// not counted. `None` when the point is outside the sprite, or `source` needs an
/// active layer and there is none.
#[must_use]
pub fn sample(
    s: &Sprite,
    layer: Option<LayerId>,
    frame: usize,
    (x, y): (i32, i32),
    source: Source,
    size: u8,
) -> Option<Rgba> {
    let (w, h) = s.size();
    if !Rect::new(0, 0, w, h).contains(x, y) {
        return None;
    }
    let side = SIZES
        .iter()
        .rev()
        .copied()
        .find(|&n| n <= size)
        .unwrap_or(1);
    let r = i32::from(side / 2);
    let square = Rect::new(x - r, y - r, u32::from(side), u32::from(side));
    let colors: Vec<Rgba> = match source {
        Source::Layer => {
            let l = layer?;
            let at = square.intersect(Rect::new(0, 0, w, h));
            let (cel, img) = (s.cel(l, frame), s.cel_image(l, frame));
            (at.y..at.bottom())
                .flat_map(|py| (at.x..at.right()).map(move |px| (px, py)))
                .map(|(px, py)| {
                    cel.zip(img)
                        .and_then(|(c, i)| i.get(px - c.x, py - c.y))
                        .map_or([0; 4], |v| s.rgba(v))
                })
                .collect()
        }
        Source::Seen | Source::Others => {
            let skip = if source == Source::Others {
                Some(layer?)
            } else {
                None
            };
            let img = compose::area(s, frame, square, skip);
            img.pixels().map(xd_art_doc::color::unpack).collect()
        }
    };
    let c = average(colors);
    if side > 1 && s.mode() == ColorMode::Indexed && c[3] > 0 {
        let i = s.palette().nearest([c[0], c[1], c[2]])?;
        return Some(s.palette().get(usize::from(i)));
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::palette::Palette;

    /// Paints `l` in frame 0 over the whole sprite from `f`.
    fn paint(s: &mut Sprite, l: LayerId, f: impl Fn(i32, i32) -> Rgba) {
        let (w, h) = s.size();
        let all = Rect::new(0, 0, w, h);
        s.begin("paint");
        let id = s.ensure_cel(l, 0, all).unwrap();
        let values: Vec<(i32, i32, u32)> = (0..h as i32)
            .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
            .map(|(x, y)| (x, y, s.value(f(x, y))))
            .collect();
        let img = s.edit(id, all).unwrap();
        for (x, y, v) in values {
            img.set(x, y, v);
        }
        s.commit();
    }

    /// A gray ramp left to right below, and a red pixel above at (2, 2).
    fn two_layers() -> (Sprite, LayerId, LayerId) {
        let mut s = Sprite::new(5, 5, ColorMode::Rgba).unwrap();
        let bottom = s.image_layers()[0];
        paint(&mut s, bottom, |x, _| {
            [(x * 50) as u8, (x * 50) as u8, (x * 50) as u8, 255]
        });
        let top = s.add_layer("top", None, 1).unwrap();
        paint(&mut s, top, |x, y| {
            if (x, y) == (2, 2) {
                [255, 0, 0, 255]
            } else {
                [0; 4]
            }
        });
        (s, bottom, top)
    }

    #[test]
    fn area_average_of_a_known_region() {
        let (s, bottom, top) = two_layers();
        // Grays 50, 100 and 150 in each row around x = 2.
        assert_eq!(
            sample(&s, Some(bottom), 0, (2, 2), Source::Layer, 3),
            Some([100, 100, 100, 255])
        );
        // The red pixel is one of nine; the other eight average 100.
        assert_eq!(
            sample(&s, Some(top), 0, (2, 2), Source::Seen, 3),
            Some([117, 89, 89, 255])
        );
        assert_eq!(
            sample(&s, Some(top), 0, (2, 2), Source::Others, 3),
            Some([100, 100, 100, 255])
        );
        // On the layer alone the transparent pixels weigh nothing.
        assert_eq!(
            sample(&s, Some(top), 0, (2, 2), Source::Layer, 5),
            Some([255, 0, 0, 10])
        );
        // At a corner only the pixels inside count: grays 0 and 50, two rows.
        assert_eq!(
            sample(&s, Some(bottom), 0, (0, 0), Source::Layer, 3),
            Some([25, 25, 25, 255])
        );
        assert_eq!(
            sample(&s, Some(top), 0, (2, 2), Source::Seen, 1),
            Some([255, 0, 0, 255])
        );
        assert_eq!(sample(&s, Some(top), 0, (5, 0), Source::Seen, 1), None);
        assert_eq!(sample(&s, None, 0, (1, 1), Source::Others, 1), None);
    }

    #[test]
    fn an_indexed_average_is_a_palette_color() {
        let mut s = Sprite::new(3, 1, ColorMode::Indexed).unwrap();
        s.set_palette(Palette::new([
            [0, 0, 0, 255],
            [90, 90, 90, 255],
            [255, 255, 255, 255],
        ]))
        .unwrap();
        let l = s.image_layers()[0];
        paint(&mut s, l, |x, _| {
            if x == 1 {
                [0, 0, 0, 255]
            } else {
                [255, 255, 255, 255]
            }
        });
        let one = sample(&s, Some(l), 0, (1, 0), Source::Seen, 1).unwrap();
        assert_eq!(one, [0, 0, 0, 255]);
        // The plain average is 170 gray, which the palette does not have; its closest
        // color there is the 90 gray.
        let three = sample(&s, Some(l), 0, (1, 0), Source::Seen, 3).unwrap();
        assert_eq!(three, [90, 90, 90, 255]);
    }

    #[test]
    fn averages_weigh_alpha() {
        assert_eq!(average([]), [0; 4]);
        assert_eq!(average([[255, 0, 0, 0], [0, 0, 255, 0]]), [0; 4]);
        assert_eq!(average([[200, 0, 0, 255], [0, 0, 0, 0]]), [200, 0, 0, 128]);
        assert_eq!(
            average([[200, 0, 0, 255], [0, 200, 0, 85]]),
            [150, 50, 0, 170]
        );
    }
}
