//! Normal maps from height: a picture read as a height field, and for every pixel the
//! direction its surface faces, written as a color.
//!
//! The slope across and down comes from the Sobel operators, worked out here as the
//! outer product of a smoothing row `[1, 2, 1]` and a difference row `[-1, 0, 1]`,
//! divided by 8 so a height that rises by one per pixel gives a slope of exactly 1.
//! The surface's normal is then `(-strength * dx, strength * dy, 1)` made unit length:
//! x to the right and y up, as most engines read tangent space normal maps (flip y for
//! the ones that want y down). It is written as a color with `(n + 1) / 2` per channel,
//! so a flat surface is `(128, 128, 255)`, the pale blue of normal maps.

use xd_art_doc::color::{ColorMode, pack, unpack};
use xd_art_doc::image::{Image, Rect};
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

use crate::Result;
use crate::filter::cel_canvas;
use crate::stroke::drawable;

/// What lies past the edge of the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Edges {
    /// The nearest edge pixel.
    #[default]
    Clamp,
    /// The picture again from the other side, for tiles.
    Wrap,
    /// The pixels just inside, mirrored.
    Mirror,
}

/// Which channel is the height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Height {
    /// The lightness (Rec. 709 luma of the color).
    #[default]
    Luma,
    /// The red channel.
    Red,
    /// The alpha channel.
    Alpha,
}

/// How a normal map is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Normals {
    /// How much the slope counts, 0 (flat) to 16.
    pub strength: f64,
    /// Green points down instead of up.
    pub flip_y: bool,
    /// What lies past the edge.
    pub edges: Edges,
    /// Which channel is the height.
    pub height: Height,
    /// The heights are smoothed by a box this many pixels on each side (0 to 4)
    /// before the slope is taken, which softens the steps of pixel art.
    pub smooth: u8,
}

impl Default for Normals {
    fn default() -> Self {
        Self {
            strength: 2.0,
            flip_y: false,
            edges: Edges::Clamp,
            height: Height::Luma,
            smooth: 0,
        }
    }
}

/// The Sobel operator for the slope across (`across`) or down, `[row][column]`.
#[must_use]
pub fn sobel(across: bool) -> [[f64; 3]; 3] {
    let smooth = [1.0, 2.0, 1.0];
    let diff = [-1.0, 0.0, 1.0];
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            if across {
                smooth[r] * diff[c]
            } else {
                diff[r] * smooth[c]
            }
        })
    })
}

/// Where coordinate `v` past `0..n` reads from.
fn edge(e: Edges, v: i64, n: i64) -> i64 {
    if (0..n).contains(&v) {
        return v;
    }
    match e {
        Edges::Clamp => v.clamp(0, n - 1),
        Edges::Wrap => v.rem_euclid(n),
        Edges::Mirror => {
            if n == 1 {
                return 0;
            }
            let period = 2 * (n - 1);
            let m = v.rem_euclid(period);
            if m < n { m } else { period - m }
        }
    }
}

/// The heights of `img` (RGBA), `0..=1`, row by row.
fn heights(img: &Image, h: Height) -> Vec<f64> {
    img.pixels()
        .map(|v| {
            let [r, g, b, a] = unpack(v);
            match h {
                Height::Luma => {
                    (0.2126 * f64::from(r) + 0.7152 * f64::from(g) + 0.0722 * f64::from(b)) / 255.0
                }
                Height::Red => f64::from(r) / 255.0,
                Height::Alpha => f64::from(a) / 255.0,
            }
        })
        .collect()
}

/// `hs` (`w` by `h`) averaged over a box `r` pixels on each side, the edges read as
/// `e` says; `r` of 0 leaves them.
fn smoothed(hs: &[f64], (w, h): (i64, i64), e: Edges, r: u8) -> Vec<f64> {
    let r = i64::from(r.min(4));
    if r == 0 {
        return hs.to_vec();
    }
    let n = ((2 * r + 1) * (2 * r + 1)) as f64;
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let mut sum = 0.0;
            for dy in -r..=r {
                for dx in -r..=r {
                    sum += hs[(edge(e, y + dy, h) * w + edge(e, x + dx, w)) as usize];
                }
            }
            sum / n
        })
        .collect()
}

/// A unit normal as an opaque color.
#[must_use]
pub fn encode(n: [f64; 3]) -> [u8; 4] {
    let c = |v: f64| (f64::midpoint(v.clamp(-1.0, 1.0), 1.0) * 255.0).round() as u8;
    [c(n[0]), c(n[1]), c(n[2]), 255]
}

/// A color back to its unit normal.
#[must_use]
pub fn decode(c: [u8; 4]) -> [f64; 3] {
    let v = |b: u8| f64::from(b) / 255.0 * 2.0 - 1.0;
    let n = [v(c[0]), v(c[1]), v(c[2])];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
    n.map(|x| x / len)
}

/// The normal a point of the unit disc stands for, as seen from the front: `x` to the
/// right and `y` up, both -1 to 1, and z out of the picture. `None` outside the disc.
#[must_use]
pub fn from_disc(x: f64, y: f64) -> Option<[f64; 3]> {
    let r2 = x * x + y * y;
    (r2 <= 1.0).then(|| [x, y, (1.0 - r2).sqrt()])
}

/// The hemisphere of normals, `size` pixels across: every pixel inside the disc in the
/// color of the normal it stands for, clear outside. What the normal picker shows.
///
/// # Errors
///
/// `size` is 0.
pub fn hemisphere(size: u32) -> Result<Image> {
    let mut out = Image::new(size, size, ColorMode::Rgba)?;
    let half = f64::from(size) / 2.0;
    for y in 0..size {
        for x in 0..size {
            let (dx, dy) = (
                (f64::from(x) + 0.5 - half) / half,
                (half - f64::from(y) - 0.5) / half,
            );
            if let Some(n) = from_disc(dx, dy) {
                out.set(x as i32, y as i32, pack(encode(n)));
            }
        }
    }
    Ok(out)
}

/// The normal map of `img` (RGBA): same size, every pixel opaque.
///
/// # Errors
///
/// The image cannot be made (it has no pixels).
pub fn normal_map(img: &Image, o: &Normals) -> Result<Image> {
    let (w, h) = (i64::from(img.width()), i64::from(img.height()));
    let hs = smoothed(&heights(img, o.height), (w, h), o.edges, o.smooth);
    let at = |x: i64, y: i64| hs[(edge(o.edges, y, h) * w + edge(o.edges, x, w)) as usize];
    let (kx, ky) = (sobel(true), sobel(false));
    let strength = o.strength.clamp(0.0, 16.0);
    let mut out = Image::new(img.width(), img.height(), ColorMode::Rgba)?;
    for y in 0..h {
        for x in 0..w {
            let (mut dx, mut dy) = (0.0, 0.0);
            for r in 0..3 {
                for c in 0..3 {
                    let v = at(x + c as i64 - 1, y + r as i64 - 1);
                    dx += kx[r][c] * v;
                    dy += ky[r][c] * v;
                }
            }
            // Divided by 8, the weights' total on one side, a unit ramp's slope is 1.
            let (dx, dy) = (dx / 8.0, dy / 8.0);
            let ny = if o.flip_y { -dy } else { dy };
            let n = [-strength * dx, strength * ny, 1.0];
            let len = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
            out.set(x as i32, y as i32, pack(encode(n.map(|v| v / len))));
        }
    }
    Ok(out)
}

/// The normal maps of `source`'s cels in `frames`, made on several threads at once,
/// on a new layer called "normals" just above it, as one undo step. Frames where
/// `source` has no cel get none. Returns the new layer.
///
/// # Errors
///
/// `source` is not an image layer, a frame is past the end, or the sprite refused a
/// change; nothing changes then.
pub fn normals_in(
    s: &mut Sprite,
    source: LayerId,
    frames: &[usize],
    o: &Normals,
) -> Result<LayerId> {
    drawable(s, source)?;
    if let Some(&f) = frames.iter().find(|&&f| f >= s.frame_count()) {
        return Err(crate::Error::Doc(xd_art_doc::Error::NoFrame(f)));
    }
    let pictures: Vec<(usize, Image)> = frames
        .iter()
        .filter(|&&f| s.cel(source, f).is_some())
        .map(|&f| (f, cel_canvas(s, source, f)))
        .collect();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let per = pictures.len().div_ceil(threads).max(1);
    let maps: Vec<Result<(usize, Image)>> = std::thread::scope(|sc| {
        let jobs: Vec<_> = pictures
            .chunks(per)
            .map(|chunk| {
                sc.spawn(move || {
                    chunk
                        .iter()
                        .map(|(f, img)| normal_map(img, o).map(|m| (*f, m)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|j| j.join().unwrap_or_default())
            .collect()
    });
    let maps: Vec<(usize, Image)> = maps.into_iter().collect::<Result<_>>()?;
    let (w, h) = s.size();
    s.begin("normal map");
    let made = (|| {
        let parent = s.layer(source).and_then(|l| l.parent);
        let at = s
            .children(parent)
            .iter()
            .position(|&c| c == source)
            .map_or(0, |i| i + 1);
        let layer = s.add_layer("normals", parent, at)?;
        let all = Rect::new(0, 0, w, h);
        for (f, map) in &maps {
            let id = s.ensure_cel(layer, *f, all)?;
            if let Some(img) = s.edit(id, all) {
                img.blit(map, 0, 0);
            }
        }
        Ok(layer)
    })();
    match made {
        Ok(_) => s.commit(),
        Err(_) => s.rollback(),
    }
    made
}

/// A change to a normal map that keeps its meaning: the picture and the directions it
/// stores move together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Turn {
    /// A quarter turn clockwise: the picture turns, and a normal pointing right comes
    /// to point down.
    Quarter,
    /// Mirrored left to right: x changes sign.
    FlipX,
    /// Mirrored top to bottom: y changes sign.
    FlipY,
    /// Only the red channel inverted: every normal's x changes sign, the picture stays.
    InvertX,
    /// Only the green channel inverted: every normal's y changes sign (between the two
    /// y conventions).
    InvertY,
}

/// The stored color `c` with its normal moved as `t` says; clear pixels stay.
#[must_use]
pub fn turn_color(c: [u8; 4], t: Turn) -> [u8; 4] {
    if c[3] == 0 {
        return c;
    }
    let inv = |v: u8| 255 - v;
    match t {
        // Up is +y and down is -y, so right (x) turning clockwise becomes down.
        Turn::Quarter => [c[1], inv(c[0]), c[2], c[3]],
        Turn::FlipX | Turn::InvertX => [inv(c[0]), c[1], c[2], c[3]],
        Turn::FlipY | Turn::InvertY => [c[0], inv(c[1]), c[2], c[3]],
    }
}

/// `img` (RGBA, a normal map) moved as `t` says. A quarter turn needs a square picture
/// and gives `None` otherwise.
#[must_use]
pub fn turn(img: &Image, t: Turn) -> Option<Image> {
    let (w, h) = (img.width(), img.height());
    if t == Turn::Quarter && w != h {
        return None;
    }
    let mut out = img.clone();
    for y in 0..h {
        for x in 0..w {
            // Where this pixel comes from.
            let (sx, sy) = match t {
                Turn::Quarter => (y, h - 1 - x),
                Turn::FlipX => (w - 1 - x, y),
                Turn::FlipY => (x, h - 1 - y),
                Turn::InvertX | Turn::InvertY => (x, y),
            };
            out.set(
                x as i32,
                y as i32,
                pack(turn_color(unpack(img.at(sx, sy)), t)),
            );
        }
    }
    Some(out)
}

/// Moves the normal maps of `target` as `t` says, as one undo step. Returns how many
/// pixels changed.
///
/// # Errors
///
/// A quarter turn on a canvas that is not square, a layer that cannot be drawn on, or
/// a frame past the end.
pub fn turn_in(s: &mut Sprite, target: &crate::filter::Target, t: Turn) -> Result<usize> {
    let (w, h) = s.size();
    if t == Turn::Quarter && w != h {
        return Err(crate::Error::Doc(xd_art_doc::Error::Invalid(
            "a quarter turn needs a square canvas",
        )));
    }
    crate::filter::apply(s, "turn normal map", target, |img| {
        turn(img, t).unwrap_or_else(|| img.clone())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Image {
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        for y in 0..h {
            for x in 0..w {
                let v = f(x, y);
                img.set(x as i32, y as i32, pack([v, v, v, 255]));
            }
        }
        img
    }

    #[test]
    fn the_kernels_are_the_outer_products() {
        assert_eq!(
            sobel(true),
            [[-1.0, 0.0, 1.0], [-2.0, 0.0, 2.0], [-1.0, 0.0, 1.0]]
        );
        assert_eq!(
            sobel(false),
            [[-1.0, -2.0, -1.0], [0.0, 0.0, 0.0], [1.0, 2.0, 1.0]]
        );
    }

    #[test]
    fn a_flat_picture_faces_straight_out() {
        let n = normal_map(&picture(5, 4, |_, _| 90), &Normals::default()).unwrap();
        assert!(n.pixels().all(|v| unpack(v) == [128, 128, 255, 255]));
    }

    #[test]
    fn a_ramp_gives_one_normal_everywhere_inside() {
        let ramp = picture(12, 6, |x, _| (x * 20) as u8);
        let o = Normals {
            strength: 4.0,
            ..Normals::default()
        };
        let n = normal_map(&ramp, &o).unwrap();
        let inside: Vec<u32> = (1..11)
            .flat_map(|x| (0..6).map(move |y| (x, y)))
            .map(|(x, y)| n.at(x, y))
            .collect();
        assert!(inside.windows(2).all(|w| w[0] == w[1]), "constant");
        let [r, g, b, _] = unpack(inside[0]);
        assert!(
            r < 128 && g == 128 && b > 128,
            "leans away from the rise: {r} {g} {b}"
        );
        // The slope is 20/255 a pixel; times 4, normalized.
        let s: f64 = 4.0 * 20.0 / 255.0;
        let want = encode([-s / (s * s + 1.0).sqrt(), 0.0, 1.0 / (s * s + 1.0).sqrt()]);
        assert_eq!(unpack(inside[0]), want);
    }

    #[test]
    fn flipping_y_mirrors_green_and_edges_matter_only_at_the_edge() {
        let hill = picture(8, 8, |_, y| (y * 30) as u8);
        let up = normal_map(&hill, &Normals::default()).unwrap();
        let down = normal_map(
            &hill,
            &Normals {
                flip_y: true,
                ..Normals::default()
            },
        )
        .unwrap();
        let (g_up, g_down) = (unpack(up.at(3, 3))[1], unpack(down.at(3, 3))[1]);
        assert!(g_up > 128 && g_down < 128 && i32::from(g_up) + i32::from(g_down) - 255 <= 1);
        let wrap = normal_map(
            &hill,
            &Normals {
                edges: Edges::Wrap,
                ..Normals::default()
            },
        )
        .unwrap();
        assert_eq!(wrap.at(3, 3), up.at(3, 3));
        assert_ne!(
            wrap.at(3, 0),
            up.at(3, 0),
            "the top row sees the bottom when wrapped"
        );
    }

    #[test]
    fn every_frame_gets_its_map_on_one_new_layer() {
        let mut s = Sprite::new(6, 4, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        s.add_frame(1);
        s.add_frame(2);
        let all = Rect::new(0, 0, 6, 4);
        for f in [0, 2] {
            let id = s.ensure_cel(base, f, all).unwrap();
            let img = s.edit(id, all).unwrap();
            for x in 0..6 {
                for y in 0..4 {
                    img.set(x, y, pack([(x * 12 * (f as i32 + 1)) as u8, 0, 0, 255]));
                }
            }
        }
        s.clear_history();
        let l = normals_in(&mut s, base, &[0, 1, 2], &Normals::default()).unwrap();
        assert_eq!(s.image_layers(), vec![base, l]);
        assert!(s.cel(l, 1).is_none(), "no cel, no map");
        let want = normal_map(&cel_canvas(&s, base, 2), &Normals::default()).unwrap();
        assert_eq!(s.cel_image(l, 2).unwrap().at(3, 2), want.at(3, 2));
        assert_ne!(
            s.cel_image(l, 0).unwrap().at(3, 2),
            want.at(3, 2),
            "each its own"
        );
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["normal map"]);
        assert!(normals_in(&mut s, base, &[7], &Normals::default()).is_err());
    }

    #[test]
    fn colors_go_back_to_unit_normals() {
        let n = decode([128, 128, 255, 255]);
        assert!(n[0].abs() < 0.01 && n[1].abs() < 0.01 && (n[2] - 1.0).abs() < 1e-3);
    }

    #[test]
    fn smoothing_softens_a_step() {
        let step = picture(8, 1, |x, _| if x < 4 { 0 } else { 255 });
        let sharp = normal_map(&step, &Normals::default()).unwrap();
        let soft = normal_map(
            &step,
            &Normals {
                smooth: 2,
                ..Normals::default()
            },
        )
        .unwrap();
        let lean = |img: &Image, x: u32| 128 - i32::from(unpack(img.at(x, 0))[0]);
        assert!(
            lean(&soft, 4) < lean(&sharp, 4),
            "a gentler slope at the step"
        );
        assert!(lean(&soft, 2) > lean(&sharp, 2), "spread over more pixels");
        let flat = picture(5, 5, |_, _| 77);
        let n = normal_map(
            &flat,
            &Normals {
                smooth: 3,
                ..Normals::default()
            },
        )
        .unwrap();
        assert!(n.pixels().all(|v| unpack(v) == [128, 128, 255, 255]));
    }

    #[test]
    fn the_hemisphere_shows_each_direction_in_its_color() {
        assert_eq!(from_disc(0.0, 0.0), Some([0.0, 0.0, 1.0]));
        assert!(from_disc(0.9, 0.9).is_none());
        let h = hemisphere(33).unwrap();
        assert_eq!(
            unpack(h.at(16, 16)),
            [128, 128, 255, 255],
            "straight out in the middle"
        );
        assert_eq!(unpack(h.at(0, 0))[3], 0, "a corner is outside");
        let right = unpack(h.at(31, 16));
        assert!(right[0] > 230 && right[2] < 200, "leaning right: {right:?}");
        let top = unpack(h.at(16, 1));
        assert!(top[1] > 230, "leaning up: {top:?}");
    }

    #[test]
    fn turns_keep_the_meaning_and_come_back() {
        let bump = normal_map(
            &picture(6, 6, |x, y| (x * 30 + y * 10) as u8),
            &Normals::default(),
        )
        .unwrap();
        let mut img = bump.clone();
        for _ in 0..4 {
            img = turn(&img, Turn::Quarter).unwrap();
        }
        assert_eq!(img, bump, "four quarter turns");
        for t in [Turn::FlipX, Turn::FlipY, Turn::InvertX, Turn::InvertY] {
            assert_eq!(
                turn(&turn(&bump, t).unwrap(), t).unwrap(),
                bump,
                "{t:?} twice"
            );
        }
        // A normal leaning right leans down after a quarter turn clockwise.
        let right = encode([0.6, 0.0, 0.8]);
        let after = decode(turn_color(right, Turn::Quarter));
        assert!(after[0].abs() < 0.02 && after[1] < -0.5, "{after:?}");
        assert!(turn(&picture(3, 2, |_, _| 0), Turn::Quarter).is_none());
    }
}
