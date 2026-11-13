//! Drawing and compositing for xd-art Studio.
//!
//! Everything here works on an `xd-art-doc` sprite and knows nothing about windows:
//! rasterizing lines and shapes, filling, inks, symmetry, transforms, and compositing
//! layers into one image with blend modes and onion skin.

#![warn(clippy::pedantic)]

pub mod error;

pub use error::{Error, Result};
