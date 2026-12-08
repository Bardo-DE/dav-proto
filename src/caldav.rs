//! `CalDAV` (RFC 4791): calendar queries, making calendars, and a typed view of a calendar's
//! properties.
//!
//! Besides the standard `CalDAV` properties, [`Props`] reads Apple's `calendar-color` and the
//! `CalendarServer` `getctag`, which Nextcloud, iCloud, Radicale and others serve.

use crate::xml::{HEAD, XML_TYPE, asked, escape, push_unique};
use crate::{Depth, ETag, PropName, Request, Resource, Response, ns};
use std::fmt::{self, Write as _};

/// A kind of iCalendar component.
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
    /// The component's name as iCalendar writes it: `VEVENT`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Component::Event => "VEVENT",
            Component::Todo => "VTODO",
            Component::Journal => "VJOURNAL",
            Component::FreeBusy => "VFREEBUSY",
        }
    }

    /// The component a name stands for, whatever its case. `None` for a kind this crate has
    /// no name for, such as `VAVAILABILITY`.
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

impl fmt::Display for Component {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The `CalDAV` properties of one [`Response`], as far as the server returned them.
///
/// A property the server did not return is `None` or empty, never a guess.
///
/// ```
/// use dav_proto::{Multistatus, caldav};
///
/// let body = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
///   <d:response><d:href>/cal/work/</d:href><d:propstat><d:prop>
///     <d:resourcetype><d:collection/><c:calendar/></d:resourcetype>
///     <d:displayname>Work</d:displayname>
///   </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
/// </d:multistatus>"#;
/// let reply: Multistatus = body.parse()?;
/// let props = caldav::Props::of(&reply.responses()[0]);
/// assert!(props.is_calendar());
/// assert_eq!(props.display_name.as_deref(), Some("Work"));
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Props {
    /// The kinds named in `resourcetype`.
    pub resource: Vec<Resource>,
    /// `current-user-principal`: the principal's href.
    pub current_user_principal: Option<String>,
    /// `calendar-home-set`: the collections that hold the principal's calendars.
    pub calendar_home_set: Vec<String>,
    /// `displayname`.
    pub display_name: Option<String>,
    /// `calendar-description`.
    pub description: Option<String>,
    /// Apple's `calendar-color`, as the server writes it (`#FF5800FF`).
    pub color: Option<String>,
    /// `getetag`.
    pub etag: Option<ETag>,
    /// `getctag`, the `CalendarServer` collection tag.
    pub ctag: Option<String>,
    /// `sync-token` of the collection.
    pub sync_token: Option<String>,
    /// `calendar-data`: the object as iCalendar text.
    pub calendar_data: Option<String>,
    /// The names in `supported-calendar-component-set` (`VEVENT`, `VTODO`, ...), as written.
    /// Empty when the server did not give the property.
    pub supported_components: Vec<String>,
    /// `schedule-inbox-URL` (RFC 6638): the principal's scheduling inbox.
    pub schedule_inbox: Option<String>,
    /// `schedule-outbox-URL` (RFC 6638): the principal's scheduling outbox.
    pub schedule_outbox: Option<String>,
}

impl Props {
    /// The properties `response` returned with a 2xx status.
    #[must_use]
    pub fn of(response: &Response) -> Self {
        let text = |name: &PropName| response.value(name).map(str::to_owned);
        let href = |name: &PropName| response.first_href(name).map(str::to_owned);
        Props {
            resource: response.resources(),
            current_user_principal: href(&PropName::CURRENT_USER_PRINCIPAL),
            calendar_home_set: response
                .hrefs(&PropName::CALENDAR_HOME_SET)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            display_name: text(&PropName::DISPLAYNAME),
            description: text(&PropName::CALENDAR_DESCRIPTION),
            color: text(&PropName::CALENDAR_COLOR),
            etag: response.value(&PropName::GETETAG).map(ETag::from),
            ctag: text(&PropName::GETCTAG),
            sync_token: text(&PropName::SYNC_TOKEN),
            calendar_data: text(&PropName::CALENDAR_DATA),
            supported_components: response
                .found_prop(&PropName::SUPPORTED_CALENDAR_COMPONENT_SET)
                .map(|prop| {
                    prop.children
                        .iter()
                        .filter(|child| child.name.is(ns::CALDAV, "comp"))
                        .filter_map(|child| child.attribute("name"))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            schedule_inbox: href(&PropName::SCHEDULE_INBOX_URL),
            schedule_outbox: href(&PropName::SCHEDULE_OUTBOX_URL),
        }
    }

    /// Whether the resource is a calendar collection.
    #[must_use]
    pub fn is_calendar(&self) -> bool {
        self.resource.contains(&Resource::Calendar)
    }

    /// Whether the calendar takes `component`. A server that did not name its set takes every
    /// kind (RFC 4791 section 5.2.3), so an empty set says yes.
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Data {
    Omit,
    #[default]
    Full,
    Expanded {
        start: String,
        end: String,
    },
}

/// Builds a `calendar-query` `REPORT` (RFC 4791 section 7.8), which asks the server for the
/// objects of one component kind, optionally those in a time range.
///
/// Each match comes back with its `getetag` and its `calendar-data`. Dates are iCalendar UTC
/// text such as `20260105T000000Z`; this crate has no clock and does not check them.
///
/// ```
/// use dav_proto::caldav::CalendarQuery;
///
/// let request = CalendarQuery::new("/dav/cal/work/")
///     .events()
///     .between("20260101T000000Z", "20260201T000000Z")
///     .build();
/// assert_eq!(request.method(), "REPORT");
/// assert!(request.body().contains(r#"<c:time-range start="20260101T000000Z""#));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct CalendarQuery {
    path: String,
    component: Component,
    start: Option<String>,
    end: Option<String>,
    data: Data,
    props: Vec<PropName>,
}

impl CalendarQuery {
    /// A query of the calendar at `path`, for events.
    pub fn new(path: impl Into<String>) -> Self {
        CalendarQuery {
            path: path.into(),
            component: Component::Event,
            start: None,
            end: None,
            data: Data::Full,
            props: Vec::new(),
        }
    }

    /// Matches objects holding this kind of component.
    pub fn component(mut self, component: Component) -> Self {
        self.component = component;
        self
    }

    /// Matches events. This is the default.
    pub fn events(self) -> Self {
        self.component(Component::Event)
    }

    /// Matches to-dos.
    pub fn todos(self) -> Self {
        self.component(Component::Todo)
    }

    /// Matches components that overlap the time from `start` up to `end`. A recurring
    /// component matches when any of its instances does.
    pub fn between(self, start: impl Into<String>, end: impl Into<String>) -> Self {
        self.after(start).before(end)
    }

    /// Matches components that end after `start`, with no upper limit.
    pub fn after(mut self, start: impl Into<String>) -> Self {
        self.start = Some(start.into());
        self
    }

    /// Matches components that start before `end`, with no lower limit.
    pub fn before(mut self, end: impl Into<String>) -> Self {
        self.end = Some(end.into());
        self
    }

    /// Returns each recurring component as one component per instance between `start` and
    /// `end`, with no `RRULE` (RFC 4791 section 9.6.5).
    pub fn expand(mut self, start: impl Into<String>, end: impl Into<String>) -> Self {
        self.data = Data::Expanded {
            start: start.into(),
            end: end.into(),
        };
        self
    }

    /// Returns the etags alone, without `calendar-data`.
    pub fn without_data(mut self) -> Self {
        self.data = Data::Omit;
        self
    }

    /// Asks for one more property of each match.
    pub fn prop(mut self, name: PropName) -> Self {
        push_unique(&mut self.props, name);
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut wanted = vec![PropName::GETETAG];
        for name in self.props {
            if name != PropName::CALENDAR_DATA {
                push_unique(&mut wanted, name);
            }
        }
        let mut props = asked(&wanted);
        match &self.data {
            Data::Omit => {}
            Data::Full => props.push_str("<c:calendar-data/>"),
            Data::Expanded { start, end } => {
                let _ = write!(
                    props,
                    r#"<c:calendar-data><c:expand start="{}" end="{}"/></c:calendar-data>"#,
                    escape(start),
                    escape(end)
                );
            }
        }
        let name = self.component.as_str();
        let filter = if self.start.is_some() || self.end.is_some() {
            let mut range = String::from("<c:time-range");
            for (attribute, value) in [("start", &self.start), ("end", &self.end)] {
                if let Some(value) = value {
                    let _ = write!(range, r#" {attribute}="{}""#, escape(value));
                }
            }
            range.push_str("/>");
            format!(r#"<c:comp-filter name="{name}">{range}</c:comp-filter>"#)
        } else {
            format!(r#"<c:comp-filter name="{name}"/>"#)
        };
        let body = format!(
            r#"{HEAD}<c:calendar-query xmlns:d="{}" xmlns:c="{}"><d:prop>{props}</d:prop><c:filter><c:comp-filter name="VCALENDAR">{filter}</c:comp-filter></c:filter></c:calendar-query>"#,
            ns::DAV,
            ns::CALDAV
        );
        Request::xml("REPORT", self.path, Some(Depth::One), body)
    }
}

impl From<CalendarQuery> for Request {
    fn from(builder: CalendarQuery) -> Self {
        builder.build()
    }
}

/// Builds a `MKCALENDAR` request (RFC 4791 section 5.3.1), which makes a calendar.
///
/// ```
/// use dav_proto::caldav::{Component, MakeCalendar};
///
/// let request = MakeCalendar::new("/dav/cal/tasks/")
///     .display_name("Tasks")
///     .component(Component::Todo)
///     .build();
/// assert_eq!(request.method(), "MKCALENDAR");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct MakeCalendar {
    path: String,
    display_name: Option<String>,
    description: Option<String>,
    components: Vec<Component>,
}

impl MakeCalendar {
    /// A new calendar at `path`.
    pub fn new(path: impl Into<String>) -> Self {
        MakeCalendar {
            path: path.into(),
            display_name: None,
            description: None,
            components: Vec::new(),
        }
    }

    /// Sets the name shown to the user.
    pub fn display_name(mut self, name: impl Into<String>) -> Self {
        self.display_name = Some(name.into());
        self
    }

    /// Sets the description.
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Lets the calendar take this kind of component. With none named, the server decides
    /// and usually takes every kind.
    pub fn component(mut self, component: Component) -> Self {
        if !self.components.contains(&component) {
            self.components.push(component);
        }
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut props = String::new();
        element(&mut props, "d:displayname", self.display_name.as_deref());
        element(
            &mut props,
            "c:calendar-description",
            self.description.as_deref(),
        );
        if !self.components.is_empty() {
            props.push_str("<c:supported-calendar-component-set>");
            for component in &self.components {
                let _ = write!(props, r#"<c:comp name="{}"/>"#, component.as_str());
            }
            props.push_str("</c:supported-calendar-component-set>");
        }
        let body = format!(
            r#"{HEAD}<c:mkcalendar xmlns:d="{}" xmlns:c="{}"><d:set><d:prop>{props}</d:prop></d:set></c:mkcalendar>"#,
            ns::DAV,
            ns::CALDAV
        );
        Request::new("MKCALENDAR", self.path)
            .with_header("Content-Type", XML_TYPE)
            .with_body(body)
    }
}

impl From<MakeCalendar> for Request {
    fn from(builder: MakeCalendar) -> Self {
        builder.build()
    }
}

/// `<tag>text</tag>` appended to `out`, when there is a text.
fn element(out: &mut String, tag: &str, text: Option<&str>) {
    if let Some(text) = text {
        let _ = write!(out, "<{tag}>{}</{tag}>", escape(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Multistatus;

    fn well_formed(xml: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"))
    }

    fn attr<'a>(
        doc: &'a roxmltree::Document<'_>,
        namespace: &str,
        name: &str,
        attribute: &str,
    ) -> Option<&'a str> {
        doc.descendants()
            .find(|n| n.has_tag_name((namespace, name)))
            .and_then(|n| n.attribute(attribute))
    }

    fn props_of(xml: &str) -> Props {
        Props::of(&xml.parse::<Multistatus>().unwrap().responses()[0])
    }

    #[test]
    fn a_calendar_query_filters_events_by_time_range() {
        // RFC 4791 section 7.8.1.
        let request = CalendarQuery::new("/cal/")
            .events()
            .between("20060104T000000Z", "20060105T000000Z")
            .build();
        assert_eq!(request.header("Depth"), Some("1"));
        let doc = well_formed(request.body());
        assert!(
            doc.root_element()
                .has_tag_name((ns::CALDAV, "calendar-query"))
        );
        let comps: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((ns::CALDAV, "comp-filter")))
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(comps, ["VCALENDAR", "VEVENT"]);
        assert_eq!(
            attr(&doc, ns::CALDAV, "time-range", "start"),
            Some("20060104T000000Z")
        );
        assert_eq!(
            attr(&doc, ns::CALDAV, "time-range", "end"),
            Some("20060105T000000Z")
        );
        let asked: Vec<(Option<&str>, &str)> = doc
            .descendants()
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.has_tag_name((ns::DAV, "prop")))
            })
            .map(|n| (n.tag_name().namespace(), n.tag_name().name()))
            .collect();
        assert_eq!(
            asked,
            [
                (Some(ns::DAV), "getetag"),
                (Some(ns::CALDAV), "calendar-data")
            ]
        );
    }

    #[test]
    fn a_todo_query_with_one_end_open_and_expansion() {
        let request = CalendarQuery::new("/cal/")
            .todos()
            .after("20060103T000000Z")
            .expand("20060103T000000Z", "20060105T000000Z")
            // Named here as well as asked by default: it is asked for once, with its expansion.
            .prop(PropName::CALENDAR_DATA)
            .build();
        let doc = well_formed(request.body());
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((ns::CALDAV, "comp-filter"))
                    && n.attribute("name") == Some("VTODO"))
        );
        assert_eq!(
            attr(&doc, ns::CALDAV, "time-range", "start"),
            Some("20060103T000000Z")
        );
        assert_eq!(attr(&doc, ns::CALDAV, "time-range", "end"), None);
        assert_eq!(
            attr(&doc, ns::CALDAV, "expand", "end"),
            Some("20060105T000000Z")
        );
        let data = doc
            .descendants()
            .filter(|n| n.has_tag_name((ns::CALDAV, "calendar-data")))
            .count();
        assert_eq!(data, 1);
    }

    #[test]
    fn a_calendar_query_without_a_range_or_data() {
        let request = CalendarQuery::new("/cal/").without_data().build();
        let doc = well_formed(request.body());
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((ns::CALDAV, "time-range")))
        );
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((ns::CALDAV, "calendar-data")))
        );
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((ns::DAV, "getetag")))
        );
    }

    #[test]
    fn dates_are_escaped_into_attributes() {
        let request = CalendarQuery::new("/cal/").after("a\"b<c'd").build();
        assert_eq!(
            attr(
                &well_formed(request.body()),
                ns::CALDAV,
                "time-range",
                "start"
            ),
            Some("a\"b<c'd")
        );
    }

    #[test]
    fn a_mkcalendar_sets_its_name_and_components() {
        let request = MakeCalendar::new("/home/lisa/calendars/events/")
            .display_name("Lisa's Events")
            .description("Calendar restricted to events.")
            .component(Component::Event)
            .component(Component::Todo)
            .component(Component::Todo)
            .build();
        assert_eq!(request.method(), "MKCALENDAR");
        assert_eq!(request.header("Content-Type"), Some(XML_TYPE));
        let doc = well_formed(request.body());
        assert!(doc.root_element().has_tag_name((ns::CALDAV, "mkcalendar")));
        let comps: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((ns::CALDAV, "comp")))
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(comps, ["VEVENT", "VTODO"]);
        let name = doc
            .descendants()
            .find(|n| n.has_tag_name((ns::DAV, "displayname")))
            .and_then(|n| n.text());
        assert_eq!(name, Some("Lisa's Events"));
        let open = MakeCalendar::new("/c/").build();
        assert!(!open.body().contains("supported-calendar-component-set"));
        well_formed(open.body());
    }

    #[test]
    fn a_calendar_collection_is_read_with_its_extension_properties() {
        let props = props_of(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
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
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        );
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
        let props = props_of(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/p/me/</d:href>
          <d:propstat><d:prop>
            <d:current-user-principal><d:href>/p/me/</d:href></d:current-user-principal>
            <c:calendar-home-set><d:href>/cal/me/</d:href><d:href>/cal/shared/</d:href></c:calendar-home-set>
            <c:schedule-inbox-URL><d:href>/cal/me/inbox/</d:href></c:schedule-inbox-URL>
            <c:schedule-outbox-URL><d:href>/cal/me/outbox/</d:href></c:schedule-outbox-URL>
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        );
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
        let props = props_of(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:cs="http://calendarserver.org/ns/">
          <d:response><d:href>/cal/work/</d:href>
          <d:propstat><d:prop><cs:getctag/></d:prop>
            <d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response></d:multistatus>"#,
        );
        assert_eq!(props.ctag, None);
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
