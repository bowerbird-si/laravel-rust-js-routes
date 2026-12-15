//! Error types for `laravel-rust-js-routes-core`.

use std::path::PathBuf;

/// Result type alias for `laravel-rust-js-routes-core`.
pub type Result<T> = std::result::Result<T, Error>;

/// Errors returned while filtering routes, rendering HTML/JS output, or writing files.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A CSP nonce contained characters that cannot safely appear in an HTML `nonce` attribute.
    #[error("invalid CSP nonce: {reason}")]
    InvalidNonce {
        /// Why the nonce was rejected.
        reason: String,
    },

    /// A base URL or override URL could not be parsed or resolved.
    #[error("invalid URL `{url}`: {reason}")]
    InvalidUrl {
        /// The rejected URL string.
        url: String,
        /// Why the URL was rejected.
        reason: String,
    },

    /// An output path failed validation (for example, path traversal outside the base directory).
    #[error("invalid output path `{}`: {reason}", path.display())]
    InvalidPath {
        /// The rejected path.
        path: PathBuf,
        /// Why the path was rejected.
        reason: String,
    },

    /// Reading or writing a generated file failed.
    #[error("I/O error at `{}`: {source}", path.display())]
    Io {
        /// The filesystem path involved.
        path: PathBuf,
        /// The underlying I/O error.
        #[source]
        source: std::io::Error,
    },

    /// Serializing route metadata to JSON failed.
    #[error("JSON serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),

    /// A custom output formatter returned an error.
    #[error("output formatter failed: {0}")]
    Formatter(String),
}
