//! A typed view of one response's `CalDAV` properties, beside [`crate::carddav`].
//!
//! It holds what discovery, sync and the calendar reports ask for. Only properties the server
//! found are read; one from a failed `propstat` is absent rather than empty.
//!
//! Two of the properties are not in the `CalDAV` namespaces: Apple's `calendar-color` and the
//! `CalendarServer` `getctag`. Nextcloud, iCloud, Radicale and others serve them, so they are
//! read like the standard ones.

use crate::multistatus::Response;
use crate::names::{
    CALDAV, CALENDAR_COLOR, CALENDAR_DATA, CALENDAR_DESCRIPTION, CALENDAR_HOME_SET,
    CURRENT_USER_PRINCIPAL, DAV, DISPLAYNAME, GETCTAG, GETETAG, RESOURCETYPE, SCHEDULE_INBOX_URL,
    SCHEDULE_OUTBOX_URL, SUPPORTED_CALENDAR_COMPONENT_SET, SYNC_TOKEN, split,
};

/// The `comp` element of a component set (RFC 4791 section 5.2.3), qualified.
const COMP: &str = "urn:ietf:params:xml:ns:caldav:comp";

/// A kind of iCalendar component a query or a calendar names (RFC 4791 section 9.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Component {
    /// `VEVENT`.
    #[default]
    Event,
    /// `VTODO`.
    Todo,
    /// `VJOURNAL`.
    Journal,
    /// `VFREEBUSY`.
    FreeBusy,
}

impl Component {
    /// The component's name as iCalendar and `CalDAV` write it: `VEVENT`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Component::Event => "VEVENT",
            Component::Todo => "VTODO",
            Component::Journal => "VJOURNAL",
            Component::FreeBusy => "VFREEBUSY",
        }
    }

    /// The component a name stands for, whatever its case; `None` for one this crate has no
    /// name for (`VAVAILABILITY`, a server's own).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        const ALL: [Component; 4] = [
            Component::Event,
            Component::Todo,
            Component::Journal,
            Component::FreeBusy,
        ];
        ALL.into_iter()
            .find(|c| c.as_str().eq_ignore_ascii_case(name.trim()))
    }
}

/// The `CalDAV` properties of one response, as far as the server gave them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Props {
    /// The kinds its `resourcetype` names.
    pub resource: Vec<Resource>,
    /// `current-user-principal`: the principal's href.
    pub current_user_principal: Option<String>,
    /// `calendar-home-set`: collections whose children are the principal's calendars.
    pub calendar_home_set: Vec<String>,
    /// `displayname`.
    pub display_name: Option<String>,
    /// `calendar-description`.
    pub description: Option<String>,
    /// Apple's `calendar-color`, as the server writes it (`#FF5800FF`, with or without alpha).
    pub color: Option<String>,
    /// `getetag`, quotes included: it is compared and sent back in `If-Match`, never read.
    pub etag: Option<String>,
    /// `getctag`, the `CalendarServer` collection tag.
    pub ctag: Option<String>,
    /// `sync-token` as a property of the collection.
    pub sync_token: Option<String>,
    /// `calendar-data`: the object itself, as iCalendar text.
    pub calendar_data: Option<String>,
    /// The names in `supported-calendar-component-set` (`VEVENT`, `VTODO`, ...), as written:
    /// empty when the server did not give the property.
    pub supported_components: Vec<String>,
    /// `schedule-inbox-URL` (RFC 6638): the principal's scheduling inbox.
    pub schedule_inbox: Option<String>,
    /// `schedule-outbox-URL` (RFC 6638): the principal's scheduling outbox.
    pub schedule_outbox: Option<String>,
}

/// One kind named in a `resourcetype`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Resource {
    /// `DAV:collection`.
    Collection,
    /// A calendar collection (RFC 4791 section 4.2).
    Calendar,
    /// `DAV:principal`.
    Principal,
    /// A scheduling inbox (RFC 6638 section 2.2).
    ScheduleInbox,
    /// A scheduling outbox (RFC 6638 section 2.1).
    ScheduleOutbox,
    /// Anything else, by its local name: an address book, a server's own extension.
    Other(String),
}

impl Props {
    /// The properties `response` carries with a 2xx status.
    #[must_use]
    pub fn of(response: &Response) -> Self {
        let found = |name: &str| response.found(name).map(str::to_owned);
        Props {
            resource: response
                .found(RESOURCETYPE)
                .map(|v| v.split_whitespace().map(resource).collect())
                .unwrap_or_default(),
            current_user_principal: response
                .found_hrefs(CURRENT_USER_PRINCIPAL)
                .into_iter()
                .next(),
            calendar_home_set: response.found_hrefs(CALENDAR_HOME_SET),
            display_name: found(DISPLAYNAME),
            description: found(CALENDAR_DESCRIPTION),
            color: found(CALENDAR_COLOR),
            etag: found(GETETAG),
            ctag: found(GETCTAG),
            sync_token: found(SYNC_TOKEN),
            calendar_data: found(CALENDAR_DATA),
            supported_components: response
                .found_prop(SUPPORTED_CALENDAR_COMPONENT_SET)
                .map(|prop| {
                    prop.children
                        .iter()
                        .filter(|child| child.name == COMP)
                        .filter_map(|child| child.attribute("name"))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            schedule_inbox: response.found_hrefs(SCHEDULE_INBOX_URL).into_iter().next(),
            schedule_outbox: response.found_hrefs(SCHEDULE_OUTBOX_URL).into_iter().next(),
        }
    }

    /// Whether the resource is a calendar collection.
    #[must_use]
    pub fn is_calendar(&self) -> bool {
        self.resource.contains(&Resource::Calendar)
    }

    /// Whether the calendar takes `component`. A server that did not name its set takes every
    /// kind (RFC 4791 section 5.2.3), so an empty [`Props::supported_components`] says yes.
    #[must_use]
    pub fn supports(&self, component: Component) -> bool {
        self.supported_components.is_empty()
            || self
                .supported_components
                .iter()
                .any(|name| name.eq_ignore_ascii_case(component.as_str()))
    }
}

impl From<&Response> for Props {
    fn from(response: &Response) -> Self {
        Props::of(response)
    }
}

fn resource(qualified: &str) -> Resource {
    match split(qualified) {
        (DAV, "collection") => Resource::Collection,
        (DAV, "principal") => Resource::Principal,
        (CALDAV, "calendar") => Resource::Calendar,
        (CALDAV, "schedule-inbox") => Resource::ScheduleInbox,
        (CALDAV, "schedule-outbox") => Resource::ScheduleOutbox,
        (_, local) => Resource::Other(local.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_multistatus;

    #[test]
    fn a_calendar_collection_is_read_with_its_extension_properties() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
            xmlns:cs="http://calendarserver.org/ns/" xmlns:ic="http://apple.com/ns/ical/">
          <d:response><d:href>/cal/work/</d:href>
          <d:propstat><d:prop>
            <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
            <d:displayname>Work</d:displayname>
            <c:calendar-description>Meetings</c:calendar-description>
            <ic:calendar-color>#FF5800FF</ic:calendar-color>
            <cs:getctag>ctag-7</cs:getctag>
            <d:sync-token>s-1</d:sync-token>
            <c:supported-calendar-component-set><c:comp name="VEVENT"/><c:comp name="VTODO"/></c:supported-calendar-component-set>
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let props = Props::from(&parse_multistatus(xml).unwrap().responses[0]);
        assert!(props.is_calendar());
        assert_eq!(props.resource, [Resource::Collection, Resource::Calendar]);
        assert_eq!(props.display_name.as_deref(), Some("Work"));
        assert_eq!(props.description.as_deref(), Some("Meetings"));
        assert_eq!(props.color.as_deref(), Some("#FF5800FF"));
        assert_eq!(props.ctag.as_deref(), Some("ctag-7"));
        assert_eq!(props.sync_token.as_deref(), Some("s-1"));
        assert_eq!(props.supported_components, ["VEVENT", "VTODO"]);
        assert!(props.supports(Component::Todo));
        assert!(!props.supports(Component::Journal));
    }

    #[test]
    fn a_principal_names_its_homes_and_scheduling_urls() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/p/me/</d:href>
          <d:propstat><d:prop>
            <d:current-user-principal><d:href>/p/me/</d:href></d:current-user-principal>
            <c:calendar-home-set><d:href>/cal/me/</d:href><d:href>/cal/shared/</d:href></c:calendar-home-set>
            <c:schedule-inbox-URL><d:href>/cal/me/inbox/</d:href></c:schedule-inbox-URL>
            <c:schedule-outbox-URL><d:href>/cal/me/outbox/</d:href></c:schedule-outbox-URL>
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let props = Props::of(&parse_multistatus(xml).unwrap().responses[0]);
        assert_eq!(props.current_user_principal.as_deref(), Some("/p/me/"));
        assert_eq!(props.calendar_home_set, ["/cal/me/", "/cal/shared/"]);
        assert_eq!(props.schedule_inbox.as_deref(), Some("/cal/me/inbox/"));
        assert_eq!(props.schedule_outbox.as_deref(), Some("/cal/me/outbox/"));
        // No component set given: every kind is taken.
        assert!(props.supported_components.is_empty());
        assert!(props.supports(Component::Event));
    }

    #[test]
    fn a_property_from_a_failed_propstat_is_absent() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/">
          <d:response><d:href>/cal/work/</d:href>
          <d:propstat><d:prop><cs:getctag/></d:prop>
            <d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response></d:multistatus>"#;
        let props = Props::of(&parse_multistatus(xml).unwrap().responses[0]);
        assert_eq!(props.ctag, None);
    }

    #[test]
    fn schedule_resource_types_are_named() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/cal/me/inbox/</d:href>
          <d:propstat><d:prop><d:resourcetype><d:collection/><c:schedule-inbox/><x:y xmlns:x="urn:x"/></d:resourcetype></d:prop>
            <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let props = Props::of(&parse_multistatus(xml).unwrap().responses[0]);
        assert_eq!(
            props.resource,
            [
                Resource::Collection,
                Resource::ScheduleInbox,
                Resource::Other("y".into())
            ]
        );
        assert!(!props.is_calendar());
    }

    #[test]
    fn component_names_round_trip() {
        for component in [
            Component::Event,
            Component::Todo,
            Component::Journal,
            Component::FreeBusy,
        ] {
            assert_eq!(Component::from_name(component.as_str()), Some(component));
        }
        assert_eq!(Component::from_name("vtodo"), Some(Component::Todo));
        assert_eq!(Component::from_name("VAVAILABILITY"), None);
    }
}
