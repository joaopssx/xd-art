//! Drawing and compositing for xd-art Studio.
//!
//! Everything here works on an `xd-art-doc` sprite and knows nothing about windows:
//! rasterizing lines and shapes, filling, inks, symmetry, transforms, and compositing
//! layers into one image with blend modes and onion skin.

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
// Blend formulas compare channels with their exact ends (0 and 1) on purpose.
#![allow(clippy::float_cmp)]

pub mod alpha;
pub mod blend;
pub mod brush;
pub mod compose;
pub mod coverage;
pub mod curve;
pub mod derived;
pub mod dirty;
pub mod error;
pub mod fill;
pub mod filter;
pub mod fonts;
pub mod gradfill;
pub mod gradient;
pub mod gradmap;
pub mod gradoutline;
pub mod ink;
pub mod iso;
pub mod jaggies;
pub mod labmix;
pub mod line;
pub mod normal;
pub mod onion;
pub mod palette_sort;
pub mod perspective;
pub mod pick;
pub mod polygon;
pub mod pressure;
pub mod profile;
pub mod rampbrush;
pub mod rampswap;
pub mod reduce;
pub mod repeats;
pub mod retouch;
pub mod scale;
pub mod select;
pub mod shadow;
pub mod shape;
pub mod smudge;
pub mod snap;
pub mod split;
pub mod spray;
pub mod stabilize;
pub mod stroke;
pub mod swatches;
pub mod symmetry;
pub mod text;
pub mod tiled;
pub mod timegrad;
pub mod transform;

pub use error::{Error, Result};
