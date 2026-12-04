//! Outlines whose color changes with the distance to the shape, taken from a gradient.
//!
//! The shape is every pixel that is not clear. An outside outline colors the clear
//! pixels up to `width` from the shape, an inside one the shape's pixels up to `width`
//! from its edge (the canvas border counts as clear), and a centered one half of each.
//! The ring nearest the edge takes the gradient's start and the farthest its end.
//!
//! The distance sets the corners: Manhattan steps only across and down (the
//! 4-neighbourhood, diamond corners), Chebyshev counts diagonal steps as one (the
//! 8-neighbourhood, square corners), and Euclidean measures straight (round corners).

use xd_art_core::gradient::Gradient;
use xd_art_doc::color::{ColorMode, pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::{Kind, LayerId};
use xd_art_doc::sprite::Sprite;

use crate::Result;

/// How distance is measured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Metric {
    /// Across plus down: the 4-neighbourhood.
    Manhattan,
    /// The larger of across and down: the 8-neighbourhood.
    #[default]
    Chebyshev,
    /// Straight, rounded up to whole rings.
    Euclidean,
}

impl Metric {
    /// The ring `(dx, dy)` falls in, 1 for a neighbour.
    #[must_use]
    pub fn ring(self, dx: i32, dy: i32) -> u32 {
        let (x, y) = (dx.unsigned_abs(), dy.unsigned_abs());
        match self {
            Self::Manhattan => x + y,
            Self::Chebyshev => x.max(y),
            Self::Euclidean => (f64::from(x * x + y * y).sqrt() - 1e-9).ceil() as u32,
        }
    }
}

/// Where the outline goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Place {
    /// Around the shape.
    #[default]
    Outside,
    /// Inside its edge.
    Inside,
    /// Half each way.
    Centered,
}

/// An outline's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Outline {
    /// Rings, 1 to 64.
    pub width: u32,
    /// How distance is measured.
    pub metric: Metric,
    /// Where it goes.
    pub place: Place,
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            width: 2,
            metric: Metric::Chebyshev,
            place: Place::Outside,
        }
    }
}

/// The ring of each pixel of `img` (RGBA): the distance from a clear pixel to the
/// nearest shape pixel (`outside`) or from a shape pixel to the nearest clear one,
/// `None` when farther than `reach` or on the wrong side.
fn rings(img: &Image, metric: Metric, outside: bool, reach: u32) -> Vec<Option<u32>> {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let solid = |x: i32, y: i32| {
        x >= 0 && y >= 0 && x < w && y < h && unpack(img.at(x as u32, y as u32))[3] > 0
    };
    let r = reach as i32;
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            if solid(x, y) == outside {
                return None;
            }
            let mut best: Option<u32> = None;
            for dy in -r..=r {
                for dx in -r..=r {
                    if (dx, dy) == (0, 0) || solid(x + dx, y + dy) != outside {
                        continue;
                    }
                    let d = metric.ring(dx, dy);
                    if d <= reach && best.is_none_or(|b| d < b) {
                        best = Some(d);
                    }
                }
            }
            best
        })
        .collect()
}

/// Only the outline of `img` (RGBA), clear elsewhere, colored by `g` from the ring
/// nearest the edge to the farthest.
///
/// # Errors
///
/// The size is refused.
pub fn outline(img: &Image, o: &Outline, g: &Gradient) -> Result<Image> {
    let width = o.width.clamp(1, 64);
    let (out_w, in_w) = match o.place {
        Place::Outside => (width, 0),
        Place::Inside => (0, width),
        Place::Centered => (width.div_ceil(2), width / 2),
    };
    let mut out = Image::new(img.width(), img.height(), ColorMode::Rgba)?;
    let pos = |k: u32| {
        if width <= 1 {
            0.0
        } else {
            k as f32 / (width - 1) as f32
        }
    };
    // Rings counted from the edge: the inside ones first, then the outside ones.
    let mut put = |rings: Vec<Option<u32>>, from_edge: &dyn Fn(u32) -> u32| {
        for (i, r) in rings.into_iter().enumerate() {
            if let Some(r) = r {
                let (x, y) = (i as u32 % img.width(), i as u32 / img.width());
                out.set(x as i32, y as i32, pack(g.at(pos(from_edge(r)))));
            }
        }
    };
    if out_w > 0 {
        put(rings(img, o.metric, true, out_w), &|r| in_w + r - 1);
    }
    if in_w > 0 {
        put(rings(img, o.metric, false, in_w), &|r| in_w - r);
    }
    Ok(out)
}

/// Draws the outline of `layer` in `frames`: onto a new layer called "outline" above it
/// (`bake` false), or into the layer itself, as one undo step. Returns the layer drawn.
///
/// # Errors
///
/// The layer cannot be drawn on or a frame is past the end; nothing changes then.
pub fn outline_in(
    s: &mut Sprite,
    layer: LayerId,
    frames: &[usize],
    o: &Outline,
    g: &Gradient,
    bake: bool,
) -> Result<LayerId> {
    crate::stroke::drawable(s, layer)?;
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let (w, h) = s.size();
    let rings: Vec<(usize, Image)> = frames
        .iter()
        .map(|&f| Ok((f, outline(&crate::filter::cel_canvas(s, layer, f), o, g)?)))
        .collect::<Result<_>>()?;
    s.begin("gradient outline");
    let r = (|| {
        let to = if bake {
            layer
        } else {
            let parent = s.layer(layer).and_then(|l| l.parent);
            let at = s
                .children(parent)
                .iter()
                .position(|&c| c == layer)
                .map_or(0, |i| i + 1);
            let l = s.add_layer("outline", parent, at)?;
            debug_assert!(s.layer(l).is_some_and(|x| x.kind == Kind::Image));
            l
        };
        for (f, ring) in &rings {
            let pixels: Vec<(i32, i32, u32)> = (0..h as i32)
                .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
                .filter(|&(x, y)| s.selection().is_none_or(|m| m.contains(x, y)))
                .filter_map(|(x, y)| {
                    let c = unpack(ring.at(x as u32, y as u32));
                    (c[3] > 0).then(|| (x, y, s.value(c)))
                })
                .collect();
            if pixels.is_empty() {
                continue;
            }
            let id = s.ensure_cel(to, *f, Rect::new(0, 0, w, h))?;
            if let Some(at) = s.cel(to, *f).copied()
                && let Some(img) = s.edit(id, Rect::new(-at.x, -at.y, w, h))
            {
                for &(x, y, v) in &pixels {
                    img.set(x - at.x, y - at.y, v);
                }
            }
        }
        Ok(to)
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

    fn grad() -> Gradient {
        Gradient::new(vec![
            Key::new(0.0, [255, 0, 0, 255]),
            Key::new(1.0, [0, 0, 255, 255]),
        ])
    }

    fn dot(size: u32) -> Image {
        let mut img = Image::new(size, size, ColorMode::Rgba).unwrap();
        let c = (size / 2) as i32;
        img.set(c, c, pack([9, 9, 9, 255]));
        img
    }

    #[test]
    fn a_dot_makes_a_symmetric_ring_of_the_width() {
        for metric in [Metric::Manhattan, Metric::Chebyshev, Metric::Euclidean] {
            let o = Outline {
                width: 3,
                metric,
                place: Place::Outside,
            };
            let img = outline(&dot(11), &o, &grad()).unwrap();
            let at = |x: i32, y: i32| unpack(img.at((5 + x) as u32, (5 + y) as u32));
            assert_eq!(at(0, 0)[3], 0, "the dot itself is not outlined outside");
            assert_eq!(at(1, 0), [255, 0, 0, 255], "the nearest ring is the start");
            assert_eq!(at(3, 0), [0, 0, 255, 255], "the farthest is the end");
            assert_eq!(at(4, 0)[3], 0, "nothing past the width");
            for (x, y) in [(1, 2), (2, 1), (3, 1), (1, 3)] {
                for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] {
                    assert_eq!(at(x * sx, y * sy), at(y, x), "{metric:?} symmetric");
                }
            }
        }
        let square = outline(
            &dot(5),
            &Outline {
                width: 1,
                ..Outline::default()
            },
            &grad(),
        )
        .unwrap();
        assert_eq!(square.pixels().filter(|&v| unpack(v)[3] > 0).count(), 8);
        let diamond = Outline {
            width: 1,
            metric: Metric::Manhattan,
            place: Place::Outside,
        };
        let d = outline(&dot(5), &diamond, &grad()).unwrap();
        assert_eq!(d.pixels().filter(|&v| unpack(v)[3] > 0).count(), 4);
    }

    #[test]
    fn empty_pictures_and_inside_outlines() {
        let empty = Image::new(6, 6, ColorMode::Rgba).unwrap();
        let o = Outline {
            width: 3,
            ..Outline::default()
        };
        assert!(
            outline(&empty, &o, &grad())
                .unwrap()
                .pixels()
                .all(|v| unpack(v)[3] == 0)
        );
        let mut full = Image::new(5, 5, ColorMode::Rgba).unwrap();
        for y in 0..5 {
            for x in 0..5 {
                full.set(x, y, pack([1, 1, 1, 255]));
            }
        }
        let inside = outline(
            &full,
            &Outline {
                width: 1,
                place: Place::Inside,
                ..o
            },
            &grad(),
        )
        .unwrap();
        assert_eq!(
            inside.pixels().filter(|&v| unpack(v)[3] > 0).count(),
            16,
            "the border ring"
        );
    }

    #[test]
    fn a_new_layer_in_one_step() {
        let mut s = Sprite::new(9, 9, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("dot");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 9, 9)).unwrap();
        s.edit(id, Rect::new(0, 0, 9, 9))
            .unwrap()
            .set(4, 4, pack([5, 5, 5, 255]));
        s.commit();
        let out = outline_in(&mut s, l, &[0], &Outline::default(), &grad(), false).unwrap();
        assert_ne!(out, l);
        s.undo();
        assert_eq!(s.image_layers().len(), 1);
    }
}
