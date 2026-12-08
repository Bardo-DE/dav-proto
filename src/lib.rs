#![doc = include_str!("../README.md")]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
#![warn(missing_docs)]

pub mod caldav;
pub mod carddav;
#[cfg(feature = "discovery")]
#[cfg_attr(docsrs, doc(cfg(feature = "discovery")))]
pub mod discovery;
mod error;
mod error_body;
mod etag;
mod home_set;
#[cfg(feature = "http")]
mod interop;
mod multistatus;
mod name;
mod quota;
mod request;
mod resource_type;
mod sync;
mod write;
mod xml;

pub use error::Error;
pub use error_body::{ErrorBody, Precondition};
pub use etag::ETag;
pub use home_set::HomeSetKind;
pub use multistatus::{Element, Multistatus, Property, PropertyStatus, Response};
pub use name::{PropertyName, ns};
pub use quota::Quota;
pub use request::{Delete, Depth, Multiget, Propfind, Put, Request, SyncCollection, SyncLevel};
pub use resource_type::ResourceType;
pub use sync::{SyncChange, SyncEnd, SyncReport, SyncToken};
pub use write::{WriteResponse, WriteStatus};
