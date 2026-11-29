//! Generators for xd-art Studio.
//!
//! A generator fills pixels from parameters: the conversion engine of xd-art (an image
//! in, pixel art out), palette builders and procedural patterns. Each one implements the
//! same small trait, which is also how programs outside xd-art can be plugged in.

#![warn(clippy::pedantic)]

pub mod convert;
pub mod effects;
pub mod error;
pub mod external;
pub mod frames;
pub mod generator;
pub mod live;
pub mod noise;
pub mod palettes;
pub mod procedural;
pub mod recipe;

pub use error::{Error, Result};
