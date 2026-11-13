//! File formats of xd-art Studio.
//!
//! The `.xda` document format, PNG files and numbered sequences, GIF, sprite sheets with
//! their JSON, and palette files. Readers never panic on damaged input and never allocate
//! past a limit the caller sets.

#![warn(clippy::pedantic)]

pub mod error;

pub use error::{Error, Result};
