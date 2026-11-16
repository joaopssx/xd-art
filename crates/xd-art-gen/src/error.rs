//! The crate error type.

use std::fmt;

/// Shorthand for results returned by this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while generating.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The engine failed.
    Engine(xd_art_core::Error),
    /// A parameter is outside its range.
    Invalid(&'static str),
    /// The work was cancelled.
    Cancelled,
    /// The document refused the result.
    Doc(xd_art_doc::Error),
    /// An outside program could not be run or reported a failure.
    Program(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(e) => e.fmt(f),
            Self::Invalid(what) => write!(f, "invalid {what}"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::Doc(e) => e.fmt(f),
            Self::Program(m) => write!(f, "generator program: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<xd_art_doc::Error> for Error {
    fn from(e: xd_art_doc::Error) -> Self {
        Self::Doc(e)
    }
}

impl From<xd_art_core::Error> for Error {
    fn from(e: xd_art_core::Error) -> Self {
        match e {
            xd_art_core::Error::Cancelled => Self::Cancelled,
            e => Self::Engine(e),
        }
    }
}
