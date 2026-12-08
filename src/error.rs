//! The crate's error type.

use thiserror::Error as ThisError;

/// Why a body could not be read.
#[derive(Debug, Clone, PartialEq, Eq, ThisError)]
#[non_exhaustive]
pub enum Error {
    /// The body is not well-formed XML, or it has a document type declaration, which is
    /// refused rather than expanded.
    #[error("not xml: {0}")]
    Xml(String),
    /// The XML is not a `DAV:multistatus`: a sign-in page, say, or an error body.
    #[error("not a multistatus")]
    NotMultistatus,
    /// The XML is not a `DAV:error` body.
    #[error("not a dav error body")]
    NotDavError,
    /// A name is not in the `{namespace}local` form.
    #[error("invalid name: {0}")]
    InvalidName(String),
}
