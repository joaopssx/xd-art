//! Kernels for [`convolve`](super::convolve), each computed from its formula.
//!
//! - **Box blur**: every weight the same.
//! - **Gaussian blur**: weights `exp(-d² / 2σ²)` with `σ` half the radius, as a
//!   separable kernel, so even a wide one is quick.
//! - **Directional blur**: equal weights along a line through the center at an angle,
//!   for motion.
//! - **Sharpen**: the pixel pushed away from its four neighbours by `amount`.
//! - **Sobel** and **Prewitt**: the change across or down, the smoothing across the
//!   other way being 1 2 1 for Sobel and 1 1 1 for Prewitt.
//! - **Laplacian**: the pixel against its 4 or 8 neighbours. The general edge kernel is
//!   the 8 neighbour one; the horizontal and vertical ones compare a middle row or
//!   column with the ones beside it.
//! - **Emboss**: the change along a direction plus the pixel itself.
//! - **Outline**: the 8 neighbour Laplacian turned around on white, so edges come out
//!   dark on a light ground.
//! - **Brightness and contrast**: a one pixel kernel: the value times the contrast, and
//!   the bias moves it so middle gray stays put before the brightness is added.

use super::convolve::{Convolution, Kernel};

fn grid(side: u32, weights: Vec<f32>) -> Kernel {
    Kernel::grid(side, weights).unwrap_or_else(|| unreachable!("library kernels are valid"))
}

fn exact(kernel: Kernel, divisor: f32, bias: f32) -> Convolution {
    Convolution {
        divisor,
        bias,
        ..Convolution::new(kernel)
    }
}

/// A box blur `side` pixels wide (odd, at least 1), as a separable kernel.
#[must_use]
pub fn box_blur(side: u32) -> Convolution {
    let n = (side.max(1) | 1).min(super::convolve::MAX_SEPARABLE) as usize;
    let k = Kernel::separable(vec![1.0; n], vec![1.0; n])
        .unwrap_or_else(|| unreachable!("odd and in range"));
    Convolution {
        alpha: true,
        ..Convolution::new(k)
    }
}

/// The weights of a Gaussian of `radius` pixels each side, `σ` half the radius.
#[must_use]
pub fn gaussian_weights(radius: u32) -> Vec<f32> {
    let r = radius.clamp(1, super::convolve::MAX_SEPARABLE / 2) as i32;
    let sigma = (r as f32 / 2.0).max(0.5);
    (-r..=r)
        .map(|d| (-(d * d) as f32 / (2.0 * sigma * sigma)).exp())
        .collect()
}

/// A Gaussian blur reaching `radius` pixels each side.
#[must_use]
pub fn gaussian(radius: u32) -> Convolution {
    let w = gaussian_weights(radius);
    let k = Kernel::separable(w.clone(), w).unwrap_or_else(|| unreachable!("odd and in range"));
    Convolution {
        alpha: true,
        ..Convolution::new(k)
    }
}

/// A blur along a line `length` pixels long (odd, at most 9) at `degrees` from across,
/// counterclockwise.
#[must_use]
pub fn directional(length: u32, degrees: f32) -> Convolution {
    let side = (length.max(1) | 1).min(super::convolve::MAX_GRID);
    let r = (side / 2) as i32;
    let (c, s) = (degrees.to_radians().cos(), degrees.to_radians().sin());
    let mut w = vec![0.0; (side * side) as usize];
    // Steps along the line in quarter pixels; each lands on the nearest cell.
    let steps = 4 * r;
    for t in -steps..=steps {
        let d = t as f32 / 4.0;
        let (x, y) = ((d * c).round() as i32 + r, (-d * s).round() as i32 + r);
        w[(y * side as i32 + x) as usize] = 1.0;
    }
    Convolution {
        alpha: true,
        ..Convolution::new(grid(side, w))
    }
}

/// Sharpening by `amount` (1 is a usual amount).
#[must_use]
pub fn sharpen(amount: f32) -> Convolution {
    let a = -amount;
    exact(
        grid(3, vec![0.0, a, 0.0, a, 1.0 + 4.0 * amount, a, 0.0, a, 0.0]),
        1.0,
        0.0,
    )
}

/// The derivative across (`across`) or down, with `smooth` the other way: `[1, 2, 1]` is
/// Sobel and `[1, 1, 1]` Prewitt. On middle gray, so both directions of change show.
fn derivative(smooth: [f32; 3], across: bool) -> Convolution {
    let d = [-1.0, 0.0, 1.0];
    let w: Vec<f32> = (0..3)
        .flat_map(|y| {
            (0..3).map(move |x| {
                if across {
                    smooth[y] * d[x]
                } else {
                    d[y] * smooth[x]
                }
            })
        })
        .collect();
    let scale: f32 = smooth.iter().sum::<f32>() * 2.0;
    exact(grid(3, w), scale, 128.0)
}

/// Sobel: where the picture changes across (`across`) or down.
#[must_use]
pub fn sobel(across: bool) -> Convolution {
    derivative([1.0, 2.0, 1.0], across)
}

/// Prewitt: where the picture changes across (`across`) or down.
#[must_use]
pub fn prewitt(across: bool) -> Convolution {
    derivative([1.0, 1.0, 1.0], across)
}

/// The Laplacian against the 4 neighbours, or all 8 with `eight`.
#[must_use]
pub fn laplacian(eight: bool) -> Convolution {
    let w = if eight {
        vec![-1.0, -1.0, -1.0, -1.0, 8.0, -1.0, -1.0, -1.0, -1.0]
    } else {
        vec![0.0, -1.0, 0.0, -1.0, 4.0, -1.0, 0.0, -1.0, 0.0]
    };
    exact(grid(3, w), 1.0, 0.0)
}

/// Edges along rows (`horizontal`) or columns: the middle line against the two beside it.
#[must_use]
pub fn line_edges(horizontal: bool) -> Convolution {
    let w: Vec<f32> = (0..3)
        .flat_map(|y| {
            (0..3).map(move |x| {
                if (if horizontal { y } else { x }) == 1 {
                    2.0
                } else {
                    -1.0
                }
            })
        })
        .collect();
    exact(grid(3, w), 1.0, 0.0)
}

/// Emboss lit from `degrees` (from across, counterclockwise).
#[must_use]
pub fn emboss(degrees: f32) -> Convolution {
    let (c, s) = (degrees.to_radians().cos(), degrees.to_radians().sin());
    let w: Vec<f32> = (-1..=1)
        .flat_map(|y: i32| {
            (-1..=1).map(move |x: i32| {
                let along = x as f32 * c - y as f32 * s;
                if (x, y) == (0, 0) { 1.0 } else { along }
            })
        })
        .collect();
    exact(grid(3, w), 1.0, 0.0)
}

/// Dark edges on white.
#[must_use]
pub fn outline() -> Convolution {
    exact(
        grid(3, vec![1.0, 1.0, 1.0, 1.0, -8.0, 1.0, 1.0, 1.0, 1.0]),
        1.0,
        255.0,
    )
}

/// `brightness` added (-255 to 255) after the contrast `factor` (1 changes nothing)
/// around middle gray.
#[must_use]
pub fn brightness_contrast(brightness: f32, factor: f32) -> Convolution {
    exact(
        grid(1, vec![factor]),
        1.0,
        brightness + 128.0 * (1.0 - factor),
    )
}

/// The library, by name, in menu order.
#[must_use]
pub fn library() -> Vec<(&'static str, Convolution)> {
    vec![
        ("box blur 3", box_blur(3)),
        ("box blur 5", box_blur(5)),
        ("box blur 9", box_blur(9)),
        ("gaussian blur 1", gaussian(1)),
        ("gaussian blur 2", gaussian(2)),
        ("gaussian blur 4", gaussian(4)),
        ("gaussian blur 8", gaussian(8)),
        ("motion blur across", directional(9, 0.0)),
        ("motion blur down", directional(9, 90.0)),
        ("motion blur diagonal", directional(9, 45.0)),
        ("sharpen", sharpen(1.0)),
        ("sharpen more", sharpen(2.0)),
        ("sobel across", sobel(true)),
        ("sobel down", sobel(false)),
        ("prewitt across", prewitt(true)),
        ("prewitt down", prewitt(false)),
        ("laplacian 4", laplacian(false)),
        ("edges", laplacian(true)),
        ("edges along rows", line_edges(true)),
        ("edges along columns", line_edges(false)),
        ("emboss", emboss(135.0)),
        ("outline", outline()),
        ("more contrast", brightness_contrast(0.0, 1.5)),
        ("brighter", brightness_contrast(40.0, 1.0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::convolve::convolve;
    use xd_art_doc::color::{ColorMode, pack, unpack};
    use xd_art_doc::image::Image;

    fn flat(c: [u8; 4]) -> Image {
        let mut img = Image::new(12, 12, ColorMode::Rgba).unwrap();
        img.fill(pack(c));
        img
    }

    #[test]
    fn blurs_and_sharpening_keep_flat_areas() {
        let gray = flat([90, 150, 30, 255]);
        for (name, c) in library() {
            let out = convolve(&gray, &c);
            let keeps = name.contains("blur") || name.starts_with("sharpen");
            if keeps {
                assert_eq!(out.bytes(), gray.bytes(), "{name}");
            }
        }
    }

    #[test]
    fn edge_kernels_find_nothing_on_flat_areas() {
        let gray = flat([90, 90, 90, 255]);
        for (name, want) in [
            ("sobel across", 128),
            ("prewitt down", 128),
            ("laplacian 4", 0),
            ("edges", 0),
            ("edges along rows", 0),
            ("outline", 255),
            ("emboss", 90),
        ] {
            let c = library().into_iter().find(|(n, _)| *n == name).unwrap().1;
            let out = convolve(&gray, &c);
            assert_eq!(unpack(out.at(5, 5))[0], want, "{name}");
        }
    }

    #[test]
    fn gaussians_peak_in_the_middle_and_are_even() {
        for r in [1, 2, 4, 8, 40] {
            let w = gaussian_weights(r);
            let n = w.len();
            assert_eq!(n % 2, 1);
            assert!(
                w.iter()
                    .zip(w.iter().rev())
                    .all(|(a, b)| (a - b).abs() < 1e-6)
            );
            assert!(w.windows(2).take(n / 2).all(|p| p[0] < p[1]), "{r}");
        }
    }

    #[test]
    fn a_directional_blur_lies_on_its_line() {
        let (_, _, across) = directional(5, 0.0).kernel.as_grid();
        assert_eq!(&across[10..15], &[1.0; 5]);
        assert_eq!(across.iter().sum::<f32>(), 5.0);
        let (_, _, diag) = directional(3, 45.0).kernel.as_grid();
        assert_eq!(diag, [0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn contrast_keeps_middle_gray() {
        let mid = flat([128, 128, 128, 255]);
        assert_eq!(
            convolve(&mid, &brightness_contrast(0.0, 2.0)).bytes(),
            mid.bytes()
        );
        let out = convolve(&mid, &brightness_contrast(20.0, 1.0));
        assert_eq!(unpack(out.at(0, 0)), [148, 148, 148, 255]);
    }
}
