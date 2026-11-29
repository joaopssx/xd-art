//! Noise for generators: seeded, smooth and the same on every machine.
//!
//! [`simplex`] is gradient noise on a simplex lattice in two to four dimensions,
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
pub mod simplex;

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
