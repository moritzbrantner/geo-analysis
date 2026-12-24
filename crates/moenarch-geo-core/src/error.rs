//! Error type shared by the geo crates.

use std::fmt;

/// Error type for geospatial domain validation and local data access.
#[derive(Debug)]
pub enum GeoError {
    /// Caller supplied invalid geospatial input.
    InvalidArgument(String),
    /// Source data could not be parsed or read as valid geospatial input.
    Source(String),
    /// Underlying filesystem I/O failed.
    Io(std::io::Error),
}

impl GeoError {
    /// Creates an invalid-argument error.
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self::InvalidArgument(message.into())
    }

    /// Creates a source-data error.
    pub fn source(message: impl Into<String>) -> Self {
        Self::Source(message.into())
    }
}

impl fmt::Display for GeoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArgument(message) => write!(formatter, "invalid argument: {message}"),
            Self::Source(message) => write!(formatter, "source error: {message}"),
            Self::Io(error) => write!(formatter, "I/O error: {error}"),
        }
    }
}

impl std::error::Error for GeoError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::InvalidArgument(_) | Self::Source(_) => None,
        }
    }
}

impl From<std::io::Error> for GeoError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Geo crate result type.
pub type Result<T> = std::result::Result<T, GeoError>;

pub(crate) fn invalid_argument(message: impl Into<String>) -> GeoError {
    GeoError::invalid_argument(message)
}
