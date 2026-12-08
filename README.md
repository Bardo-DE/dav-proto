# dav-proto

[![crates.io](https://img.shields.io/crates/v/dav-proto.svg)](https://crates.io/crates/dav-proto)
[![docs.rs](https://img.shields.io/docsrs/dav-proto)](https://docs.rs/dav-proto)
[![CI](https://github.com/Bardo-DE/dav-proto/actions/workflows/ci.yml/badge.svg)](https://github.com/Bardo-DE/dav-proto/actions/workflows/ci.yml)
[![MSRV 1.88](https://img.shields.io/badge/MSRV-1.88-blue.svg)](https://github.com/Bardo-DE/dav-proto)
[![License](https://img.shields.io/crates/l/dav-proto.svg)](#license)

WebDAV, CalDAV and CardDAV without the I/O. Build a request, send it with any HTTP client,
read the reply.

```toml
[dependencies]
dav-proto = "0.1"
```

## Example

```rust
use dav_proto::{PropertyName, SyncChange, SyncCollection, SyncReport};

let request = SyncCollection::new("/books/ada/")
    .token("tok-1")
    .property(PropertyName::GETETAG)
    .build();
// Send request.method(), .uri(), .headers() and .body() with your client, then:
let reply = br#"<multistatus xmlns="DAV:"><sync-token>tok-2</sync-token></multistatus>"#;

let report = SyncReport::from_bytes(reply)?;
for change in &report.changes {
    if let SyncChange::Changed { href, .. } = change {
        println!("fetch {href}");
    }
}
# Ok::<(), dav_proto::Error>(())
```

More in [`examples/`](https://github.com/Bardo-DE/dav-proto/tree/master/examples).

## What's in it

| To | Use |
| --- | --- |
| Read properties | `Propfind`, `Multistatus` |
| Sync changes | `SyncCollection`, `SyncReport` |
| Fetch or search | `Multiget`, `caldav::CalendarQuery`, `carddav::AddressBookQuery` |
| Write | `Put`, `Delete`, `WriteResponse` |
| Create collections | `caldav::MakeCalendar`, `carddav::CreateAddressBook` |
| Find calendars and address books | `discovery::Discovery` |

Writes can be conditional (`if_match`, `create_only`), so a concurrent edit is reported, not
overwritten. Server XML is matched by namespace, never by prefix; DOCTYPE and deep nesting are
refused, and the library has no `unsafe` and no panics.

## Features

- `http`: convert to and from `http` types.
- `discovery`: account discovery; implies `http`, and exposes `http::Uri`.

Both are off by default; without them the only dependencies are `roxmltree` and `thiserror`.

## Standards

WebDAV ([RFC 4918](https://www.rfc-editor.org/rfc/rfc4918)),
CalDAV ([4791](https://www.rfc-editor.org/rfc/rfc4791)),
CardDAV ([6352](https://www.rfc-editor.org/rfc/rfc6352)),
extended MKCOL ([5689](https://www.rfc-editor.org/rfc/rfc5689)),
sync ([6578](https://www.rfc-editor.org/rfc/rfc6578)),
quota ([4331](https://www.rfc-editor.org/rfc/rfc4331)),
current principal ([5397](https://www.rfc-editor.org/rfc/rfc5397)).
Not yet: scheduling, ACL, locking, `PROPPATCH`, `COPY`/`MOVE`.

MSRV: Rust 1.88.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/Bardo-DE/dav-proto/blob/master/LICENSE-APACHE))
- MIT license ([LICENSE-MIT](https://github.com/Bardo-DE/dav-proto/blob/master/LICENSE-MIT))

at your option.
