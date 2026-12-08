//! `CalDAV` (RFC 4791): calendar queries, making calendars, and a typed view of a calendar's
//! properties.
//!
//! Besides the standard `CalDAV` properties, [`CalendarProperties`] reads Apple's
//! `calendar-color` and the `CalendarServer` `getctag`, which Nextcloud, iCloud, Radicale and
//! others serve.

use crate::xml::{HEAD, XML_TYPE, asked, escape, push_unique};
use crate::{Depth, ETag, Error, PropertyName, Request, ResourceType, Response, SyncToken, ns};
use std::fmt::{self, Write as _};
use std::str::FromStr;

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
}

impl fmt::Display for Component {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Component {
    type Err = Error;

    /// Reads a component name, whatever its case. A kind this crate has no name for, such as
    /// `VAVAILABILITY`, is [`Error::UnknownComponent`].
    fn from_str(name: &str) -> Result<Self, Error> {
        const ALL: [Component; 4] = [
            Component::Event,
            Component::Todo,
            Component::Journal,
            Component::FreeBusy,
        ];
        ALL.into_iter()
            .find(|c| c.as_str().eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| Error::UnknownComponent(name.to_owned()))
    }
}

/// A time in UTC as iCalendar writes it: `20060104T000000Z`.
///
/// The crate has no clock and no time zones. This only holds a time that is well formed and
/// real (month 1 to 12, a day the month has, hour 0 to 23, minute 0 to 59, second 0 to 60,
/// which allows a leap second), so a query never carries a malformed date.
///
/// ```
/// use dav_proto::caldav::UtcDateTime;
///
/// let start: UtcDateTime = "20060104T000000Z".parse()?;
/// assert_eq!(start, UtcDateTime::new(2006, 1, 4, 0, 0, 0)?);
/// assert_eq!(start.to_string(), "20060104T000000Z");
/// assert!("20060230T000000Z".parse::<UtcDateTime>().is_err());
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UtcDateTime {
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
}

impl UtcDateTime {
    /// A time from its parts: year 0 to 9999, month 1 to 12, and so on.
    ///
    /// # Errors
    ///
    /// Fails with [`Error::InvalidDateTime`] when a part is out of range, or the day is not one
    /// the month has.
    pub fn new(
        year: u16,
        month: u8,
        day: u8,
        hour: u8,
        minute: u8,
        second: u8,
    ) -> Result<Self, Error> {
        let valid = year <= 9999
            && (1..=12).contains(&month)
            && day >= 1
            && day <= days_in_month(year, month)
            && hour <= 23
            && minute <= 59
            && second <= 60;
        if valid {
            Ok(UtcDateTime {
                year,
                month,
                day,
                hour,
                minute,
                second,
            })
        } else {
            Err(Error::InvalidDateTime(format!(
                "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"
            )))
        }
    }

    /// The year.
    #[must_use]
    pub fn year(self) -> u16 {
        self.year
    }

    /// The month, 1 to 12.
    #[must_use]
    pub fn month(self) -> u8 {
        self.month
    }

    /// The day of the month, from 1.
    #[must_use]
    pub fn day(self) -> u8 {
        self.day
    }

    /// The hour, 0 to 23.
    #[must_use]
    pub fn hour(self) -> u8 {
        self.hour
    }

    /// The minute, 0 to 59.
    #[must_use]
    pub fn minute(self) -> u8 {
        self.minute
    }

    /// The second, 0 to 60.
    #[must_use]
    pub fn second(self) -> u8 {
        self.second
    }
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl fmt::Display for UtcDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

impl FromStr for UtcDateTime {
    type Err = Error;

    /// Reads `YYYYMMDDTHHMMSSZ`, nothing else.
    fn from_str(text: &str) -> Result<Self, Error> {
        let invalid = || Error::InvalidDateTime(text.to_owned());
        let shaped = text.len() == 16
            && text.bytes().enumerate().all(|(i, b)| match i {
                8 => b == b'T',
                15 => b == b'Z',
                _ => b.is_ascii_digit(),
            });
        if !shaped {
            return Err(invalid());
        }
        let part = |from: usize, to: usize| text.get(from..to)?.parse::<u16>().ok();
        let narrow = |value: Option<u16>| value.and_then(|v| u8::try_from(v).ok());
        UtcDateTime::new(
            part(0, 4).ok_or_else(invalid)?,
            narrow(part(4, 6)).ok_or_else(invalid)?,
            narrow(part(6, 8)).ok_or_else(invalid)?,
            narrow(part(9, 11)).ok_or_else(invalid)?,
            narrow(part(11, 13)).ok_or_else(invalid)?,
            narrow(part(13, 15)).ok_or_else(invalid)?,
        )
        .map_err(|_error| invalid())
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
/// let props = caldav::CalendarProperties::from(&reply.responses()[0]);
/// assert!(props.is_calendar());
/// assert_eq!(props.display_name.as_deref(), Some("Work"));
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct CalendarProperties {
    /// The kinds named in `resourcetype`.
    pub resource_types: Vec<ResourceType>,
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
    pub sync_token: Option<SyncToken>,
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

impl From<&Response> for CalendarProperties {
    /// The properties `response` returned with a 2xx status.
    fn from(response: &Response) -> Self {
        let text = |name: &PropertyName| response.value(name).map(str::to_owned);
        let href = |name: &PropertyName| response.first_href(name).map(str::to_owned);
        CalendarProperties {
            resource_types: response.resource_types(),
            current_user_principal: href(&PropertyName::CURRENT_USER_PRINCIPAL),
            calendar_home_set: response
                .hrefs(&PropertyName::CALENDAR_HOME_SET)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            display_name: text(&PropertyName::DISPLAYNAME),
            description: text(&PropertyName::CALENDAR_DESCRIPTION),
            color: text(&PropertyName::CALENDAR_COLOR),
            etag: response.value(&PropertyName::GETETAG).map(ETag::from),
            ctag: text(&PropertyName::GETCTAG),
            sync_token: text(&PropertyName::SYNC_TOKEN).map(SyncToken::from),
            calendar_data: text(&PropertyName::CALENDAR_DATA),
            supported_components: response
                .found_prop(&PropertyName::SUPPORTED_CALENDAR_COMPONENT_SET)
                .map(|prop| {
                    prop.children
                        .iter()
                        .filter(|child| child.name.is(ns::CALDAV, "comp"))
                        .filter_map(|child| child.attribute("name"))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            schedule_inbox: href(&PropertyName::SCHEDULE_INBOX_URL),
            schedule_outbox: href(&PropertyName::SCHEDULE_OUTBOX_URL),
        }
    }
}

impl CalendarProperties {
    /// Whether the resource is a calendar collection.
    #[must_use]
    pub fn is_calendar(&self) -> bool {
        self.resource_types.contains(&ResourceType::Calendar)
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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Data {
    Omit,
    #[default]
    Full,
    Expanded {
        start: UtcDateTime,
        end: UtcDateTime,
    },
}

/// Builds a `calendar-query` `REPORT` (RFC 4791 section 7.8), which asks the server for the
/// objects of one component kind, optionally those in a time range.
///
/// Each match comes back with its `getetag` and its `calendar-data`. Times are
/// [`UtcDateTime`] values, iCalendar UTC times such as `20260105T000000Z`.
///
/// ```
/// use dav_proto::caldav::{CalendarQuery, UtcDateTime};
///
/// let start: UtcDateTime = "20260101T000000Z".parse()?;
/// let end: UtcDateTime = "20260201T000000Z".parse()?;
/// let request = CalendarQuery::new("/dav/cal/work/")
///     .events()
///     .time_range(start, end)
///     .build();
/// assert_eq!(request.method(), "REPORT");
/// assert!(request.body().contains(r#"<c:time-range start="20260101T000000Z""#));
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct CalendarQuery {
    uri: String,
    component: Component,
    start: Option<UtcDateTime>,
    end: Option<UtcDateTime>,
    data: Data,
    props: Vec<PropertyName>,
}

impl CalendarQuery {
    /// A query of the calendar at `uri`, for events.
    pub fn new(uri: impl Into<String>) -> Self {
        CalendarQuery {
            uri: uri.into(),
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

    /// Matches components that overlap the time from `start` up to `end` (RFC 4791 section
    /// 9.9). A recurring component matches when any of its instances does.
    ///
    /// Either end may be `None` to leave it open: with no `end` the range has no upper limit
    /// (components that end after `start`), and with no `start` no lower limit (components
    /// that start before `end`). With both `None` there is no time range.
    pub fn time_range(
        mut self,
        start: impl Into<Option<UtcDateTime>>,
        end: impl Into<Option<UtcDateTime>>,
    ) -> Self {
        self.start = start.into();
        self.end = end.into();
        self
    }

    /// Returns each recurring component as one component per instance between `start` and
    /// `end`, with no `RRULE` (RFC 4791 section 9.6.5).
    pub fn expand(mut self, start: UtcDateTime, end: UtcDateTime) -> Self {
        self.data = Data::Expanded { start, end };
        self
    }

    /// Returns the etags alone, without `calendar-data`.
    pub fn without_calendar_data(mut self) -> Self {
        self.data = Data::Omit;
        self
    }

    /// Asks for one more property of each match.
    pub fn property(mut self, name: PropertyName) -> Self {
        push_unique(&mut self.props, name);
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut wanted = vec![PropertyName::GETETAG];
        for name in self.props {
            if name != PropertyName::CALENDAR_DATA {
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
                    r#"<c:calendar-data><c:expand start="{start}" end="{end}"/></c:calendar-data>"#
                );
            }
        }
        let name = self.component.as_str();
        let filter = if self.start.is_some() || self.end.is_some() {
            let mut range = String::from("<c:time-range");
            for (attribute, value) in [("start", self.start), ("end", self.end)] {
                if let Some(value) = value {
                    let _ = write!(range, r#" {attribute}="{value}""#);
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
        Request::xml("REPORT", self.uri, Some(Depth::One), body)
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
    uri: String,
    display_name: Option<String>,
    description: Option<String>,
    components: Vec<Component>,
}

impl MakeCalendar {
    /// A new calendar at `uri`.
    pub fn new(uri: impl Into<String>) -> Self {
        MakeCalendar {
            uri: uri.into(),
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
        Request::new("MKCALENDAR", self.uri)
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

    fn time(text: &str) -> UtcDateTime {
        text.parse().unwrap()
    }

    fn props_of(xml: &str) -> CalendarProperties {
        CalendarProperties::from(&xml.parse::<Multistatus>().unwrap().responses()[0])
    }

    #[test]
    fn a_calendar_query_filters_events_by_time_range() {
        // RFC 4791 section 7.8.1.
        let request = CalendarQuery::new("/cal/")
            .events()
            .time_range(time("20060104T000000Z"), time("20060105T000000Z"))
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
            .time_range(time("20060103T000000Z"), None::<UtcDateTime>)
            .expand(time("20060103T000000Z"), time("20060105T000000Z"))
            // Named here as well as asked by default: it is asked for once, with its expansion.
            .property(PropertyName::CALENDAR_DATA)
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
        let request = CalendarQuery::new("/cal/").without_calendar_data().build();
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
    fn a_range_with_no_ends_is_no_range() {
        let request = CalendarQuery::new("/cal/")
            .time_range(time("20060103T000000Z"), time("20060104T000000Z"))
            .time_range(None::<UtcDateTime>, None::<UtcDateTime>)
            .build();
        assert!(!request.body().contains("time-range"));
        let before = CalendarQuery::new("/cal/")
            .time_range(None::<UtcDateTime>, time("20060104T000000Z"))
            .build();
        let doc = well_formed(before.body());
        assert_eq!(attr(&doc, ns::CALDAV, "time-range", "start"), None);
        assert_eq!(
            attr(&doc, ns::CALDAV, "time-range", "end"),
            Some("20060104T000000Z")
        );
    }

    #[test]
    fn times_are_checked_when_they_are_made() {
        let t = UtcDateTime::new(2006, 1, 4, 23, 59, 60).unwrap();
        assert_eq!(t.to_string(), "20060104T235960Z");
        assert_eq!((t.year(), t.month(), t.day()), (2006, 1, 4));
        assert_eq!((t.hour(), t.minute(), t.second()), (23, 59, 60));
        assert!(time("20060104T000000Z") < time("20060104T000001Z"));
        assert!(UtcDateTime::new(2024, 2, 29, 0, 0, 0).is_ok());
        for bad in [
            "",
            "20060104",
            "20060104T000000",
            "20060104t000000Z",
            "2006-01-04T00:00:00Z",
            "+0060104T000000Z",
            "20061304T000000Z",
            "20060001T000000Z",
            "20060230T000000Z",
            "20230229T000000Z",
            "19000229T000000Z",
            "20060104T240000Z",
            "20060104T006000Z",
            "20060104T000061Z",
            "2006010\u{e9}T000000Z",
        ] {
            assert_eq!(
                bad.parse::<UtcDateTime>(),
                Err(Error::InvalidDateTime(bad.to_owned())),
                "{bad}"
            );
        }
        assert!(UtcDateTime::new(2006, 0, 1, 0, 0, 0).is_err());
        assert!(UtcDateTime::new(10_000, 1, 1, 0, 0, 0).is_err());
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
        assert_eq!(
            props.resource_types,
            [ResourceType::Collection, ResourceType::Calendar]
        );
        assert_eq!(props.display_name.as_deref(), Some("Work"));
        assert_eq!(props.description.as_deref(), Some("Meetings"));
        assert_eq!(props.color.as_deref(), Some("#FF5800FF"));
        assert_eq!(props.ctag.as_deref(), Some("ctag-7"));
        assert_eq!(props.sync_token, Some(SyncToken::from("s-1")));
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
        assert_eq!(props.supported_components, Vec::<String>::new());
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
            assert_eq!(component.as_str().parse::<Component>(), Ok(component));
            assert_eq!(component.to_string(), component.as_str());
        }
        assert_eq!(" vtodo ".parse::<Component>(), Ok(Component::Todo));
        assert_eq!(
            "VAVAILABILITY".parse::<Component>(),
            Err(Error::UnknownComponent("VAVAILABILITY".into()))
        );
    }
}
