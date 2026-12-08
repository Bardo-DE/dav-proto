use crate::{PropName, ns};

/// One kind named in a `DAV:resourcetype`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Resource {
    /// `DAV:collection`.
    Collection,
    /// `DAV:principal`.
    Principal,
    /// A calendar collection.
    Calendar,
    /// An address book collection.
    AddressBook,
    /// A scheduling inbox (RFC 6638).
    ScheduleInbox,
    /// A scheduling outbox (RFC 6638).
    ScheduleOutbox,
    /// Any other kind, by its name.
    Other(PropName),
}

impl Resource {
    pub(crate) fn from_name(name: &PropName) -> Self {
        match (name.namespace(), name.local()) {
            (ns::DAV, "collection") => Resource::Collection,
            (ns::DAV, "principal") => Resource::Principal,
            (ns::CALDAV, "calendar") => Resource::Calendar,
            (ns::CALDAV, "schedule-inbox") => Resource::ScheduleInbox,
            (ns::CALDAV, "schedule-outbox") => Resource::ScheduleOutbox,
            (ns::CARDDAV, "addressbook") => Resource::AddressBook,
            _ => Resource::Other(name.clone()),
        }
    }
}
