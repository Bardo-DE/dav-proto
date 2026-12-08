# dav-proto

[![crates.io](https://img.shields.io/crates/v/dav-proto.svg)](https://crates.io/crates/dav-proto)
[![docs.rs](https://img.shields.io/docsrs/dav-proto)](https://docs.rs/dav-proto)
[![CI](https://github.com/Bardo-DE/dav-proto/actions/workflows/ci.yml/badge.svg)](https://github.com/Bardo-DE/dav-proto/actions/workflows/ci.yml)
[![MSRV 1.85](https://img.shields.io/badge/MSRV-1.85-blue.svg)](#minimum-supported-rust-version)
[![License](https://img.shields.io/crates/l/dav-proto.svg)](#license)

WebDAV, CalDAV and CardDAV as text, with no I/O.

Request bodies are built as `String`s, replies are read from `&str`, and a write is a value (a
method, a path, headers, a body) for whatever HTTP client you have. Nothing here opens a socket,
reads a clock or starts a runtime.

- **Sans-I/O.** The same code works under `reqwest`, `ureq`, `hyper`, a test double or a recorded
  file. The tests in this crate run on recorded and RFC example bodies, with no network.
- **Servers differ; the reader does not care.** Elements are matched by namespace and local name,
  never by prefix, so `<d:href>`, `<D:href>` and `<href xmlns="DAV:">` are one element. A property
  carries the status of its `propstat`, so one the server could not return is marked, not lost.
- **Safe writes.** A `PUT` is conditional by construction: create only (`If-None-Match: *`), or
  only if the etag is still the one you read (`If-Match`). A write another client got to first
  comes back as `PreconditionFailed` and overwrites nothing.
- **No panics on server input**, no `unsafe`; a document type declaration is refused rather than
  expanded.

## Usage

```toml
[dependencies]
dav-proto = "0.1"
```

Writing a card back, and reading how it went:

```rust
use dav_proto::write::{self, ObjectKind};
use dav_proto::{Condition, Outcome, Written};

let request = write::put(
    "/dav/addressbooks/ada/default/ada.vcf",
    ObjectKind::Addressbook,
    "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada Lovelace\r\nEND:VCARD\r\n",
    &Condition::from_etag("\"e1\""),
);
assert_eq!(request.method, "PUT");
assert_eq!(request.header("If-Match"), Some("\"e1\""));
// Send `request.method`, `request.path`, `request.headers` and `request.body` with your client,
// then hand the status and the headers back:
let reply = Written::read(204, [("ETag", "\"e2\"")]);
assert_eq!(reply.outcome, Outcome::Updated);
assert_eq!(reply.etag.as_deref(), Some("\"e2\""));
// A 412 is somebody else's change: read the card again, merge, send again.
assert_eq!(Written::read(412, [("Date", "now")]).outcome, Outcome::PreconditionFailed);
```

Listing what changed since the last sync (RFC 6578):

```rust
use dav_proto::names::GETETAG;
use dav_proto::{SyncChange, SyncEnd, SyncLevel, parse_multistatus, parse_sync_collection, sync_collection};

// The REPORT body to send with `Depth: 0`; an empty token asks for everything.
let body = sync_collection("", SyncLevel::One, &[GETETAG]);
assert!(body.contains("<d:sync-level>1</d:sync-level>"));

let reply = r#"<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/book/a.vcf</d:href>
    <d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:response><d:href>/book/b.vcf</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>
  <d:sync-token>tok-2</d:sync-token>
</d:multistatus>"#;
let changes = parse_sync_collection(&parse_multistatus(reply)?);
assert_eq!(
    changes.changes,
    [
        SyncChange::Changed { href: "/book/a.vcf".into(), etag: "\"e1\"".into() },
        SyncChange::Removed { href: "/book/b.vcf".into() },
    ]
);
assert_eq!(changes.end, SyncEnd::Complete("tok-2".into()));
# Ok::<(), dav_proto::Error>(())
```

The query reports take plain structs: `calendar_query` for the events or tasks in a time range
(optionally expanded), `addressbook_query` for cards by a text match on their properties.

## Features

| Feature    | Default | What it adds                                                                                  |
| ---------- | ------- | --------------------------------------------------------------------------------------------- |
| `http`     | no      | The requests as `http::Request<String>` (`http` module) and `Vec<u8>` (`http::bytes`), and the reply read from an `http::Response`. |
| `discover` | no      | `discover::Walk`: principal, home sets and collections found by a state machine over the requests (implies `http`). |

Without features the crate depends on `roxmltree` and `thiserror` only.

## What is covered

| RFC | What |
| --- | ---- |
| [4918](https://www.rfc-editor.org/rfc/rfc4918) WebDAV | `PROPFIND`, `207 Multi-Status`, `DELETE`, `MKCOL`, the `DAV:error` precondition body |
| [4791](https://www.rfc-editor.org/rfc/rfc4791) CalDAV | `MKCALENDAR`, `calendar-query` (time range, `expand`), `calendar-multiget`, `PUT` of iCalendar, home sets, component sets, preconditions |
| [6352](https://www.rfc-editor.org/rfc/rfc6352) CardDAV | extended `MKCOL`, `addressbook-query`, `addressbook-multiget`, `PUT` of vCard, home sets, preconditions |
| [5689](https://www.rfc-editor.org/rfc/rfc5689) | extended `MKCOL` |
| [6578](https://www.rfc-editor.org/rfc/rfc6578) | `sync-collection`, removals, truncation, `valid-sync-token` |
| [4331](https://www.rfc-editor.org/rfc/rfc4331) | quota properties |
| [5397](https://www.rfc-editor.org/rfc/rfc5397) | `current-user-principal` |
| [9110](https://www.rfc-editor.org/rfc/rfc9110) | `If-Match` and `If-None-Match` on writes, `412` |

Also read: Apple's `calendar-color` and the `CalendarServer` `getctag`, which Nextcloud, iCloud,
Radicale and others serve.

## What is not covered yet

- Scheduling ([RFC 6638](https://www.rfc-editor.org/rfc/rfc6638)): only the `schedule-inbox-URL`
  and `schedule-outbox-URL` properties and the inbox and outbox resource types are read; there is
  no free-busy or scheduling request.
- Access control ([RFC 3744](https://www.rfc-editor.org/rfc/rfc3744)).
- `LOCK` and `UNLOCK`.
- `free-busy-query` (RFC 4791 section 7.10), `PROPPATCH`, `COPY` and `MOVE`.

## Minimum supported Rust version

Rust 1.85 (the 2024 edition), tested in CI. Raising it is a minor release.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
