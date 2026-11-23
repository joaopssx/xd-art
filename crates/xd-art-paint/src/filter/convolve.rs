//! Convolution: each pixel becomes a weighted sum of its neighbourhood.
//!
//! A [`Kernel`] is either a grid of weights, odd sides from 1 to 9, or a separable
//! kernel: a row and a column of weights applied one after the other, which is the same
//! as their product as a grid but much cheaper, and allows sizes past 9 (a wide blur).
//! The sum is divided by the divisor and the bias added, then rounded and held between
//! 0 and 255.
//!
//! Past the edge of the picture a kernel reads, by [`Edge`]:
//!
//! - **repeat**: the nearest edge pixel;
//! - **mirror**: the pixels just inside, as in a mirror on the edge;
//! - **skip**: nothing; pixels whose neighbourhood leaves the picture keep their value.
//!
//! Red, green and blue are always filtered; alpha only when asked. When alpha is
//! filtered and no weight is negative (a smoothing kernel), colors are weighed by their
//! alpha, so clear pixels do not darken what they blur into. With negative weights (edges,
//! sharpening) every channel is filtered as it is.
//!
//! ```
//! use xd_art_paint::filter::convolve::{Convolution, Kernel, convolve};
//! use xd_art_doc::color::{ColorMode, pack};
//! use xd_art_doc::image::Image;
//!
//! let mut img = Image::new(3, 3, ColorMode::Rgba).unwrap();
//! img.fill(pack([90, 90, 90, 255]));
//! let blur = Convolution::new(Kernel::grid(3, vec![1.0; 9]).unwrap());
//! assert_eq!(convolve(&img, &blur).bytes(), img.bytes());
//! ```

use xd_art_doc::color::{pack, unpack};
use xd_art_doc::image::Image;

/// The largest side of a grid kernel.
pub const MAX_GRID: u32 = 9;
/// The largest side of a separable kernel.
pub const MAX_SEPARABLE: u32 = 63;

/// The weights.
#[derive(Clone, Debug, PartialEq)]
pub enum Kernel {
    /// `side` by `side` weights, row by row.
    Grid {
        /// The side, odd.
        side: u32,
        /// The weights, `side * side` of them.
        weights: Vec<f32>,
    },
    /// A row of weights across, then a column down; both odd in length.
    Separable {
        /// Across.
        row: Vec<f32>,
        /// Down.
        column: Vec<f32>,
    },
}

impl Kernel {
    /// A grid kernel. `None` unless `side` is odd, at most [`MAX_GRID`], and there are
    /// `side * side` weights.
    #[must_use]
    pub fn grid(side: u32, weights: Vec<f32>) -> Option<Self> {
        (side % 2 == 1 && side <= MAX_GRID && weights.len() == (side * side) as usize)
            .then_some(Self::Grid { side, weights })
    }

    /// A separable kernel. `None` unless both lists are odd in length and at most
    /// [`MAX_SEPARABLE`] long.
    #[must_use]
    pub fn separable(row: Vec<f32>, column: Vec<f32>) -> Option<Self> {
        let ok = |v: &[f32]| v.len() % 2 == 1 && v.len() <= MAX_SEPARABLE as usize;
        (ok(&row) && ok(&column)).then_some(Self::Separable { row, column })
    }

    /// The weights as one grid, row by row, with its width and height.
    #[must_use]
    pub fn as_grid(&self) -> (u32, u32, Vec<f32>) {
        match self {
            Self::Grid { side, weights } => (*side, *side, weights.clone()),
            Self::Separable { row, column } => {
                let w: Vec<f32> = column
                    .iter()
                    .flat_map(|c| row.iter().map(move |r| r * c))
                    .collect();
                (row.len() as u32, column.len() as u32, w)
            }
        }
    }

    /// The sum of every weight.
    #[must_use]
    pub fn sum(&self) -> f32 {
        match self {
            Self::Grid { weights, .. } => weights.iter().sum(),
            Self::Separable { row, column } => row.iter().sum::<f32>() * column.iter().sum::<f32>(),
        }
    }

    fn smoothing(&self) -> bool {
        match self {
            Self::Grid { weights, .. } => weights.iter().all(|&w| w >= 0.0),
            Self::Separable { row, column } => row.iter().chain(column).all(|&w| w >= 0.0),
        }
    }

    /// How far the kernel reaches from its center, across and down.
    fn reach(&self) -> (i32, i32) {
        match self {
            Self::Grid { side, .. } => ((side / 2) as i32, (side / 2) as i32),
            Self::Separable { row, column } => ((row.len() / 2) as i32, (column.len() / 2) as i32),
        }
    }
}

/// What lies past the edge of the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Edge {
    /// The nearest edge pixel.
    #[default]
    Repeat,
    /// The pixels just inside, mirrored.
    Mirror,
    /// Nothing: pixels whose neighbourhood leaves the picture stay as they are.
    Skip,
}

/// A convolution's settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Convolution {
    /// The weights.
    pub kernel: Kernel,
    /// What the sum is divided by; 0 means the sum of the weights, or 1 when that is 0.
    pub divisor: f32,
    /// Added after dividing.
    pub bias: f32,
    /// What lies past the edge.
    pub edge: Edge,
    /// Alpha is filtered too.
    pub alpha: bool,
}

impl Convolution {
    /// `kernel` divided by its sum, no bias, repeating edges, alpha left alone.
    #[must_use]
    pub fn new(kernel: Kernel) -> Self {
        Self {
            kernel,
            divisor: 0.0,
            bias: 0.0,
            edge: Edge::Repeat,
            alpha: false,
        }
    }

    fn divisor(&self) -> f32 {
        if self.divisor != 0.0 {
            return self.divisor;
        }
        let s = self.kernel.sum();
        if s.abs() < 1e-6 { 1.0 } else { s }
    }
}

/// Where coordinate `v` past `0..n` reads from, or `None` with [`Edge::Skip`].
fn wrap(edge: Edge, v: i32, n: i32) -> Option<i32> {
    if (0..n).contains(&v) {
        return Some(v);
    }
    match edge {
        Edge::Repeat => Some(v.clamp(0, n - 1)),
        Edge::Mirror => {
            if n == 1 {
                return Some(0);
            }
            let period = 2 * (n - 1);
            let m = v.rem_euclid(period);
            Some(if m < n { m } else { period - m })
        }
        Edge::Skip => None,
    }
}

/// Pixels as four floats each, colors weighed by alpha when `weigh`.
fn floats(img: &Image, weigh: bool) -> Vec<[f32; 4]> {
    img.pixels()
        .map(|v| {
            let c = unpack(v).map(f32::from);
            if weigh {
                let a = c[3] / 255.0;
                [c[0] * a, c[1] * a, c[2] * a, c[3]]
            } else {
                c
            }
        })
        .collect()
}

/// One pass of `weights` (`kw` by `kh`) over `src`; `None` where the edge is skipped.
fn pass(
    src: &[Option<[f32; 4]>],
    (w, h): (i32, i32),
    (kw, kh): (i32, i32),
    weights: &[f32],
    edge: Edge,
) -> Vec<Option<[f32; 4]>> {
    let (rx, ry) = (kw / 2, kh / 2);
    let mut out = vec![None; src.len()];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0f32; 4];
            let mut ok = true;
            'k: for j in 0..kh {
                let Some(sy) = wrap(edge, y + j - ry, h) else {
                    ok = false;
                    break 'k;
                };
                for i in 0..kw {
                    let Some(sx) = wrap(edge, x + i - rx, w) else {
                        ok = false;
                        break 'k;
                    };
                    let Some(p) = src[(sy * w + sx) as usize] else {
                        ok = false;
                        break 'k;
                    };
                    let k = weights[(j * kw + i) as usize];
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += k * v;
                    }
                }
            }
            if ok {
                out[(y * w + x) as usize] = Some(sum);
            }
        }
    }
    out
}

/// `img` convolved with `c`.
#[must_use]
pub fn convolve(img: &Image, c: &Convolution) -> Image {
    let (w, h) = (img.width() as i32, img.height() as i32);
    let weigh = c.alpha && c.kernel.smoothing();
    let src: Vec<Option<[f32; 4]>> = floats(img, weigh).into_iter().map(Some).collect();
    let sums = match &c.kernel {
        Kernel::Grid { side, weights } => {
            let s = *side as i32;
            pass(&src, (w, h), (s, s), weights, c.edge)
        }
        Kernel::Separable { row, column } => {
            let across = pass(&src, (w, h), (row.len() as i32, 1), row, c.edge);
            pass(&across, (w, h), (1, column.len() as i32), column, c.edge)
        }
    };
    let (rx, ry) = c.kernel.reach();
    let skip_edge =
        |x: i32, y: i32| c.edge == Edge::Skip && (x < rx || y < ry || x >= w - rx || y >= h - ry);
    let div = c.divisor();
    let mut out = img.clone();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let Some(sum) = sums[i].filter(|_| !skip_edge(x, y)) else {
                continue;
            };
            let old = unpack(img.at(x as u32, y as u32));
            let v = sum.map(|s| s / div + c.bias);
            let byte = |f: f32| f.round().clamp(0.0, 255.0) as u8;
            let a = if c.alpha { byte(v[3]) } else { old[3] };
            let rgb = if weigh {
                if v[3] <= 0.0 {
                    [0.0; 3]
                } else {
                    let k = 255.0 / v[3];
                    [v[0] * k, v[1] * k, v[2] * k]
                }
            } else {
                [v[0], v[1], v[2]]
            };
            out.put(
                x as u32,
                y as u32,
                pack([byte(rgb[0]), byte(rgb[1]), byte(rgb[2]), a]),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::{ColorMode, Rgba};

    fn image(w: u32, h: u32, f: impl Fn(i32, i32) -> Rgba) -> Image {
        let mut img = Image::new(w, h, ColorMode::Rgba).unwrap();
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                img.set(x, y, pack(f(x, y)));
            }
        }
        img
    }

    fn noise() -> Image {
        image(7, 5, |x, y| {
            let v = ((x * 37 + y * 91) % 256) as u8;
            [v, 255 - v, v / 2, 200]
        })
    }

    #[test]
    fn the_identity_kernel_changes_nothing() {
        let mut id = vec![0.0; 25];
        id[12] = 1.0;
        for edge in [Edge::Repeat, Edge::Mirror, Edge::Skip] {
            for alpha in [false, true] {
                let c = Convolution {
                    edge,
                    alpha,
                    ..Convolution::new(Kernel::grid(5, id.clone()).unwrap())
                };
                assert_eq!(convolve(&noise(), &c).bytes(), noise().bytes(), "{edge:?}");
            }
        }
        let sep = Kernel::separable(vec![0.0, 1.0, 0.0], vec![1.0]).unwrap();
        assert_eq!(
            convolve(&noise(), &Convolution::new(sep)).bytes(),
            noise().bytes()
        );
    }

    #[test]
    fn a_box_blur_keeps_a_flat_region() {
        let flat = image(6, 6, |_, _| [40, 120, 200, 255]);
        for edge in [Edge::Repeat, Edge::Mirror, Edge::Skip] {
            let c = Convolution {
                edge,
                alpha: true,
                ..Convolution::new(Kernel::grid(3, vec![1.0; 9]).unwrap())
            };
            assert_eq!(convolve(&flat, &c).bytes(), flat.bytes(), "{edge:?}");
            let wide = Convolution {
                edge,
                ..Convolution::new(Kernel::separable(vec![1.0; 11], vec![1.0; 11]).unwrap())
            };
            assert_eq!(convolve(&flat, &wide).bytes(), flat.bytes(), "{edge:?}");
        }
    }

    #[test]
    fn sobel_finds_a_vertical_step() {
        // Dark on the left, light from x = 3.
        let step = image(6, 3, |x, _| {
            if x < 3 {
                [0, 0, 0, 255]
            } else {
                [100, 100, 100, 255]
            }
        });
        let sobel = Kernel::grid(3, vec![-1.0, 0.0, 1.0, -2.0, 0.0, 2.0, -1.0, 0.0, 1.0]).unwrap();
        let c = Convolution {
            divisor: 4.0,
            ..Convolution::new(sobel)
        };
        let out = convolve(&step, &c);
        let row: Vec<u8> = (0..6).map(|x| unpack(out.at(x, 1))[0]).collect();
        assert_eq!(row, [0, 0, 100, 100, 0, 0]);
    }

    #[test]
    fn edges_repeat_mirror_or_stay() {
        let ramp = image(4, 3, |x, _| [(x * 60) as u8, 0, 0, 255]);
        let left = Kernel::grid(3, vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
        let red = |c: &Convolution| -> Vec<u8> {
            let out = convolve(&ramp, c);
            (0..4).map(|x| unpack(out.at(x, 1))[0]).collect()
        };
        let mut c = Convolution::new(left);
        c.divisor = 1.0;
        assert_eq!(red(&c), [0, 0, 60, 120], "repeat");
        c.edge = Edge::Mirror;
        assert_eq!(red(&c), [60, 0, 60, 120], "mirror");
        c.edge = Edge::Skip;
        assert_eq!(
            red(&c),
            [0, 0, 60, 180],
            "skip: edges untouched, inside shifted"
        );
        assert_eq!(wrap(Edge::Mirror, -3, 4), Some(3));
        assert_eq!(wrap(Edge::Mirror, 5, 4), Some(1));
    }

    #[test]
    fn a_smoothing_blur_with_alpha_does_not_darken_edges() {
        let dot = image(3, 1, |x, _| if x == 1 { [200, 0, 0, 255] } else { [0; 4] });
        let c = Convolution {
            alpha: true,
            ..Convolution::new(Kernel::grid(3, vec![1.0; 9]).unwrap())
        };
        let out = convolve(&dot, &c);
        assert_eq!(unpack(out.at(0, 0)), [200, 0, 0, 85]);
        assert_eq!(unpack(out.at(1, 0)), [200, 0, 0, 85]);
    }

    #[test]
    fn kernels_check_their_shape() {
        assert!(Kernel::grid(4, vec![0.0; 16]).is_none());
        assert!(Kernel::grid(11, vec![0.0; 121]).is_none());
        assert!(Kernel::grid(3, vec![0.0; 8]).is_none());
        assert!(Kernel::separable(vec![1.0; 2], vec![1.0]).is_none());
        let (w, h, g) = Kernel::separable(vec![1.0, 2.0, 1.0], vec![1.0, 0.0, -1.0])
            .unwrap()
            .as_grid();
        assert_eq!((w, h), (3, 3));
        assert_eq!(g, [1.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, -2.0, -1.0]);
    }
}
