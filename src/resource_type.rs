use crate::{PropertyName, ns};

/// One kind named in a `DAV:resourcetype`.
///
/// Read them from a response with [`Response::resource_types`](crate::Response::resource_types).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ResourceType {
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
    Other(PropertyName),
}

impl ResourceType {
    pub(crate) fn from_name(name: &PropertyName) -> Self {
        match (name.namespace(), name.local()) {
            (ns::DAV, "collection") => ResourceType::Collection,
            (ns::DAV, "principal") => ResourceType::Principal,
            (ns::CALDAV, "calendar") => ResourceType::Calendar,
            (ns::CALDAV, "schedule-inbox") => ResourceType::ScheduleInbox,
            (ns::CALDAV, "schedule-outbox") => ResourceType::ScheduleOutbox,
            (ns::CARDDAV, "addressbook") => ResourceType::AddressBook,
            _ => ResourceType::Other(name.clone()),
        }
    }
}
