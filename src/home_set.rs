use crate::{PropertyName, ResourceType};

/// Which kind of home set to look for: where a principal keeps its calendars, or its address
/// books.
///
/// A home set is a collection, named by the principal, that holds the others. `CalDAV` calls it
/// `calendar-home-set` (RFC 4791) and `CardDAV` `addressbook-home-set` (RFC 6352).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum HomeSetKind {
    /// Calendars (`calendar-home-set`).
    Calendar,
    /// Address books (`addressbook-home-set`).
    AddressBook,
}

impl HomeSetKind {
    /// The property that names the home sets of this kind.
    pub(crate) fn property(self) -> PropertyName {
        match self {
            HomeSetKind::Calendar => PropertyName::CALENDAR_HOME_SET,
            HomeSetKind::AddressBook => PropertyName::ADDRESS_BOOK_HOME_SET,
        }
    }

    /// The resource type of a collection of this kind.
    pub(crate) fn resource_type(self) -> ResourceType {
        match self {
            HomeSetKind::Calendar => ResourceType::Calendar,
            HomeSetKind::AddressBook => ResourceType::AddressBook,
        }
    }
}
