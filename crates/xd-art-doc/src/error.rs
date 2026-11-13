//! The crate error type.

use std::fmt;

/// Shorthand for results returned by this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong when changing a document.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// A width or height is zero or above the limit.
    Size {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
        /// Largest side allowed.
        limit: u32,
    },
    /// A layer id that is not in the document.
    NoLayer(u32),
    /// A frame index past the last frame.
    NoFrame(usize),
    /// A value outside its valid range.
    Invalid(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size {
                width,
                height,
                limit,
            } => write!(f, "size {width}x{height} is not between 1 and {limit}"),
            Self::NoLayer(id) => write!(f, "no layer with id {id}"),
            Self::NoFrame(i) => write!(f, "no frame {i}"),
            Self::Invalid(what) => write!(f, "invalid {what}"),
        }
    }
}

impl std::error::Error for Error {}
