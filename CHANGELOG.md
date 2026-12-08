# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-08

First release.

### Added

- Requests: one `Request` value (method, path, headers, body) for every call, made by small
  builders. `Propfind`, `SyncCollection`, `Multiget`, `Put` (`create_only`, `if_match`),
  `Delete`, `caldav::CalendarQuery`, `caldav::MakeCalendar`, `carddav::AddressbookQuery` and
  `carddav::MakeAddressBook`. They set `Content-Type` and `Depth` themselves.
- `PropName`, a namespace-qualified name with constants (`PropName::GETETAG`), Clark notation
  (`{DAV:}getetag`) for `Display` and `FromStr`, and the namespaces in `ns`.
- Replies: `Multistatus` (`FromStr`, `TryFrom<&str>`, `IntoIterator`), matched by namespace and
  never by prefix, with each property's `propstat` status. `SyncReport` (`FromStr`, or
  `Multistatus::sync_report`) with removals (404), truncation (507) and the next token, and
  `SyncReport::token_expired`. `DavError` and `Violation` for `DAV:error` bodies. `Quota`.
  A document type declaration is refused.
- `caldav::Props` and `carddav::Props`, typed views of one response, including Apple's
  `calendar-color` and the `CalendarServer` `getctag`. `Resource`, `caldav::Component`.
- `ETag`, used by sync changes, properties and writes.
- `Outcome` (`From<u16>`, `Outcome::from_delete`) and `Written` for the reply to a write.
- Feature `http`: `TryFrom<Request>` for `http::Request<String>`, and `Outcome` and `Written`
  from `http` types.
- Feature `discover`: `discover::Walk`, a state machine that finds the principal, home sets
  and collections: `while let Some(request) = walk.next_request() { walk.receive(status, body)?; }`.
- Fixtures from the RFCs' own examples (RFC 4791, 6352, 6578, 4918) and recorded Nextcloud and
  Fastmail replies, and two runnable examples.
