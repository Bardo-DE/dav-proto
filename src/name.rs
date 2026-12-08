use crate::Error;
use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

/// XML namespaces used by WebDAV and its extensions.
pub mod ns {
    /// `WebDAV`, RFC 4918.
    pub const DAV: &str = "DAV:";
    /// `CalDAV`, RFC 4791.
    pub const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
    /// `CardDAV`, RFC 6352.
    pub const CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";
    /// Apple's iCal extensions, where `calendar-color` lives.
    pub const APPLE_ICAL: &str = "http://apple.com/ns/ical/";
    /// The `CalendarServer` extensions, where `getctag` lives.
    pub const CALENDARSERVER: &str = "http://calendarserver.org/ns/";
}

/// A namespace-qualified XML name, such as the name of a property.
///
/// Names compare by namespace URI and local name, never by the prefix a server happens to use.
/// They print and parse in Clark notation, `{namespace}local`.
///
/// ```
/// use dav_proto::{PropName, ns};
///
/// let name: PropName = "{DAV:}getetag".parse().unwrap();
/// assert_eq!(name, PropName::GETETAG);
/// assert_eq!(name.namespace(), ns::DAV);
/// assert_eq!(name.to_string(), "{DAV:}getetag");
///
/// let custom = PropName::new("urn:example:ns", "colour");
/// assert_eq!(custom.local(), "colour");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PropName {
    namespace: Cow<'static, str>,
    local: Cow<'static, str>,
}

impl PropName {
    /// A name from static strings, usable in a `const`.
    #[must_use]
    pub const fn from_static(namespace: &'static str, local: &'static str) -> Self {
        PropName {
            namespace: Cow::Borrowed(namespace),
            local: Cow::Borrowed(local),
        }
    }

    /// A name in `namespace` called `local`.
    #[must_use]
    pub fn new(
        namespace: impl Into<Cow<'static, str>>,
        local: impl Into<Cow<'static, str>>,
    ) -> Self {
        PropName {
            namespace: namespace.into(),
            local: local.into(),
        }
    }

    /// The namespace URI, empty for a name that has none.
    #[must_use]
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The local name, without any prefix.
    #[must_use]
    pub fn local(&self) -> &str {
        &self.local
    }

    /// Whether this is the name `local` in `namespace`.
    pub(crate) fn is(&self, namespace: &str, local: &str) -> bool {
        self.namespace == namespace && self.local == local
    }
}

impl fmt::Display for PropName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.namespace.is_empty() {
            f.write_str(&self.local)
        } else {
            write!(f, "{{{}}}{}", self.namespace, self.local)
        }
    }
}

impl FromStr for PropName {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        let invalid = || Error::InvalidName(text.to_owned());
        let (namespace, local) = match text.strip_prefix('{') {
            Some(rest) => rest.split_once('}').ok_or_else(invalid)?,
            None => ("", text),
        };
        if local.is_empty() || local.contains(['{', '}']) {
            return Err(invalid());
        }
        Ok(PropName::new(namespace.to_owned(), local.to_owned()))
    }
}

macro_rules! names {
    ($($(#[$doc:meta])* $name:ident = ($namespace:expr, $local:literal);)*) => {
        impl PropName {
            $(
                $(#[$doc])*
                pub const $name: PropName = PropName::from_static($namespace, $local);
            )*
        }
    };
}

names! {
    /// `DAV:getetag`: the resource's [`ETag`](crate::ETag).
    GETETAG = (ns::DAV, "getetag");
    /// `DAV:displayname`.
    DISPLAYNAME = (ns::DAV, "displayname");
    /// `DAV:resourcetype`: what kind of resource this is.
    RESOURCETYPE = (ns::DAV, "resourcetype");
    /// `DAV:getcontentlength`.
    GETCONTENTLENGTH = (ns::DAV, "getcontentlength");
    /// `DAV:getcontenttype`.
    GETCONTENTTYPE = (ns::DAV, "getcontenttype");
    /// `DAV:getlastmodified`.
    GETLASTMODIFIED = (ns::DAV, "getlastmodified");
    /// `DAV:sync-token` of a collection (RFC 6578).
    SYNC_TOKEN = (ns::DAV, "sync-token");
    /// `DAV:current-user-principal` (RFC 5397).
    CURRENT_USER_PRINCIPAL = (ns::DAV, "current-user-principal");
    /// `DAV:quota-used-bytes` (RFC 4331).
    QUOTA_USED_BYTES = (ns::DAV, "quota-used-bytes");
    /// `DAV:quota-available-bytes` (RFC 4331).
    QUOTA_AVAILABLE_BYTES = (ns::DAV, "quota-available-bytes");
    /// `calendar-home-set`: where a principal's calendars live.
    CALENDAR_HOME_SET = (ns::CALDAV, "calendar-home-set");
    /// `calendar-data`: an object's iCalendar text.
    CALENDAR_DATA = (ns::CALDAV, "calendar-data");
    /// `calendar-description`.
    CALENDAR_DESCRIPTION = (ns::CALDAV, "calendar-description");
    /// `supported-calendar-component-set`: the component kinds a calendar takes.
    SUPPORTED_CALENDAR_COMPONENT_SET = (ns::CALDAV, "supported-calendar-component-set");
    /// `schedule-inbox-URL` of a principal (RFC 6638).
    SCHEDULE_INBOX_URL = (ns::CALDAV, "schedule-inbox-URL");
    /// `schedule-outbox-URL` of a principal (RFC 6638).
    SCHEDULE_OUTBOX_URL = (ns::CALDAV, "schedule-outbox-URL");
    /// `addressbook-home-set`: where a principal's address books live.
    ADDRESSBOOK_HOME_SET = (ns::CARDDAV, "addressbook-home-set");
    /// `address-data`: a card's vCard text.
    ADDRESS_DATA = (ns::CARDDAV, "address-data");
    /// `addressbook-description`.
    ADDRESSBOOK_DESCRIPTION = (ns::CARDDAV, "addressbook-description");
    /// Apple's `calendar-color`, which Nextcloud, iCloud and Radicale all serve.
    CALENDAR_COLOR = (ns::APPLE_ICAL, "calendar-color");
    /// `getctag`, a collection tag that changes when anything in the collection does.
    GETCTAG = (ns::CALENDARSERVER, "getctag");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clark_notation_round_trips() {
        for name in [
            PropName::GETETAG,
            PropName::ADDRESSBOOK_HOME_SET,
            PropName::CALENDAR_COLOR,
            PropName::new("", "plain"),
        ] {
            assert_eq!(name.to_string().parse::<PropName>(), Ok(name));
        }
        assert_eq!(PropName::GETETAG.to_string(), "{DAV:}getetag");
        assert_eq!(PropName::new("", "plain").to_string(), "plain");
    }

    #[test]
    fn bad_names_are_refused() {
        for text in ["", "{DAV:}", "{DAV:getetag", "{a}{b}c", "a}b"] {
            assert_eq!(
                text.parse::<PropName>(),
                Err(Error::InvalidName(text.to_owned())),
                "{text}"
            );
        }
    }

    #[test]
    fn names_order_and_hash_by_content() {
        let borrowed = PropName::from_static("DAV:", "x");
        let owned = PropName::new(String::from("DAV:"), String::from("x"));
        assert_eq!(borrowed, owned);
        let set: std::collections::HashSet<_> = [borrowed, owned].into_iter().collect();
        assert_eq!(set.len(), 1);
    }
}
