//! The crate error type.

use std::fmt;

/// Shorthand for results returned by this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while drawing.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The document refused the change.
    Doc(xd_art_doc::Error),
    /// The target layer is locked or is not an image layer.
    NotDrawable,
    /// The operation would make this many layers, more than its limit.
    TooMany(usize),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Doc(e) => e.fmt(f),
            Self::NotDrawable => f.write_str("the layer cannot be drawn on"),
            Self::TooMany(n) => write!(f, "that would make {n} layers, more than the limit"),
        }
    }
}

impl std::error::Error for Error {}

impl From<xd_art_doc::Error> for Error {
    fn from(e: xd_art_doc::Error) -> Self {
        Self::Doc(e)
    }
}
