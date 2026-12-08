//! Recorded multistatus bodies (Nextcloud, Fastmail, a generic server), read with no network.

use crate::{fixture, fixture_text};
use dav_proto::carddav::Props;
use dav_proto::{
    DavError, ETag, Error, Multistatus, PropName, PropStatus, Quota, Resource, SyncChange, SyncEnd,
    SyncReport,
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
        principal.responses()[0].value(&PropName::CURRENT_USER_PRINCIPAL),
        Some("/remote.php/dav/principals/users/alice/")
    );
    let homes = fixture("nextcloud-homes.xml");
    let home = &homes.responses()[0];
    assert_eq!(
        home.value(&PropName::CALENDAR_HOME_SET),
        Some("/remote.php/dav/calendars/alice/")
    );
    assert_eq!(
        Props::of(home).addressbook_home_set,
        ["/remote.php/dav/addressbooks/users/alice/"]
    );
}

#[test]
fn nextcloud_calendars_name_their_kinds() {
    let calendars = fixture("nextcloud-calendars.xml");
    let kinds: Vec<(&str, Vec<Resource>)> = calendars
        .iter()
        .map(|r| (r.href(), r.resources()))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                "/remote.php/dav/calendars/alice/",
                vec![Resource::Collection]
            ),
            (
                "/remote.php/dav/calendars/alice/personal/",
                vec![Resource::Collection, Resource::Calendar]
            ),
            (
                "/remote.php/dav/calendars/alice/inbox/",
                vec![Resource::Collection, Resource::ScheduleInbox]
            ),
        ]
    );
    assert_eq!(
        calendars.responses()[1].value(&PropName::DISPLAYNAME),
        Some("Personal")
    );
}

#[test]
fn nextcloud_sync_with_changes_and_a_removal() {
    let report = fixture("nextcloud-sync.xml").sync_report();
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
        quota.responses()[0].value(&PropName::QUOTA_USED_BYTES),
        Some("5368709")
    );
    assert_eq!(
        quota.responses()[0].value(&PropName::QUOTA_AVAILABLE_BYTES),
        Some("10737418240")
    );
}

#[test]
fn fastmail_discovery_in_one_answer() {
    let principal = fixture("fastmail-principal.xml");
    let props = Props::of(&principal.responses()[0]);
    assert_eq!(
        props.current_user_principal.as_deref(),
        Some("/dav/principals/user/alice@fastmail.example/")
    );
    assert_eq!(
        props.addressbook_home_set,
        ["/dav/addressbooks/user/alice@fastmail.example/"]
    );
    assert_eq!(
        principal.responses()[0].value(&PropName::CALENDAR_HOME_SET),
        Some("/dav/calendars/user/alice@fastmail.example/")
    );
}

#[test]
fn fastmail_sync_with_two_removals() {
    let report = fixture("fastmail-sync.xml").sync_report();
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
    assert_eq!(r.value(&PropName::QUOTA_USED_BYTES), Some("48213"));
    assert_eq!(r.value(&PropName::QUOTA_AVAILABLE_BYTES), None);
    assert_eq!(
        r.prop(&PropName::QUOTA_AVAILABLE_BYTES).unwrap().status,
        PropStatus::Missing
    );
}

#[test]
fn generic_first_listing_has_a_token_and_no_removals() {
    let status = fixture("generic-sync-first.xml");
    assert_eq!(
        status.responses()[0].value(&PropName::QUOTA_USED_BYTES),
        None
    );
    let report = status.sync_report();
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
    assert!(SyncReport::token_expired(403, &body));
    assert!(SyncReport::token_expired(409, &body));
    assert!(SyncReport::token_expired(412, &body));
    assert!(!SyncReport::token_expired(500, &body));
    assert!(!SyncReport::token_expired(507, &body));
}

#[test]
fn a_507_member_is_a_truncation_to_continue_from_not_an_expired_token() {
    let report = fixture("generic-sync-truncated.xml").sync_report();
    assert_eq!(report.changes, [changed("/dav/cal/work/a.ics", "\"a2\"")]);
    assert_eq!(report.end, SyncEnd::Truncated("urn:sync:partial".into()));
    assert_eq!(report.token(), Some("urn:sync:partial"));
}

#[test]
fn a_207_with_mixed_statuses_per_href_and_per_property() {
    let ms = fixture("generic-mixed.xml");
    let rs = ms.responses();
    assert_eq!(rs.len(), 3);
    let work = &rs[0];
    assert_eq!(work.value(&PropName::DISPLAYNAME), Some("Work"));
    assert_eq!(
        work.prop(&PropName::GETETAG).unwrap().status,
        PropStatus::Missing
    );
    assert_eq!(
        work.prop(&PropName::QUOTA_USED_BYTES).unwrap().status,
        PropStatus::Missing
    );
    assert_eq!(
        work.prop(&PropName::SYNC_TOKEN).unwrap().status,
        PropStatus::Other(403)
    );
    assert_eq!(work.status(), None);
    assert_eq!(rs[1].status(), Some(403));
    assert_eq!(rs[2].status(), Some(404));
    assert!(rs[2].is_gone());
    // The typed view leaves out what failed.
    let props = Props::of(work);
    assert_eq!(props.etag, None);
    assert_eq!(props.sync_token, None);
    assert_eq!(props.display_name.as_deref(), Some("Work"));
    // Sync reads the same body: the 404 is a removal, the 403 is not a change, no token.
    let report = ms.sync_report();
    assert_eq!(
        report.changes,
        [
            SyncChange::Changed {
                href: "/dav/cal/work/".into(),
                etag: None
            },
            removed("/dav/cal/gone/")
        ]
    );
    assert_eq!(report.end, SyncEnd::Missing);
}

#[test]
fn the_quota_reader_gives_both_halves_when_the_server_does() {
    assert_eq!(
        Quota::from(&fixture("nextcloud-quota.xml")),
        Quota {
            used: Some(5_368_709),
            available: Some(10_737_418_240)
        }
    );
}

#[test]
fn the_quota_reader_gives_the_used_half_alone() {
    assert_eq!(
        fixture_text("fastmail-quota.xml").parse::<Quota>().unwrap(),
        Quota {
            used: Some(48_213),
            available: None
        }
    );
}

#[test]
fn the_quota_reader_gives_nothing_for_a_reply_without_quota() {
    assert_eq!(
        Quota::from(&fixture("generic-sync-first.xml")),
        Quota::default()
    );
}

#[test]
fn an_error_body_names_what_failed() {
    let error: DavError = fixture_text("generic-sync-expired.xml").parse().unwrap();
    assert!(!error.is_empty());
}
