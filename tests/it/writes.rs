//! The write side as a client uses it: a conditional `PUT` and how its reply reads. Send with
//! the etag last seen, treat 412 as "changed on the server", take the new etag from the reply.

use dav_proto::caldav::MakeCalendar;
use dav_proto::carddav::CreateAddressBook;
use dav_proto::{Delete, ETag, ErrorBody, Precondition, Put, WriteResponse, WriteStatus};

#[test]
fn a_write_back_sends_the_etag_it_last_saw() {
    let held = ETag::new("\"1b2c3d\"");
    let request = Put::card(
        "/dav/addressbooks/alice/Default/6f1c.vcf",
        "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:A\r\nEND:VCARD\r\n",
    )
    .if_match(held.clone())
    .build();
    assert_eq!(request.method(), "PUT");
    assert_eq!(request.header("If-Match"), Some(held.as_str()));

    // The server stored it and says what it is now.
    let stored = WriteResponse::from_parts(204, [("ETag", "\"4e5f6a\"")]);
    assert_eq!(stored.status, WriteStatus::Updated);
    assert_eq!(stored.etag, Some(ETag::new("\"4e5f6a\"")));

    // Someone else changed the card first: nothing is overwritten.
    let changed = WriteResponse::from_parts(412, [("Content-Type", "application/xml")]);
    assert_eq!(changed.status, WriteStatus::PreconditionFailed);
    assert!(!changed.status.is_success());
    assert!(changed.status.is_retryable());
}

#[test]
fn a_card_whose_server_never_gave_an_etag_is_put_without_a_condition() {
    let request = Put::card("/b/a.vcf", "x").if_match(None::<ETag>).build();
    assert_eq!(request.header("If-Match"), None);
    assert_eq!(request.header("If-None-Match"), None);
    // A reply with no ETag: the server may have changed what it stored.
    let stored = WriteResponse::from_parts(201, Vec::<(&str, &str)>::new());
    assert_eq!(stored.status, WriteStatus::Created);
    assert_eq!(stored.etag, None);
}

#[test]
fn a_read_only_collection_refuses_for_good_with_its_reason() {
    let body = r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><c:valid-calendar-data/></d:error>"#;
    let reply = WriteResponse::from_parts(403, [("Content-Type", "application/xml")]);
    assert_eq!(reply.status, WriteStatus::Forbidden);
    assert!(!reply.status.is_retryable());
    let error: ErrorBody = body.parse().unwrap();
    assert_eq!(error.preconditions(), [Precondition::ValidCalendarData]);
}

#[test]
fn a_create_that_finds_the_uid_taken_says_where() {
    let create = Put::calendar("/cal/new.ics", "x").create_only().build();
    assert_eq!(create.header("If-None-Match"), Some("*"));
    let body = r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><c:no-uid-conflict><d:href>/cal/old.ics</d:href></c:no-uid-conflict></d:error>"#;
    assert_eq!(
        WriteResponse::from_parts(409, Vec::<(&str, &str)>::new()).status,
        WriteStatus::Conflict
    );
    assert_eq!(
        body.parse::<ErrorBody>().unwrap().preconditions(),
        [Precondition::NoUidConflict(Some("/cal/old.ics".into()))]
    );
}

#[test]
fn collections_are_created_with_201() {
    let book = CreateAddressBook::new("/dav/addressbooks/alice/new/")
        .display_name("New")
        .build();
    let calendar = MakeCalendar::new("/dav/cal/new/")
        .display_name("New")
        .build();
    assert_eq!((book.method(), calendar.method()), ("MKCOL", "MKCALENDAR"));
    assert_eq!(
        WriteResponse::from_parts(201, Vec::<(&str, &str)>::new()).status,
        WriteStatus::Created
    );
    // A collection already at the path: 405 for MKCOL and MKCALENDAR.
    assert_eq!(WriteStatus::for_put(405), WriteStatus::Other(405));
    assert!(!WriteStatus::Other(405).is_retryable());
}

#[test]
fn a_delete_reads_its_own_statuses() {
    let delete = Delete::new("/cal/a.ics")
        .if_match(ETag::new("\"e\""))
        .build();
    assert_eq!(delete.header("If-Match"), Some("\"e\""));
    assert_eq!(WriteStatus::for_delete(204), WriteStatus::Deleted);
    assert_eq!(WriteStatus::for_delete(404), WriteStatus::NotFound);
}
