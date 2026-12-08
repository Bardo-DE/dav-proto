# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate follows
[Semantic Versioning](https://semver.org/).

## [0.1.0] - 2026-12-08

### Added

- `parse_multistatus`: a `207 Multi-Status` body (RFC 4918) as responses, each property with the
  status of its `propstat` and its child elements with their attributes (`Prop::children`,
  `Element`), matched by namespace and never by prefix; a document type
  declaration is refused.
- `propfind`, `sync_collection` and `multiget` request bodies, and `Depth`.
- `parse_sync_collection`: an RFC 6578 `sync-collection` reply, with removals (404), truncation
  (507) and the next token; `token_expired` for a `valid-sync-token` refusal.
- `quota`: RFC 4331 quota from a multistatus.
- `carddav::Props` and `caldav::Props`, typed views of one response's properties, the latter
  with Apple's `calendar-color`, the `CalendarServer` `getctag`, the supported component set, and
  the scheduling inbox and outbox URLs. `caldav::Component`.
- `write`: `put` (iCalendar or vCard, by `ObjectKind`), `delete`, `mkcol_addressbook` (extended
  `MKCOL`, RFC 5689 and RFC 6352) and `mkcalendar` (RFC 4791 section 5.3.1), as `Write` values
  for any HTTP client, each under a `Condition`: create only (`If-None-Match: *`), only if the
  etag is unchanged (`If-Match`), or unconditional.
- `Outcome` and `Written`: a write's status and `ETag` header as created, updated, deleted,
  precondition failed (412), not found, conflict, forbidden, or another status.
- `parse_error` and `Violation`: the `DAV:error` body of a refusal (RFC 4918 section 16) as the
  conditions it names, among them `valid-sync-token`, `no-uid-conflict` (with its href),
  `valid-calendar-data`, `valid-address-data`, `supported-calendar-component` and
  `max-resource-size`. `token_expired` reads its answer from it.
- `calendar_query` (RFC 4791 section 7.8, with a time range and `expand`) and `addressbook_query`
  (RFC 6352 section 8.6, with prop-filter text matches, collation, match type, negation and a
  limit) request bodies.
- Feature `http`: the requests as `http::Request<String>` (and `Vec<u8>` in `http::bytes`),
  `http::from_write`, and `http::written` for a reply.
- Feature `discover`: `discover::Walk`, the discovery of principal, home sets and collections
  as a state machine.
- Reply fixtures from the RFCs' own examples (RFC 4791, RFC 6352, RFC 6578, RFC 4918), and
  recorded Nextcloud and Fastmail replies.
