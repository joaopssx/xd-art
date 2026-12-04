//! The document model of xd-art Studio.
//!
//! A [`sprite`] holds everything about one drawing. Changes go through methods that keep
//! it consistent, and the ones that should be undoable are recorded in its [`history`].
//! Nothing here draws pixels (that is `xd-art-paint`) or touches files (`xd-art-fmt`).

#![warn(clippy::pedantic)]
// Pixel code converts between u8, u32, i32 and f32 all the time, on values whose range is
// known (channels, coordinates inside a sprite of at most a few thousand pixels a side).
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap
)]
// x, y, r, g, b, a are the natural names in image code.
#![allow(clippy::many_single_char_names, clippy::similar_names)]

pub mod canvas;
pub mod cel;
pub mod color;
pub mod derived;
pub mod error;
pub mod frame;
pub mod guide;
pub mod history;
pub mod image;
pub mod layer;
pub mod palette;
pub mod perspective;
pub mod reference;
pub mod selection;
pub mod slice;
pub mod sprite;
pub mod tag;

pub use error::{Error, Result};

#[cfg(test)]
mod props;
