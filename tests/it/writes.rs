//! The write side as a caller uses it: a conditional `PUT` and how its reply reads, the way
//! mailo-style write-back does it (send with the etag last seen, treat 412 as "changed on the
//! server", take the new etag from the reply).

use dav_proto::write::{self, NewAddressBook, NewCalendar, ObjectKind};
use dav_proto::{Condition, Outcome, Violation, Written, parse_error};

#[test]
fn a_write_back_sends_the_etag_it_last_saw() {
    let held = "\"1b2c3d\"";
    let request = write::put(
        "/dav/addressbooks/alice/Default/6f1c.vcf",
        ObjectKind::Addressbook,
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:A\r\nEND:VCARD\r\n",
        &Condition::from_etag(held),
    );
    assert_eq!(request.method, "PUT");
    assert_eq!(request.header("If-Match"), Some(held));

    // The server stored it and says what it is now.
    let stored = Written::read(204, [("ETag", "\"4e5f6a\"")]);
    assert_eq!(stored.outcome, Outcome::Updated);
    assert_eq!(stored.etag.as_deref(), Some("\"4e5f6a\""));

    // Someone else changed the card first: nothing is overwritten.
    let changed = Written::read(412, [("Content-Type", "application/xml")]);
    assert_eq!(changed.outcome, Outcome::PreconditionFailed);
    assert!(!changed.outcome.is_success());
    assert!(!changed.outcome.refused_for_good());
}

#[test]
fn a_card_whose_server_never_gave_an_etag_is_put_without_a_condition() {
    let request = write::put(
        "/b/a.vcf",
        ObjectKind::Addressbook,
        "x",
        &Condition::from_etag(""),
    );
    assert_eq!(request.header("If-Match"), None);
    assert_eq!(request.header("If-None-Match"), None);
    // A reply with no ETag: the server may have changed what it stored.
    let stored = Written::read(201, Vec::<(&str, &str)>::new());
    assert_eq!(stored.outcome, Outcome::Created);
    assert_eq!(stored.etag, None);
}

#[test]
fn a_read_only_collection_refuses_for_good_with_its_reason() {
    let body = r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><c:valid-calendar-data/></d:error>"#;
    let reply = Written::read(403, [("Content-Type", "application/xml")]);
    assert_eq!(reply.outcome, Outcome::Forbidden);
    assert!(reply.outcome.refused_for_good());
    assert_eq!(parse_error(body), [Violation::ValidCalendarData]);
}

#[test]
fn a_create_that_finds_the_uid_taken_says_where() {
    let create = write::put(
        "/cal/new.ics",
        ObjectKind::Calendar,
        "x",
        &Condition::CreateOnly,
    );
    assert_eq!(create.header("If-None-Match"), Some("*"));
    let body = r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><c:no-uid-conflict><d:href>/cal/old.ics</d:href></c:no-uid-conflict></d:error>"#;
    assert_eq!(
        Written::read(409, Vec::<(&str, &str)>::new()).outcome,
        Outcome::Conflict
    );
    assert_eq!(
        parse_error(body),
        [Violation::NoUidConflict(Some("/cal/old.ics".into()))]
    );
}

#[test]
fn collections_are_created_with_201() {
    let book = write::mkcol_addressbook(
        "/dav/addressbooks/alice/new/",
        &NewAddressBook {
            display_name: Some("New"),
            description: None,
        },
    );
    let calendar = write::mkcalendar(
        "/dav/cal/new/",
        &NewCalendar {
            display_name: Some("New"),
            ..NewCalendar::default()
        },
    );
    assert_eq!((book.method, calendar.method), ("MKCOL", "MKCALENDAR"));
    assert_eq!(
        Written::read(201, Vec::<(&str, &str)>::new()).outcome,
        Outcome::Created
    );
    // A collection already at the path: 405 for MKCOL and MKCALENDAR.
    assert_eq!(Outcome::from_status(405), Outcome::Other(405));
    assert!(Outcome::Other(405).refused_for_good());
}

#[test]
fn a_delete_reads_its_own_statuses() {
    let delete = write::delete("/cal/a.ics", &Condition::IfMatch("\"e\"".into()));
    assert_eq!(delete.header("If-Match"), Some("\"e\""));
    assert_eq!(Outcome::from_delete_status(204), Outcome::Deleted);
    assert_eq!(Outcome::from_delete_status(404), Outcome::NotFound);
}
