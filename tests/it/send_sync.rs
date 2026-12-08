//! Every public type can cross threads, so a client can hold them in shared state.

use dav_proto::{caldav, carddav};

fn is_send_sync<T: Send + Sync>() {}

#[test]
fn the_public_types_are_send_and_sync() {
    is_send_sync::<dav_proto::Delete>();
    is_send_sync::<dav_proto::Depth>();
    is_send_sync::<dav_proto::ETag>();
    is_send_sync::<dav_proto::Element>();
    is_send_sync::<dav_proto::Error>();
    is_send_sync::<dav_proto::ErrorBody>();
    is_send_sync::<dav_proto::HomeSetKind>();
    is_send_sync::<dav_proto::Multiget>();
    is_send_sync::<dav_proto::Multistatus>();
    is_send_sync::<dav_proto::Precondition>();
    is_send_sync::<dav_proto::Propfind>();
    is_send_sync::<dav_proto::Property>();
    is_send_sync::<dav_proto::PropertyName>();
    is_send_sync::<dav_proto::PropertyStatus>();
    is_send_sync::<dav_proto::Put>();
    is_send_sync::<dav_proto::Quota>();
    is_send_sync::<dav_proto::Request>();
    is_send_sync::<dav_proto::ResourceType>();
    is_send_sync::<dav_proto::Response>();
    is_send_sync::<dav_proto::SyncChange>();
    is_send_sync::<dav_proto::SyncCollection>();
    is_send_sync::<dav_proto::SyncEnd>();
    is_send_sync::<dav_proto::SyncLevel>();
    is_send_sync::<dav_proto::SyncReport>();
    is_send_sync::<dav_proto::SyncToken>();
    is_send_sync::<dav_proto::WriteResponse>();
    is_send_sync::<dav_proto::WriteStatus>();

    is_send_sync::<caldav::CalendarProperties>();
    is_send_sync::<caldav::CalendarQuery>();
    is_send_sync::<caldav::Component>();
    is_send_sync::<caldav::MakeCalendar>();
    is_send_sync::<caldav::UtcDateTime>();

    is_send_sync::<carddav::AddressBookProperties>();
    is_send_sync::<carddav::AddressBookQuery>();
    is_send_sync::<carddav::Collation>();
    is_send_sync::<carddav::CreateAddressBook>();
    is_send_sync::<carddav::Test>();
    is_send_sync::<carddav::TextMatch>();
}

#[cfg(feature = "discovery")]
#[test]
fn the_discovery_types_are_send_and_sync() {
    use dav_proto::discovery;

    is_send_sync::<discovery::Collection>();
    is_send_sync::<discovery::Discovered>();
    is_send_sync::<discovery::Discovery>();
    is_send_sync::<discovery::Error>();
    is_send_sync::<discovery::Origin>();
    is_send_sync::<discovery::Step>();
    is_send_sync::<discovery::Until>();
}
