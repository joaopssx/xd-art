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
// x, y, w, h, s (the sprite) are the natural names here.
#![allow(clippy::many_single_char_names)]

pub mod brushfile;
pub mod container;
pub mod error;
pub mod file;
pub mod fli;
pub mod formats;
pub mod gif;
pub mod gpl;
pub mod grid;
pub mod maskfile;
pub mod pack;
pub mod palette;
pub mod places;
pub mod png;
pub mod sheet;
pub mod split;
pub mod xda;

pub use error::{Error, Result};
