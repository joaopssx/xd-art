//! Noise for generators: seeded, smooth and the same on every machine.
//!
//! [`simplex`] is gradient noise on a simplex lattice in two to four dimensions and
//! [`perlin`] on a square grid;
//! [`fractal`] adds octaves of it and [`field`] turns settings into a picture. [`fill`]
//! writes any noise into a buffer row by row
//! across threads.

// Noise math uses the names its formulas do (p, d, g, x, y, t), and its casts are
// between pixel and lattice coordinates, octave and level counts and table indexes,
// all small.
#![allow(
    clippy::many_single_char_names,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

pub mod field;
pub mod fractal;
pub mod perlin;
pub mod simplex;
pub mod sprite;

use xd_art_core::cancel::Cancel;

use crate::Result;

/// Writes `sample(x, y)` into every cell of `out`, `width` cells a row, split across
/// threads by rows; nothing is allocated per cell. Stops early when `cancel` is set.
///
/// # Errors
///
/// [`crate::Error::Cancelled`] when cancelled.
pub fn fill(
    out: &mut [f32],
    width: usize,
    cancel: &Cancel,
    sample: impl Fn(usize, usize) -> f32 + Sync + Send,
) -> Result<()> {
    // About sixty operations a cell for the 2D noise; the split only needs a rough cost.
    xd_art_core::par::rows(out, width, 64, cancel, |y, row| {
        for (x, v) in row.iter_mut().enumerate() {
            *v = sample(x, y);
        }
    })?;
    Ok(())
}

/// `v` from `-1..=1` to `0..=1`.
#[must_use]
pub fn unit(v: f64) -> f64 {
    f64::midpoint(v, 1.0).clamp(0.0, 1.0)
}

/// `v` from `-1..=1` to a gray level.
#[must_use]
pub fn gray(v: f64) -> u8 {
    (unit(v) * 255.0).round() as u8
}

/// The cosine and sine of `t` turns, from additions and multiplications only, so the
/// same `t` gives the same bits on every machine (the platform's `sin` and `cos` do not
/// promise that). Exact at whole and quarter turns; elsewhere within about 1e-16.
///
/// ```
/// use xd_art_gen::noise::circle;
///
/// assert_eq!(circle(0.0), (1.0, 0.0));
/// assert_eq!(circle(1.0), (1.0, 0.0));
/// let (c, s) = circle(0.125);
/// assert!((c - s).abs() < 1e-15);
/// ```
#[must_use]
pub fn circle(t: f64) -> (f64, f64) {
    let q4 = t.rem_euclid(1.0) * 4.0;
    let quarter = q4.floor();
    let r = q4 - quarter;
    // Within a quarter turn, the half nearer its start is worked out directly and the
    // other half from the cosine and sine of what is left, both under an eighth turn.
    let (c, s) = if r <= 0.5 {
        series(r * std::f64::consts::FRAC_PI_2)
    } else {
        let (c, s) = series((1.0 - r) * std::f64::consts::FRAC_PI_2);
        (s, c)
    };
    match quarter as u8 {
        0 => (c, s),
        1 => (-s, c),
        2 => (-c, -s),
        _ => (s, -c),
    }
}

/// Cosine and sine of `a`, `0..=pi/4`, from their power series; the terms left out are
/// below 1e-19 there.
fn series(a: f64) -> (f64, f64) {
    let a2 = a * a;
    let (mut c, mut s) = (1.0, a);
    let (mut tc, mut ts) = (1.0, a);
    for k in 1..=9 {
        let k = f64::from(k);
        tc *= -a2 / ((2.0 * k - 1.0) * (2.0 * k));
        ts *= -a2 / ((2.0 * k) * (2.0 * k + 1.0));
        c += tc;
        s += ts;
    }
    (c, s)
}

#[cfg(test)]
// Exact turns are meant to give exact values.
#[allow(clippy::float_cmp)]
mod tests {
    use super::*;

    #[test]
    fn the_circle_matches_the_platform_closely() {
        for i in 0..=1000 {
            let t = f64::from(i) / 1000.0 - 0.3;
            let (c, s) = circle(t);
            let a = t * std::f64::consts::TAU;
            assert!(
                (c - a.cos()).abs() < 1e-15 && (s - a.sin()).abs() < 1e-15,
                "{t}"
            );
        }
        assert_eq!(circle(0.25), (0.0, 1.0));
        assert_eq!(circle(0.5), (-1.0, 0.0));
        assert_eq!(circle(-0.25), (0.0, -1.0));
    }
}
