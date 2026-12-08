//! WebDAV, CalDAV and CardDAV without the I/O: build requests, read replies, and send them
//! with any HTTP client.
//!
//! This crate never opens a socket. Builders such as [`Propfind`] or [`Put`] give you a
//! [`Request`] (method, path, headers, body), and types such as [`Multistatus`] and
//! [`SyncReport`] read the reply text. That keeps it usable with `reqwest`, `ureq`, `hyper`,
//! or a test double.
//!
//! # Quick start
//!
//! Ask an address book what changed since the last sync, using `reqwest` (with this crate's
//! `http` feature):
//!
//! ```ignore
//! use dav_proto::{PropName, SyncCollection, SyncReport};
//!
//! let request = SyncCollection::new("https://dav.example.com/books/ada/")
//!     .token(saved_token)
//!     .prop(PropName::GETETAG)
//!     .build();
//!
//! let request = http::Request::try_from(request)?;
//! let response = reqwest::blocking::Client::new()
//!     .execute(request.try_into()?)?; // add your credentials here
//! let report: SyncReport = response.text()?.parse()?;
//! ```
//!
//! The same round trip with no client at all, on a canned reply:
//!
//! ```
//! use dav_proto::{PropName, SyncChange, SyncCollection, SyncEnd, SyncReport};
//!
//! // 1. Build the request.
//! let request = SyncCollection::new("/books/ada/")
//!     .token("tok-1")
//!     .prop(PropName::GETETAG)
//!     .build();
//! assert_eq!(request.method(), "REPORT");
//! assert_eq!(request.header("Depth"), Some("0"));
//!
//! // 2. Send `request.method()`, `request.path()`, `request.headers()` and
//! //    `request.body()` with your HTTP client. It answers `207` with a body like this:
//! let body = r#"<d:multistatus xmlns:d="DAV:">
//!   <d:response>
//!     <d:href>/books/ada/lovelace.vcf</d:href>
//!     <d:propstat>
//!       <d:prop><d:getetag>"e2"</d:getetag></d:prop>
//!       <d:status>HTTP/1.1 200 OK</d:status>
//!     </d:propstat>
//!   </d:response>
//!   <d:response>
//!     <d:href>/books/ada/babbage.vcf</d:href>
//!     <d:status>HTTP/1.1 404 Not Found</d:status>
//!   </d:response>
//!   <d:sync-token>tok-2</d:sync-token>
//! </d:multistatus>"#;
//!
//! // 3. Read the reply.
//! let report: SyncReport = body.parse()?;
//! for change in &report.changes {
//!     match change {
//!         SyncChange::Changed { href, etag } => println!("fetch {href} ({etag:?})"),
//!         SyncChange::Removed { href } => println!("delete {href}"),
//!     }
//! }
//! assert_eq!(report.end, SyncEnd::Complete("tok-2".into()));
//! # Ok::<(), dav_proto::Error>(())
//! ```
//!
//! # What's in the box
//!
//! | To do this | Use |
//! | --- | --- |
//! | Read properties | [`Propfind`] |
//! | List what changed since last time | [`SyncCollection`], read with [`SyncReport`] |
//! | Fetch named cards or events | [`Multiget`] |
//! | Search a calendar or address book | [`caldav::CalendarQuery`], [`carddav::AddressbookQuery`] |
//! | Create, replace or delete | [`Put`], [`Delete`], read with [`Written`] |
//! | Make a calendar or address book | [`caldav::MakeCalendar`], [`carddav::MakeAddressBook`] |
//! | Read any `207` reply | [`Multistatus`] |
//! | Read calendar or address book properties | [`caldav::Props`], [`carddav::Props`] |
//! | Learn why a request was refused | [`DavError`] |
//! | Read a quota | [`Quota`] |
//! | Find an account's calendars and address books | `discover::Walk` (feature `discover`) |
//!
//! Property names are [`PropName`] values, with constants for the common ones
//! ([`PropName::GETETAG`]) and the namespaces in [`ns`].
//!
//! # Safe writes
//!
//! A [`Put`] can say what it expects: [`create_only`](Put::create_only) never replaces
//! another client's resource, and [`if_match`](Put::if_match) replaces only the version you
//! read. When someone got there first, the reply is [`Outcome::PreconditionFailed`] and nothing
//! was overwritten.
//!
//! # Features
//!
//! | Feature | Default | Adds |
//! | --- | --- | --- |
//! | `http` | no | `TryFrom<Request>` for `http::Request<String>`, and `Written` and `Outcome` from `http` replies |
//! | `discover` | no | the `discover` module (implies `http`) |
//!
//! # Minimum supported Rust version
//!
//! Rust 1.88. Raising it is a minor release.
//!
//! # License
//!
//! Licensed under either of Apache License 2.0 or MIT, at your option.

#![warn(missing_docs)]

pub mod caldav;
pub mod carddav;
mod dav_error;
#[cfg(feature = "discover")]
pub mod discover;
mod error;
mod etag;
#[cfg(feature = "http")]
mod interop;
mod multistatus;
mod name;
mod quota;
mod reply;
mod request;
mod resource;
mod sync;
mod xml;

pub use dav_error::{DavError, Violation};
pub use error::Error;
pub use etag::ETag;
pub use multistatus::{Element, Multistatus, Prop, PropStatus, Response};
pub use name::{PropName, ns};
pub use quota::Quota;
pub use reply::{Outcome, Written};
pub use request::{Delete, Depth, Multiget, Propfind, Put, Request, SyncCollection, SyncLevel};
pub use resource::Resource;
pub use sync::{SyncChange, SyncEnd, SyncReport};
