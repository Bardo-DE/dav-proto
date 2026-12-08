//! The crate's error type.

use std::fmt;
use thiserror::Error as ThisError;

/// Why a body, a name or a value could not be read.
#[derive(Debug, Clone, PartialEq, Eq, ThisError)]
#[non_exhaustive]
pub enum Error {
    /// The body is not XML this crate will read: it is not well-formed, it has a document type
    /// declaration (refused rather than expanded), it nests elements too deeply, or it is not
    /// UTF-8. The source says which.
    #[error("not readable xml")]
    Xml(#[source] XmlError),
    /// The XML is not a `DAV:multistatus`: a sign-in page, say, or an error body.
    #[error("not a multistatus")]
    NotMultistatus,
    /// The XML is not a `DAV:error` body.
    #[error("not a DAV:error body")]
    NotErrorBody,
    /// A name is not in the `{namespace}local` form.
    #[error("invalid name: {0}")]
    InvalidName(String),
    /// A time is not an iCalendar UTC time such as `20060104T000000Z`, or is not a real time.
    #[error("invalid iCalendar UTC time: {0}")]
    InvalidDateTime(String),
    /// A name is not an iCalendar component this crate knows.
    #[error("unknown component: {0}")]
    UnknownComponent(String),
    /// A name is not a collation this crate knows.
    #[error("unknown collation: {0}")]
    UnknownCollation(String),
}

/// Why XML could not be read, as the [source](std::error::Error::source) of [`Error::Xml`].
///
/// It only describes the problem. The XML parser behind this crate is not part of its API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlError {
    message: String,
}

impl XmlError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        XmlError {
            message: message.into(),
        }
    }
}

impl fmt::Display for XmlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for XmlError {}
