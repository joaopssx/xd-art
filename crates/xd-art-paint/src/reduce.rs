//! Reducing a picture to a palette, with dithering.
//!
//! Every pixel becomes the nearest palette color (straight RGB distance). Dithering
//! spreads the error that leaves so areas between two palette colors come out as a
//! mix of them:
//!
//! - ordered: a threshold matrix nudges each pixel before it is matched. Bayer
//!   matrices of 2, 4 and 8 are made by recursion (each order is the one below
//!   repeated four times, scaled by four and offset by 0, 2, 3 and 1); "block" is a 4x4
//!   matrix that grows dots from the middle, for a halftone look;
//! - error diffusion: the error of each pixel goes to the neighbours not yet visited,
//!   by the weights of Floyd and Steinberg, Atkinson (who passes on only three quarters,
//!   keeping contrast), Burkes or Sierra. Rows can run back and forth (serpentine),
//!   which breaks up the diagonal grain of always going right;
//! - random: a seeded noise nudges each pixel, the same for the same seed.
//!
//! The strength (0 to 1) scales the nudge or the error passed on; 0 is plain nearest
//! color. Alpha is kept; fully transparent pixels stay as they are.

use xd_art_doc::color::{Rgba, pack, unpack};
use xd_art_doc::image::Image;

/// An error diffusion kernel: `(dx, dy, weight)` toward pixels not yet visited, and
/// the total the weights are divided by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kernel {
    /// Floyd and Steinberg.
    Floyd,
    /// Atkinson: six neighbours an eighth each, so a quarter of the error is dropped.
    Atkinson,
    /// Burkes.
    Burkes,
    /// Sierra (three rows).
    Sierra,
}

impl Kernel {
    /// Every kernel, in menu order.
    pub const ALL: [Self; 4] = [Self::Floyd, Self::Atkinson, Self::Burkes, Self::Sierra];

    fn weights(self) -> (&'static [(i32, i32, i32)], i32) {
        match self {
            Self::Floyd => (&[(1, 0, 7), (-1, 1, 3), (0, 1, 5), (1, 1, 1)], 16),
            Self::Atkinson => (
                &[
                    (1, 0, 1),
                    (2, 0, 1),
                    (-1, 1, 1),
                    (0, 1, 1),
                    (1, 1, 1),
                    (0, 2, 1),
                ],
                8,
            ),
            Self::Burkes => (
                &[
                    (1, 0, 8),
                    (2, 0, 4),
                    (-2, 1, 2),
                    (-1, 1, 4),
                    (0, 1, 8),
                    (1, 1, 4),
                    (2, 1, 2),
                ],
                32,
            ),
            Self::Sierra => (
                &[
                    (1, 0, 5),
                    (2, 0, 3),
                    (-2, 1, 2),
                    (-1, 1, 4),
                    (0, 1, 5),
                    (1, 1, 4),
                    (2, 1, 2),
                    (-1, 2, 2),
                    (0, 2, 3),
                    (1, 2, 2),
                ],
                32,
            ),
        }
    }
}

/// How the error of matching is spread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Dither {
    /// None: nearest color.
    #[default]
    None,
    /// A Bayer matrix of order 2, 4 or 8.
    Bayer(u8),
    /// A 4x4 matrix that grows dots from the middle.
    Block,
    /// Error diffusion.
    Diffuse(Kernel),
    /// Seeded noise.
    Random(u64),
}

/// The Bayer matrix of `n` (a power of two), values `0..n*n`, row by row.
#[must_use]
pub fn bayer(n: usize) -> Vec<u32> {
    if n <= 1 {
        return vec![0];
    }
    let h = n / 2;
    let m = bayer(h);
    let mut out = vec![0; n * n];
    for y in 0..n {
        for x in 0..n {
            let q = match (x / h, y / h) {
                (0, 0) => 0,
                (1, 1) => 1,
                (1, 0) => 2,
                _ => 3,
            };
            out[y * n + x] = 4 * m[(y % h) * h + x % h] + q;
        }
    }
    out
}

/// The 4x4 dot growing matrix of [`Dither::Block`], values `0..16`.
const BLOCK: [u32; 16] = [12, 5, 6, 13, 4, 0, 1, 7, 11, 3, 2, 8, 15, 10, 9, 14];

/// Where the palette of a reduction comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    /// The sprite's own palette.
    Sprite,
    /// [`uniform`] with this many levels.
    Uniform(u8),
    /// [`octree`] with at most this many colors, from the first frame reduced.
    Octree(u16),
}

impl Default for Source {
    fn default() -> Self {
        Self::Octree(16)
    }
}

/// The palette `source` gives for `s`, with `frame` as the picture an octree is made
/// from.
#[must_use]
pub fn palette_of(source: Source, s: &xd_art_doc::sprite::Sprite, frame: usize) -> Vec<[u8; 3]> {
    match source {
        Source::Sprite => s.palette().colors().map(|c| [c[0], c[1], c[2]]).collect(),
        Source::Uniform(n) => uniform(n),
        Source::Octree(n) => octree(&crate::compose::frame_image(s, frame), usize::from(n)),
    }
}

/// The settings of a reduction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reduce {
    /// How the error is spread.
    pub dither: Dither,
    /// How much, 0 to 1.
    pub strength: f32,
    /// Error diffusion runs every other row from right to left.
    pub serpentine: bool,
}

impl Default for Reduce {
    fn default() -> Self {
        Self {
            dither: Dither::None,
            strength: 1.0,
            serpentine: false,
        }
    }
}

/// The nearest of `palette` to `c` (RGB, unclamped floats allowed).
#[must_use]
pub fn nearest(palette: &[[u8; 3]], c: [f32; 3]) -> usize {
    palette
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let d: f32 = (0..3).map(|k| (f32::from(p[k]) - c[k]).powi(2)).sum();
            (i, d)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(i, _)| i)
}

/// The typical gap between palette colors, which an ordered or random nudge is scaled
/// to: 255 over the cube root of the palette's size.
fn spread(palette: &[[u8; 3]]) -> f32 {
    255.0 / (palette.len().max(2) as f32).cbrt()
}

fn hash(seed: u64, x: u32, y: u32) -> f32 {
    let mut h = seed ^ (u64::from(x) << 32 | u64::from(y));
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// `img` (RGBA) with every pixel turned into a color of `palette`, dithered as `r` says.
/// An empty palette leaves the picture as it is.
#[must_use]
// The two arms are the two ways of working, diffusion and the rest; a match keeps
// them side by side.
#[allow(clippy::single_match_else)]
pub fn reduce(img: &Image, palette: &[[u8; 3]], r: &Reduce) -> Image {
    if palette.is_empty() {
        return img.clone();
    }
    let (w, h) = (img.width() as usize, img.height() as usize);
    let k = r.strength.clamp(0.0, 1.0);
    let mut out = img.clone();
    let put = |out: &mut Image, x: usize, y: usize, c: Rgba, i: usize| {
        let p = palette[i];
        out.set(x as i32, y as i32, pack([p[0], p[1], p[2], c[3]]));
    };
    match r.dither {
        Dither::Diffuse(kernel) => {
            let (weights, total) = kernel.weights();
            let mut err = vec![[0f32; 3]; w * h];
            for y in 0..h {
                let back = r.serpentine && y % 2 == 1;
                for i in 0..w {
                    let x = if back { w - 1 - i } else { i };
                    let c = unpack(img.at(x as u32, y as u32));
                    if c[3] == 0 {
                        continue;
                    }
                    let e = err[y * w + x];
                    let want = [0, 1, 2].map(|k| f32::from(c[k]) + e[k]);
                    let n = nearest(palette, want.map(|v| v.clamp(0.0, 255.0)));
                    put(&mut out, x, y, c, n);
                    let got = palette[n];
                    let left = [0, 1, 2].map(|j| (want[j] - f32::from(got[j])) * k);
                    for &(dx, dy, wgt) in weights {
                        let dx = if back { -dx } else { dx };
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx < 0 || nx >= w as i32 || ny >= h as i32 {
                            continue;
                        }
                        let cell = &mut err[ny as usize * w + nx as usize];
                        for j in 0..3 {
                            cell[j] += left[j] * wgt as f32 / total as f32;
                        }
                    }
                }
            }
        }
        _ => {
            let (matrix, side): (Vec<u32>, usize) = match r.dither {
                Dither::Bayer(n) => {
                    let n = usize::from(n.clamp(2, 8)).next_power_of_two().min(8);
                    (bayer(n), n)
                }
                Dither::Block => (BLOCK.to_vec(), 4),
                _ => (Vec::new(), 0),
            };
            let amount = spread(palette) * k;
            for y in 0..h {
                for x in 0..w {
                    let c = unpack(img.at(x as u32, y as u32));
                    if c[3] == 0 {
                        continue;
                    }
                    // A nudge from -1/2 to 1/2 of the gap between palette colors.
                    let nudge = match r.dither {
                        Dither::Random(seed) => hash(seed, x as u32, y as u32) - 0.5,
                        _ if side > 0 => {
                            (matrix[(y % side) * side + x % side] as f32 + 0.5)
                                / (side * side) as f32
                                - 0.5
                        }
                        _ => 0.0,
                    } * amount;
                    let want = [0, 1, 2].map(|j| f32::from(c[j]) + nudge);
                    put(&mut out, x, y, c, nearest(palette, want));
                }
            }
        }
    }
    out
}

/// A palette of `levels` evenly spaced values on each channel (2 to 16), every
/// combination: 2 gives the 8 corners of the RGB cube, 6 the 216 colors of the old web
/// palette.
#[must_use]
pub fn uniform(levels: u8) -> Vec<[u8; 3]> {
    let n = u32::from(levels.clamp(2, 16));
    let at = |i: u32| ((i * 255 + (n - 1) / 2) / (n - 1)) as u8;
    (0..n)
        .flat_map(|r| (0..n).flat_map(move |g| (0..n).map(move |b| [at(r), at(g), at(b)])))
        .collect()
}

#[derive(Clone, Default)]
struct Node {
    sum: [u64; 3],
    count: u64,
    children: [Option<usize>; 8],
    leaf: bool,
}

/// At most `n` colors (at least 1) that represent the opaque pixels of `img`, by an
/// octree: every distinct color is put in a tree eight levels deep by the bits of its
/// channels, then, from the deepest level up, nodes whose children are all leaves are
/// merged into one leaf (the least used first) until no more than `n` are left. Each
/// leaf gives the average of its colors. The same picture always gives the same
/// palette, in the order of the tree.
#[must_use]
pub fn octree(img: &Image, n: usize) -> Vec<[u8; 3]> {
    let n = n.max(1);
    let mut seen: std::collections::BTreeMap<[u8; 3], u64> = std::collections::BTreeMap::new();
    for v in img.pixels() {
        let [r, g, b, a] = unpack(v);
        if a > 0 {
            *seen.entry([r, g, b]).or_default() += 1;
        }
    }
    let mut nodes = vec![Node::default()];
    let mut by_level: Vec<Vec<usize>> = vec![Vec::new(); 8];
    for (&c, &count) in &seen {
        let mut at = 0;
        for level in 0..8 {
            let bit = 7 - level;
            let i = usize::from((c[0] >> bit) & 1) << 2
                | usize::from((c[1] >> bit) & 1) << 1
                | usize::from((c[2] >> bit) & 1);
            at = if let Some(next) = nodes[at].children[i] {
                next
            } else {
                nodes.push(Node::default());
                let next = nodes.len() - 1;
                nodes[at].children[i] = Some(next);
                if level < 7 {
                    by_level[level + 1].push(next);
                }
                next
            };
        }
        let leaf = &mut nodes[at];
        leaf.leaf = true;
        leaf.count += count;
        for (total, &v) in leaf.sum.iter_mut().zip(&c) {
            *total += u64::from(v) * count;
        }
    }
    by_level[0].push(0);
    let mut leaves = seen.len();
    'levels: for level in (0..8).rev() {
        let mut here: Vec<(u64, usize)> = by_level[level]
            .iter()
            .map(|&i| {
                let total = nodes[i]
                    .children
                    .iter()
                    .flatten()
                    .map(|&c| nodes[c].count)
                    .sum();
                (total, i)
            })
            .collect();
        here.sort_unstable();
        for (_, i) in here {
            if leaves <= n {
                break 'levels;
            }
            let kids: Vec<usize> = nodes[i].children.iter().flatten().copied().collect();
            if kids.is_empty() || !kids.iter().all(|&k| nodes[k].leaf) {
                continue;
            }
            let (mut sum, mut count) = ([0u64; 3], 0);
            for &k in &kids {
                for (total, part) in sum.iter_mut().zip(nodes[k].sum) {
                    *total += part;
                }
                count += nodes[k].count;
            }
            let node = &mut nodes[i];
            node.children = [None; 8];
            node.leaf = true;
            node.sum = sum;
            node.count = count;
            leaves = leaves + 1 - kids.len();
        }
    }
    let mut out = Vec::new();
    let mut todo = vec![0];
    while let Some(i) = todo.pop() {
        let node = &nodes[i];
        if node.leaf && node.count > 0 {
            out.push(node.sum.map(|s| ((s + node.count / 2) / node.count) as u8));
        } else {
            todo.extend(node.children.iter().rev().flatten());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    fn gray(w: u32, h: u32, v: u8) -> Image {
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        img.fill(pack([v, v, v, 255]));
        img
    }

    fn share_white(img: &Image) -> f32 {
        let n = img.pixels().filter(|&v| unpack(v)[0] == 255).count();
        n as f32 / (img.width() * img.height()) as f32
    }

    const BW: [[u8; 3]; 2] = [[0, 0, 0], [255, 255, 255]];

    #[test]
    fn bayer_matrices_hold_every_threshold_once() {
        assert_eq!(bayer(2), [0, 2, 3, 1]);
        for n in [2, 4, 8] {
            let mut m = bayer(n);
            m.sort_unstable();
            assert_eq!(m, (0..(n * n) as u32).collect::<Vec<_>>());
        }
        let mut b = BLOCK.to_vec();
        b.sort_unstable();
        assert_eq!(b, (0..16).collect::<Vec<_>>());
    }

    #[test]
    fn a_middle_gray_comes_out_half_white_every_way() {
        let img = gray(32, 32, 128);
        for d in [
            Dither::Bayer(2),
            Dither::Bayer(4),
            Dither::Bayer(8),
            Dither::Block,
            Dither::Diffuse(Kernel::Floyd),
            Dither::Diffuse(Kernel::Burkes),
            Dither::Diffuse(Kernel::Sierra),
            Dither::Random(5),
        ] {
            let r = Reduce {
                dither: d,
                ..Reduce::default()
            };
            let s = share_white(&reduce(&img, &BW, &r));
            assert!((s - 0.5).abs() < 0.08, "{d:?}: {s}");
        }
        // Atkinson drops a quarter of the error, so it leans to the nearer color.
        let atk = Reduce {
            dither: Dither::Diffuse(Kernel::Atkinson),
            ..Reduce::default()
        };
        let s = share_white(&reduce(&gray(32, 32, 100), &BW, &atk));
        assert!(s > 0.0 && s < 100.0 / 255.0, "{s}");
    }

    #[test]
    fn no_strength_is_nearest_color_and_alpha_stays() {
        let mut img = gray(4, 1, 100);
        img.set(3, 0, pack([250, 250, 250, 0]));
        let r = Reduce {
            dither: Dither::Diffuse(Kernel::Floyd),
            strength: 0.0,
            serpentine: true,
        };
        let out = reduce(&img, &BW, &r);
        assert!((0..3).all(|x| unpack(out.at(x, 0)) == [0, 0, 0, 255]));
        assert_eq!(
            unpack(out.at(3, 0)),
            [250, 250, 250, 0],
            "clear pixels are left"
        );
        assert_eq!(reduce(&img, &[], &r), img);
    }

    #[test]
    fn random_dithering_follows_its_seed() {
        let img = gray(16, 16, 128);
        let r = |seed| Reduce {
            dither: Dither::Random(seed),
            ..Reduce::default()
        };
        assert_eq!(reduce(&img, &BW, &r(3)), reduce(&img, &BW, &r(3)));
        assert_ne!(reduce(&img, &BW, &r(3)), reduce(&img, &BW, &r(4)));
    }

    #[test]
    fn a_uniform_palette_has_every_combination() {
        let p = uniform(2);
        assert_eq!(p.len(), 8);
        assert!(
            p.contains(&[0, 0, 0]) && p.contains(&[255, 255, 255]) && p.contains(&[255, 0, 255])
        );
        let web = uniform(6);
        assert_eq!(web.len(), 216);
        assert!(web.contains(&[51, 102, 153]));
        assert_eq!(uniform(1).len(), 8, "at least two levels");
    }

    #[test]
    fn the_octree_keeps_few_colors_as_they_are_and_merges_many() {
        let mut img = Image::new(4, 1, ColorMode::Rgba).unwrap();
        for (x, c) in [
            [200, 10, 10, 255],
            [10, 200, 10, 255],
            [10, 10, 200, 255],
            [99, 99, 99, 0],
        ]
        .iter()
        .enumerate()
        {
            img.set(x as i32, 0, pack(*c));
        }
        let mut p = octree(&img, 8);
        p.sort_unstable();
        assert_eq!(
            p,
            vec![[10, 10, 200], [10, 200, 10], [200, 10, 10]],
            "clear pixels left out"
        );
        let mut ramp = Image::new(256, 1, ColorMode::Rgba).unwrap();
        for x in 0..256 {
            ramp.set(x, 0, pack([x as u8, (255 - x) as u8, 128, 255]));
        }
        for n in [1, 4, 16, 40] {
            let p = octree(&ramp, n);
            assert!(!p.is_empty() && p.len() <= n, "{n}: {}", p.len());
        }
        assert_eq!(octree(&ramp, 16), octree(&ramp, 16), "the same every time");
        let two = octree(&ramp, 2);
        assert!(
            two.iter().any(|c| c[0] < 128) && two.iter().any(|c| c[0] >= 128),
            "{two:?}"
        );
    }

    #[test]
    fn serpentine_rows_differ_from_one_way_rows() {
        let img = gray(16, 8, 90);
        let fs = |serpentine| Reduce {
            dither: Dither::Diffuse(Kernel::Floyd),
            serpentine,
            ..Reduce::default()
        };
        assert_ne!(reduce(&img, &BW, &fs(true)), reduce(&img, &BW, &fs(false)));
    }
}
