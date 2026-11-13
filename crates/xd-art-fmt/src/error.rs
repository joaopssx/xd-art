//! The crate error type.

use std::fmt;

/// Shorthand for results returned by this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything that can go wrong while reading or writing a file.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The file could not be read or written.
    Io(std::io::Error),
    /// The file is not in the expected format, or is damaged.
    Format(String),
    /// The file asks for more memory than the configured limit.
    TooLarge,
    /// The file was written by a newer version of xd-art.
    Version(u16),
    /// The document refused the data.
    Doc(xd_art_doc::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Format(why) => write!(f, "bad file: {why}"),
            Self::TooLarge => f.write_str("file is larger than the memory limit"),
            Self::Version(v) => write!(f, "file version {v} is newer than this program reads"),
            Self::Doc(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<xd_art_doc::Error> for Error {
    fn from(e: xd_art_doc::Error) -> Self {
        Self::Doc(e)
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<xd_art_paint::Error> for Error {
    fn from(e: xd_art_paint::Error) -> Self {
        match e {
            xd_art_paint::Error::Doc(d) => Self::Doc(d),
            other => Self::Format(other.to_string()),
        }
    }
}

impl From<xd_art_core::Error> for Error {
    fn from(e: xd_art_core::Error) -> Self {
        Self::Format(e.to_string())
    }
}
