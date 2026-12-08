# dav-proto

[![crates.io](https://img.shields.io/crates/v/dav-proto.svg)](https://crates.io/crates/dav-proto)
[![docs.rs](https://img.shields.io/docsrs/dav-proto)](https://docs.rs/dav-proto)
[![CI](https://github.com/Bardo-DE/dav-proto/actions/workflows/ci.yml/badge.svg)](https://github.com/Bardo-DE/dav-proto/actions/workflows/ci.yml)
[![MSRV 1.88](https://img.shields.io/badge/MSRV-1.88-blue.svg)](#minimum-supported-rust-version)
[![License](https://img.shields.io/crates/l/dav-proto.svg)](#license)

WebDAV, CalDAV and CardDAV without the I/O: build requests, read replies, and send them with
any HTTP client.

This crate never opens a socket. Builders such as `Propfind` or `Put` give you a `Request`
(method, URI, headers, body), and types such as `Multistatus` and `SyncReport` read the reply.
That keeps it usable with `reqwest`, `ureq`, `hyper`, or a test double.

```toml
[dependencies]
dav-proto = "0.1"
```

## Quick start

Ask an address book what changed since the last sync, using `reqwest` (with this crate's `http`
feature):

```rust,ignore
use dav_proto::{PropertyName, SyncCollection, SyncReport};

let request = SyncCollection::new("https://dav.example.com/books/ada/")
    .token(saved_token)
    .property(PropertyName::GETETAG)
    .build();

let request = http::Request::try_from(request)?;
let response = reqwest::blocking::Client::new()
    .execute(request.try_into()?)?; // add your credentials here
let report = SyncReport::from_bytes(&response.bytes()?)?;
```

The same round trip with no client at all, on a canned reply:

```rust
use dav_proto::{PropertyName, SyncChange, SyncCollection, SyncEnd, SyncReport};

fn main() -> Result<(), dav_proto::Error> {
    // 1. Build the request.
    let request = SyncCollection::new("/books/ada/")
        .token("tok-1")
        .property(PropertyName::GETETAG)
        .build();
    assert_eq!(request.method(), "REPORT");
    assert_eq!(request.header("Depth"), Some("0"));

    // 2. Send `request.method()`, `request.uri()`, `request.headers()` and
    //    `request.body()` with your HTTP client. It answers `207` with a body like this:
    let body = r#"<d:multistatus xmlns:d="DAV:">
      <d:response>
        <d:href>/books/ada/lovelace.vcf</d:href>
        <d:propstat>
          <d:prop><d:getetag>"e2"</d:getetag></d:prop>
          <d:status>HTTP/1.1 200 OK</d:status>
        </d:propstat>
      </d:response>
      <d:response>
        <d:href>/books/ada/babbage.vcf</d:href>
        <d:status>HTTP/1.1 404 Not Found</d:status>
      </d:response>
      <d:sync-token>tok-2</d:sync-token>
    </d:multistatus>"#;

    // 3. Read the reply.
    let report: SyncReport = body.parse()?;
    for change in &report.changes {
        match change {
            SyncChange::Changed { href, etag } => println!("fetch {href} ({etag:?})"),
            SyncChange::Removed { href } => println!("delete {href}"),
            SyncChange::Unreadable { href, status } => println!("retry {href} later ({status})"),
            _ => {}
        }
    }
    assert_eq!(report.end, SyncEnd::Complete("tok-2".into()));
    Ok(())
}
```

Two runnable examples, with canned replies and no network:
`cargo run --example sync_address_book` and `cargo run --example write_a_card`.

## What's in the box

| To do this | Use |
| --- | --- |
| Read properties | `Propfind` |
| List what changed since last time | `SyncCollection`, read with `SyncReport` |
| Fetch named cards or events | `Multiget` |
| Search a calendar or address book | `caldav::CalendarQuery`, `carddav::AddressBookQuery` |
| Create, replace or delete | `Put`, `Delete`, read with `WriteResponse` and `WriteStatus` |
| Make a calendar or address book | `caldav::MakeCalendar`, `carddav::CreateAddressBook` |
| Read any `207` reply | `Multistatus` |
| Read calendar or address book properties | `caldav::CalendarProperties`, `carddav::AddressBookProperties` |
| Learn why a request was refused | `ErrorBody` |
| Read a quota | `Quota` |
| Find an account's calendars and address books | `discovery::Discovery` (feature `discovery`) |

Property names are `PropertyName` values, with constants for the common ones
(`PropertyName::GETETAG`) and the namespaces in `ns`. Replies are read from text with
`str::parse`, or from the bytes your client gives you with `from_bytes`.

## Good to know

- **Servers differ; the reader does not care.** Elements are matched by namespace and local
  name, never by prefix, so `<d:href>`, `<D:href>` and `<href xmlns="DAV:">` are one element.
  A property carries the status of its `propstat`, so one the server could not return is
  marked, not lost.
- **Safe writes.** A `Put` can be `create_only()` (`If-None-Match: *`) or `if_match(etag)`.
  When someone got there first the reply is `WriteStatus::PreconditionFailed` and nothing was
  overwritten.
- **Safe on any server input.** No `unsafe`, and no panics: the library code denies
  `unwrap`, `expect`, `panic!` and indexing. A document type declaration is refused rather
  than expanded, and elements nested more than 64 deep are refused, each as `Error::Xml`.

## Features

| Feature | Default | Adds |
| --- | --- | --- |
| `http` | no | `TryFrom<Request>` for `http::Request<String>`, and `WriteResponse` from `http` replies |
| `discovery` | no | the `discovery` module (implies `http`) |

Both are optional and off by default. Without features the crate depends on `roxmltree` and
`thiserror` only. With `discovery`, `http::Uri` is part of this crate's public API (the
endpoint you give and every URL discovery finds are `Uri` values), so your `http` version must
match this crate's `http = "1"`.

## What is covered

| RFC | What |
| --- | ---- |
| [4918](https://www.rfc-editor.org/rfc/rfc4918) WebDAV | `PROPFIND`, `207 Multi-Status`, `DELETE`, `MKCOL`, the `DAV:error` body |
| [4791](https://www.rfc-editor.org/rfc/rfc4791) CalDAV | `MKCALENDAR`, `calendar-query` (time range, `expand`), `calendar-multiget`, `PUT` of iCalendar, home sets, component sets |
| [6352](https://www.rfc-editor.org/rfc/rfc6352) CardDAV | extended `MKCOL`, `addressbook-query`, `addressbook-multiget`, `PUT` of vCard, home sets |
| [5689](https://www.rfc-editor.org/rfc/rfc5689) | extended `MKCOL` |
| [6578](https://www.rfc-editor.org/rfc/rfc6578) | `sync-collection`, removals, truncation, `valid-sync-token` |
| [4331](https://www.rfc-editor.org/rfc/rfc4331) | quota properties |
| [5397](https://www.rfc-editor.org/rfc/rfc5397) | `current-user-principal` |
| [9110](https://www.rfc-editor.org/rfc/rfc9110) | `If-Match` and `If-None-Match` on writes, `412` |

Also read: Apple's `calendar-color` and the `CalendarServer` `getctag`, which Nextcloud, iCloud,
Radicale and others serve.

## Not covered yet

- Scheduling ([RFC 6638](https://www.rfc-editor.org/rfc/rfc6638)): only the inbox and outbox
  properties and resource types are read.
- Access control ([RFC 3744](https://www.rfc-editor.org/rfc/rfc3744)).
- `LOCK` and `UNLOCK`, `PROPPATCH`, `COPY` and `MOVE`, and `free-busy-query`.

## Minimum supported Rust version

Rust 1.88, tested in CI. Raising it is a minor release.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/Bardo-DE/dav-proto/blob/master/LICENSE-APACHE))
- MIT license ([LICENSE-MIT](https://github.com/Bardo-DE/dav-proto/blob/master/LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this crate by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
