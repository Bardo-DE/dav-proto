//! Recorded multistatus bodies (Nextcloud, Fastmail, a generic server), read with no network.

use crate::{fixture, fixture_text};
use dav_proto::carddav::AddressBookProperties;
use dav_proto::{
    ETag, Error, ErrorBody, Multistatus, PropertyName, PropertyStatus, Quota, ResourceType,
    SyncChange, SyncEnd, SyncReport, SyncToken,
};

fn changed(href: &str, etag: &str) -> SyncChange {
    SyncChange::Changed {
        href: href.into(),
        etag: Some(ETag::new(etag)),
    }
}

fn removed(href: &str) -> SyncChange {
    SyncChange::Removed { href: href.into() }
}

#[test]
fn nextcloud_principal_and_home_sets() {
    let principal = fixture("nextcloud-principal.xml");
    assert_eq!(
        principal.responses()[0].value(&PropertyName::CURRENT_USER_PRINCIPAL),
        Some("/remote.php/dav/principals/users/alice/")
    );
    let homes = fixture("nextcloud-homes.xml");
    let home = &homes.responses()[0];
    assert_eq!(
        home.value(&PropertyName::CALENDAR_HOME_SET),
        Some("/remote.php/dav/calendars/alice/")
    );
    assert_eq!(
        AddressBookProperties::from(home).address_book_home_set,
        ["/remote.php/dav/addressbooks/users/alice/"]
    );
}

#[test]
fn nextcloud_calendars_name_their_kinds() {
    let calendars = fixture("nextcloud-calendars.xml");
    let kinds: Vec<(&str, Vec<ResourceType>)> = calendars
        .iter()
        .map(|r| (r.href(), r.resource_types()))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                "/remote.php/dav/calendars/alice/",
                vec![ResourceType::Collection]
            ),
            (
                "/remote.php/dav/calendars/alice/personal/",
                vec![ResourceType::Collection, ResourceType::Calendar]
            ),
            (
                "/remote.php/dav/calendars/alice/inbox/",
                vec![ResourceType::Collection, ResourceType::ScheduleInbox]
            ),
        ]
    );
    assert_eq!(
        calendars.responses()[1].value(&PropertyName::DISPLAYNAME),
        Some("Personal")
    );
}

#[test]
fn nextcloud_sync_with_changes_and_a_removal() {
    let report = SyncReport::from(&fixture("nextcloud-sync.xml"));
    assert_eq!(
        report.changes,
        [
            changed(
                "/remote.php/dav/calendars/alice/personal/new-event.ics",
                "\"4e1a7b0c2f9d5a3e8c6b1d0f7a2e9c44\""
            ),
            changed(
                "/remote.php/dav/calendars/alice/personal/moved%20meeting.ics",
                "\"b7c3d2e1a0f94e5d8c7b6a5f4e3d2c1b\""
            ),
            removed("/remote.php/dav/calendars/alice/personal/cancelled.ics"),
        ]
    );
    assert_eq!(
        report.end,
        SyncEnd::Complete("http://nextcloud.example.test/ns/sync/4821".into())
    );
}

#[test]
fn nextcloud_quota_present() {
    let quota = fixture("nextcloud-quota.xml");
    assert_eq!(
        quota.responses()[0].value(&PropertyName::QUOTA_USED_BYTES),
        Some("5368709")
    );
    assert_eq!(
        quota.responses()[0].value(&PropertyName::QUOTA_AVAILABLE_BYTES),
        Some("10737418240")
    );
}

#[test]
fn fastmail_discovery_in_one_answer() {
    let principal = fixture("fastmail-principal.xml");
    let props = AddressBookProperties::from(&principal.responses()[0]);
    assert_eq!(
        props.current_user_principal.as_deref(),
        Some("/dav/principals/user/alice@fastmail.example/")
    );
    assert_eq!(
        props.address_book_home_set,
        ["/dav/addressbooks/user/alice@fastmail.example/"]
    );
    assert_eq!(
        principal.responses()[0].value(&PropertyName::CALENDAR_HOME_SET),
        Some("/dav/calendars/user/alice@fastmail.example/")
    );
}

#[test]
fn fastmail_sync_with_two_removals() {
    let report = SyncReport::from(&fixture("fastmail-sync.xml"));
    let base = "/dav/addressbooks/user/alice@fastmail.example/Default";
    assert_eq!(
        report.changes,
        [
            changed(&format!("{base}/6f1c.vcf"), "\"1b2c3d\""),
            changed(&format!("{base}/91aa.vcf"), "\"4e5f6a\""),
            removed(&format!("{base}/dead.vcf")),
            removed(&format!("{base}/dead2.vcf")),
        ]
    );
    assert_eq!(report.end, SyncEnd::Complete("data:,2f9a1c".into()));
}

#[test]
fn fastmail_quota_with_only_the_used_half() {
    let quota = fixture("fastmail-quota.xml");
    let r = &quota.responses()[0];
    assert_eq!(r.value(&PropertyName::QUOTA_USED_BYTES), Some("48213"));
    assert_eq!(r.value(&PropertyName::QUOTA_AVAILABLE_BYTES), None);
    assert_eq!(
        r.property(&PropertyName::QUOTA_AVAILABLE_BYTES)
            .unwrap()
            .status,
        PropertyStatus::Missing
    );
}

#[test]
fn generic_first_listing_has_a_token_and_no_removals() {
    let status = fixture("generic-sync-first.xml");
    assert_eq!(
        status.responses()[0].value(&PropertyName::QUOTA_USED_BYTES),
        None
    );
    let report = SyncReport::from(&status);
    assert_eq!(
        report.changes,
        [
            changed("/dav/cal/work/a.ics", "\"a1\""),
            changed("/dav/cal/work/b.ics", "\"b1\"")
        ]
    );
    assert_eq!(report.end, SyncEnd::Complete("urn:sync:1".into()));
}

#[test]
fn an_expired_token_is_an_error_body_not_a_multistatus() {
    let body = fixture_text("generic-sync-expired.xml");
    assert_eq!(body.parse::<Multistatus>(), Err(Error::NotMultistatus));
    assert!(SyncReport::is_invalid_token(403, body.as_bytes()));
    assert!(SyncReport::is_invalid_token(409, body.as_bytes()));
    assert!(SyncReport::is_invalid_token(412, body.as_bytes()));
    assert!(!SyncReport::is_invalid_token(500, body.as_bytes()));
    assert!(!SyncReport::is_invalid_token(507, body.as_bytes()));
}

#[test]
fn a_507_member_is_a_truncation_to_continue_from_not_an_expired_token() {
    let report = SyncReport::from(&fixture("generic-sync-truncated.xml"));
    assert_eq!(report.changes, [changed("/dav/cal/work/a.ics", "\"a2\"")]);
    assert_eq!(report.end, SyncEnd::Truncated("urn:sync:partial".into()));
    assert_eq!(report.token(), Some(&SyncToken::from("urn:sync:partial")));
}

#[test]
fn a_207_with_mixed_statuses_per_href_and_per_property() {
    let ms = fixture("generic-mixed.xml");
    let rs = ms.responses();
    assert_eq!(rs.len(), 3);
    let work = &rs[0];
    assert_eq!(work.value(&PropertyName::DISPLAYNAME), Some("Work"));
    assert_eq!(
        work.property(&PropertyName::GETETAG).unwrap().status,
        PropertyStatus::Missing
    );
    assert_eq!(
        work.property(&PropertyName::QUOTA_USED_BYTES)
            .unwrap()
            .status,
        PropertyStatus::Missing
    );
    assert_eq!(
        work.property(&PropertyName::SYNC_TOKEN).unwrap().status,
        PropertyStatus::Other(403)
    );
    assert_eq!(work.status(), None);
    assert_eq!(rs[1].status(), Some(403));
    assert_eq!(rs[2].status(), Some(404));
    assert!(rs[2].is_not_found());
    // The typed view leaves out what failed.
    let props = AddressBookProperties::from(work);
    assert_eq!(props.etag, None);
    assert_eq!(props.sync_token, None);
    assert_eq!(props.display_name.as_deref(), Some("Work"));
    // Sync reads the same body: the 404 is a removal, the 403 is neither a change nor a
    // removal, and there is no token.
    let report = SyncReport::from(&ms);
    assert_eq!(
        report.changes,
        [
            SyncChange::Changed {
                href: "/dav/cal/work/".into(),
                etag: None
            },
            SyncChange::Unreadable {
                href: "/dav/cal/secret/".into(),
                status: 403
            },
            removed("/dav/cal/gone/")
        ]
    );
    assert_eq!(report.end, SyncEnd::NoToken);
}

#[test]
fn the_quota_reader_gives_both_halves_when_the_server_does() {
    let quota = Quota::from(&fixture("nextcloud-quota.xml"));
    assert_eq!(quota.used, Some(5_368_709));
    assert_eq!(quota.available, Some(10_737_418_240));
}

#[test]
fn the_quota_reader_gives_the_used_half_alone() {
    let quota = fixture_text("fastmail-quota.xml").parse::<Quota>().unwrap();
    assert_eq!(quota.used, Some(48_213));
    assert_eq!(quota.available, None);
}

#[test]
fn the_quota_reader_gives_nothing_for_a_reply_without_quota() {
    assert_eq!(
        Quota::from(&fixture("generic-sync-first.xml")),
        Quota::default()
    );
    assert_eq!(
        Quota::from_bytes(fixture_text("generic-sync-first.xml").as_bytes()),
        Ok(Quota::default())
    );
}

#[test]
fn an_error_body_names_what_failed() {
    let error: ErrorBody = fixture_text("generic-sync-expired.xml").parse().unwrap();
    assert!(!error.is_empty());
}
