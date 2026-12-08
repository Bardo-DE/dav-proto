# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-09

First release.

### Added

- Requests: one `Request` value (method, URI, headers, body) for every call, made by small
  builders. `Propfind`, `SyncCollection`, `Multiget`, `Put` (`create_only`, `if_match`),
  `Delete`, `caldav::CalendarQuery`, `caldav::MakeCalendar` (`MKCALENDAR`),
  `carddav::AddressBookQuery` and `carddav::CreateAddressBook` (extended `MKCOL`). They set
  `Content-Type` and `Depth` themselves. `if_match` takes an `Option<ETag>`, and a missing or
  blank etag makes the write unconditional.
- `PropertyName`, a namespace-qualified name with constants (`PropertyName::GETETAG`), Clark
  notation (`{DAV:}getetag`) for `Display` and `FromStr`, and the namespaces in `ns`,
  including Apple's `calendar-color` and the `CalendarServer` `getctag`.
- Replies: `Multistatus` (`FromStr`, `TryFrom<&str>`, `Multistatus::from_bytes`,
  `IntoIterator`), matched by namespace and never by prefix, with each property's `propstat`
  status (`PropertyStatus`) and the kinds in `resourcetype` (`ResourceType`). The same readers
  take bytes for `SyncReport`, `ErrorBody` and `Quota`.
- `SyncReport` with `SyncChange` (changed, removed on 404, unreadable on any other failing
  row), `SyncEnd` (complete, truncated on 507, no token) and `SyncToken`;
  `SyncReport::is_invalid_token` and `ErrorBody::is_invalid_sync_token` for RFC 6578
  `valid-sync-token`.
- `ErrorBody` and `Precondition` for `DAV:error` bodies, including `no-uid-conflict` with the
  conflicting href. `Quota` (RFC 4331).
- `caldav::CalendarProperties` and `carddav::AddressBookProperties`, typed views of one
  response (`From<&Response>`), `caldav::Component`, `caldav::UtcDateTime` (a checked
  iCalendar UTC time for `CalendarQuery::time_range` and `expand`), `carddav::TextMatch`,
  `carddav::Collation` and `carddav::Test`.
- `ETag` (equality only, no order), used by sync changes, properties and writes.
- `WriteStatus` (`for_put`, `for_delete`, `is_success`, `is_retryable`) and `WriteResponse`
  for the reply to a write.
- Safe on any server input: no `unsafe`, library code denies `unwrap`, `expect`, `panic!` and
  indexing, a document type declaration is refused rather than expanded, and elements nested
  more than 64 deep are refused. Bytes that are not UTF-8 are an error. `Error::Xml` carries
  a source that describes the problem without exposing the XML parser.
- Public output types and error enums are `#[non_exhaustive]`; all public types are `Send` and
  `Sync`.
- Feature `http` (optional, not default): `TryFrom<Request>` for `http::Request<String>`, and
  `WriteResponse` from `http::Response`.
- Feature `discovery` (optional, not default; implies `http` and makes `http::Uri` part of the
  public API): `discovery::Discovery`, a sans-I/O state machine that finds the principal, home
  sets and collections. Drive it with `poll` (`Step::Send`, `Step::Redirect`, `Step::Done`)
  and `handle_response`. Redirects are the caller's decision (`handle_redirect`, `follow`,
  `stop`); `Origin` keeps hrefs on the endpoint's origin by default. Errors tell 401
  (`Unauthorized`) from 403 (`Forbidden`) and end discovery with what was found so far.
  `Multistatus::current_user_principal`, `home_sets` and `collection_hrefs` read the pieces.
- Fixtures from the RFCs' own examples (RFC 4791, 6352, 6578, 4918) and recorded Nextcloud and
  Fastmail replies, and two runnable examples.
