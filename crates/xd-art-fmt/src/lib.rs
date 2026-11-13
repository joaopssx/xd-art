//! File formats of xd-art Studio.
//!
//! The `.xda` document format, PNG files and numbered sequences, GIF, sprite sheets with
//! their JSON, and palette files. Readers never panic on damaged input and never allocate
//! past a limit the caller sets.

#![warn(clippy::pedantic)]
// Pixel and file code converts between integer sizes on values whose range is checked
// first (lengths against the file, sides against the limits).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss
)]

pub mod container;
pub mod error;

pub use error::{Error, Result};
