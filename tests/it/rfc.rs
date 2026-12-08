//! The reply bodies the RFCs print as their own examples, read with no network: each fixture's
//! first line names the section it is from.

use dav_proto::caldav;
use dav_proto::carddav;
use dav_proto::names::GETETAG;
use dav_proto::{
    Multistatus, PropStatus, SyncChange, SyncEnd, Violation, parse_error, parse_multistatus,
    parse_sync_collection, token_expired,
};

fn text(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn fixture(name: &str) -> Multistatus {
    parse_multistatus(&text(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn every_rfc_fixture_cites_its_section_on_the_first_line() {
    let dir = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        if let Some(rest) = name.strip_prefix("rfc") {
            let rfc = rest.split('-').next().unwrap();
            let first = text(&name).lines().next().unwrap().to_owned();
            assert!(
                first.starts_with(&format!("<!-- RFC {rfc} section ")),
                "{name}: {first}"
            );
            seen += 1;
        }
    }
    assert!(seen >= 10, "{seen}");
}

#[test]
fn rfc4791_7_8_1_a_time_range_query_reply() {
    let reply = fixture("rfc4791-7.8.1-calendar-query.xml");
    let hrefs: Vec<&str> = reply.responses.iter().map(|r| r.href.as_str()).collect();
    assert_eq!(
        hrefs,
        [
            "http://cal.example.com/bernard/work/abcd2.ics",
            "http://cal.example.com/bernard/work/abcd3.ics"
        ]
    );
    let first = caldav::Props::of(&reply.responses[0]);
    assert_eq!(first.etag.as_deref(), Some("\"fffff-abcd2\""));
    let data = first.calendar_data.unwrap();
    assert!(data.starts_with("BEGIN:VCALENDAR"), "{data}");
    assert!(data.contains("SUMMARY:Event #2 bis bis"), "{data}");
    let second = caldav::Props::of(&reply.responses[1]);
    assert_eq!(second.etag.as_deref(), Some("\"fffff-abcd3\""));
    assert!(
        second
            .calendar_data
            .unwrap()
            .contains("UID:DC6C50A017428C5216A2F1CD@example.com")
    );
}

#[test]
fn rfc4791_7_8_3_an_expanded_reply_has_one_component_per_instance() {
    let reply = fixture("rfc4791-7.8.3-calendar-query-expanded.xml");
    assert_eq!(reply.responses.len(), 2);
    let data = caldav::Props::of(&reply.responses[0])
        .calendar_data
        .unwrap();
    assert!(data.contains("RECURRENCE-ID:20060103T170000"), "{data}");
    assert!(!data.contains("RRULE"), "{data}");
}

#[test]
fn rfc4791_7_8_10_an_unsupported_filter_is_a_403_body_that_names_it() {
    let body = text("rfc4791-7.8.10-supported-filter.xml");
    assert_eq!(
        parse_error(&body),
        [Violation::Other(
            "urn:ietf:params:xml:ns:caldav:supported-filter".into()
        )]
    );
    assert!(!token_expired(403, &body));
}

#[test]
fn rfc6352_8_6_3_a_nickname_query_reply() {
    let reply = fixture("rfc6352-8.6.3-addressbook-query.xml");
    assert_eq!(reply.responses.len(), 1);
    let card = carddav::Props::of(&reply.responses[0]);
    assert_eq!(card.etag.as_deref(), Some("\"23ba4d-ff11fb\""));
    let data = card.address_data.unwrap();
    assert!(data.contains("NICKNAME:me"), "{data}");
    assert!(data.contains("FN:Cyrus Daboo"), "{data}");
}

#[test]
fn rfc6352_8_6_4_a_name_or_email_query_reply() {
    let reply = fixture("rfc6352-8.6.4-addressbook-query-anyof.xml");
    let found: Vec<(&str, Option<String>)> = reply
        .responses
        .iter()
        .map(|r| (r.href.as_str(), carddav::Props::of(r).etag))
        .collect();
    assert_eq!(
        found,
        [
            (
                "/home/bernard/addressbook/v102.vcf",
                Some("\"23ba4d-ff11fb\"".into())
            ),
            (
                "/home/bernard/addressbook/v104.vcf",
                Some("\"23ba4d-ff11fc\"".into())
            ),
        ]
    );
}

#[test]
fn rfc6352_8_6_5_a_limited_query_ends_with_a_507_for_the_collection() {
    let reply = fixture("rfc6352-8.6.5-addressbook-query-truncated.xml");
    assert_eq!(reply.responses.len(), 3);
    let collection = &reply.responses[0];
    assert_eq!(collection.href, "/home/bernard/addressbook/");
    assert_eq!(collection.status, Some(507));
    assert!(collection.props.is_empty());
    for card in &reply.responses[1..] {
        assert_eq!(card.status, None);
        assert!(carddav::Props::of(card).etag.is_some());
    }
}

#[test]
fn rfc6578_3_8_an_initial_sync_lists_every_member_with_its_token() {
    let status = fixture("rfc6578-3.8-sync-initial.xml");
    let reply = parse_sync_collection(&status);
    let changed = |href: &str, etag: &str| SyncChange::Changed {
        href: href.into(),
        etag: etag.into(),
    };
    assert_eq!(
        reply.changes,
        [
            changed(
                "http://webdav.example.com/home/cyrusdaboo/test.doc",
                "\"00001-abcd1\""
            ),
            changed(
                "http://webdav.example.com/home/cyrusdaboo/vcard.vcf",
                "\"00002-abcd1\""
            ),
            changed(
                "http://webdav.example.com/home/cyrusdaboo/calendar.ics",
                "\"00003-abcd1\""
            ),
        ]
    );
    assert_eq!(
        reply.end,
        SyncEnd::Complete("http://example.com/ns/sync/1234".into())
    );
    // The proprietary property the client asked for is missing on two of the three.
    let bigbox = "urn:ns.example.com:boxschema:bigbox";
    assert_eq!(
        status.responses[0].prop(bigbox).unwrap().status,
        PropStatus::Found
    );
    assert_eq!(
        status.responses[1].prop(bigbox).unwrap().status,
        PropStatus::Missing
    );
    assert_eq!(status.responses[1].found(GETETAG), Some("\"00002-abcd1\""));
}

#[test]
fn rfc6578_3_10_a_truncated_sync_continues_from_its_token() {
    let reply = parse_sync_collection(&fixture("rfc6578-3.10-sync-truncated.xml"));
    assert_eq!(reply.changes.len(), 2);
    assert_eq!(
        reply.end,
        SyncEnd::Truncated("http://example.com/ns/sync/1233".into())
    );
}

#[test]
fn rfc6578_3_12_a_limit_the_server_cannot_honour_is_not_an_expired_token() {
    let body = text("rfc6578-3.12-number-of-matches.xml");
    assert_eq!(
        parse_error(&body),
        [Violation::Other(
            "DAV:number-of-matches-within-limits".into()
        )]
    );
    assert!(!token_expired(507, &body));
}

#[test]
fn rfc4918_7_5_2_a_locked_collection_names_the_lock_condition() {
    let body = text("rfc4918-7.5.2-lock-token-submitted.xml");
    assert_eq!(
        parse_error(&body),
        [Violation::Other("DAV:lock-token-submitted".into())]
    );
}

#[test]
fn a_calendar_listing_reads_its_apple_and_calendarserver_properties() {
    let listing = fixture("generic-caldav-calendars.xml");
    let work = caldav::Props::of(&listing.responses[0]);
    assert!(work.is_calendar());
    assert_eq!(work.display_name.as_deref(), Some("Work"));
    assert_eq!(work.description.as_deref(), Some("Meetings and deadlines"));
    assert_eq!(work.color.as_deref(), Some("#FF5800FF"));
    assert_eq!(work.ctag.as_deref(), Some("http://example.test/ctag/42"));
    assert_eq!(
        work.sync_token.as_deref(),
        Some("http://example.test/sync/7")
    );
    assert_eq!(work.supported_components, ["VEVENT", "VTODO"]);
    assert!(work.supports(caldav::Component::Event));
    let tasks = caldav::Props::of(&listing.responses[1]);
    assert_eq!(tasks.supported_components, ["VTODO"]);
    assert!(!tasks.supports(caldav::Component::Event));
    // What the server said it does not have is left out, not empty.
    assert_eq!(tasks.color, None);
    assert_eq!(tasks.ctag, None);
    let inbox = caldav::Props::of(&listing.responses[2]);
    assert_eq!(
        inbox.resource,
        [
            caldav::Resource::Collection,
            caldav::Resource::ScheduleInbox
        ]
    );
    assert!(!inbox.is_calendar());
}
