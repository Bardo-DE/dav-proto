//! The query reports: `calendar-query` (RFC 4791 section 7.8) and `addressbook-query` (RFC 6352
//! section 8.6).
//!
//! They ask the server to filter, where a multiget names the resources and a sync-collection
//! asks for changes.
//!
//! The bodies are built as text like the others, and the reply is an ordinary multistatus
//! ([`crate::parse_multistatus`]) with each match's etag and data, read with
//! [`crate::caldav::Props`] or [`crate::carddav::Props`]. Send them as a `REPORT` with
//! `Depth: 1` ([`crate::Depth::One`]).
//!
//! Dates are the caller's text in iCalendar's UTC form (`20060104T000000Z`, RFC 4791 section
//! 9.9): this crate has no clock or calendar and does not check them. A server refuses one it
//! cannot read.

use crate::body::{HEAD, asked, escape};
use crate::caldav::Component;
use crate::names::{ADDRESS_DATA, CALDAV, CALENDAR_DATA, CARDDAV, DAV};
use std::fmt::Write as _;

/// A span of time as iCalendar writes it (RFC 4791 section 9.9). Either end may be left open,
/// but not both: a range with neither is no range, and leaves the filter out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TimeRange<'a> {
    /// The start, inclusive: `20060104T000000Z`.
    pub start: Option<&'a str>,
    /// The end, exclusive.
    pub end: Option<&'a str>,
}

/// A span to expand recurring components over (RFC 4791 section 9.6.5): each instance in it
/// comes back as a component of its own, and the `RRULE` is left out. Both ends are required.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expand<'a> {
    /// The start, inclusive: `20060103T000000Z`.
    pub start: &'a str,
    /// The end, exclusive.
    pub end: &'a str,
}

/// What a `calendar-query` asks for of each match's `calendar-data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CalendarData<'a> {
    /// No data: the etags alone, for a client that fetches what changed by multiget.
    Omit,
    /// The object as stored.
    #[default]
    Full,
    /// Recurring components expanded over a span.
    Expanded(Expand<'a>),
}

/// A `calendar-query` (RFC 4791 section 7.8): the components of one kind, optionally those that
/// overlap a span.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CalendarQuery<'a> {
    /// The kind of component to match. Objects holding one come back.
    pub component: Component,
    /// Only those overlapping this span, when set; a recurring component matches when any of
    /// its instances does.
    pub time_range: Option<TimeRange<'a>>,
    /// What to return of each match's `calendar-data`.
    pub data: CalendarData<'a>,
    /// Other properties to return, namespace-qualified as in [`crate::names`]: usually
    /// [`crate::names::GETETAG`]. `calendar-data` is [`CalendarQuery::data`]'s, and a mention
    /// of it here is left out.
    pub props: &'a [&'a str],
}

/// A `calendar-query` REPORT body.
#[must_use]
pub fn calendar_query(query: &CalendarQuery<'_>) -> String {
    let others: Vec<&str> = query
        .props
        .iter()
        .copied()
        .filter(|name| *name != CALENDAR_DATA)
        .collect();
    let mut props = asked(&others);
    match query.data {
        CalendarData::Omit => {}
        CalendarData::Full => props.push_str("<c:calendar-data/>"),
        CalendarData::Expanded(span) => {
            let _ = write!(
                props,
                r#"<c:calendar-data><c:expand start="{}" end="{}"/></c:calendar-data>"#,
                escape(span.start),
                escape(span.end)
            );
        }
    }
    let name = query.component.as_str();
    // A range with neither end says nothing, and an element of its own would be refused.
    let range = query
        .time_range
        .filter(|range| range.start.is_some() || range.end.is_some())
        .map(|range| {
            let mut out = String::from("<c:time-range");
            for (attribute, value) in [("start", range.start), ("end", range.end)] {
                if let Some(value) = value {
                    let _ = write!(out, r#" {attribute}="{}""#, escape(value));
                }
            }
            out.push_str("/>");
            out
        });
    let filter = match range {
        Some(range) => format!(r#"<c:comp-filter name="{name}">{range}</c:comp-filter>"#),
        None => format!(r#"<c:comp-filter name="{name}"/>"#),
    };
    format!(
        r#"{HEAD}<c:calendar-query xmlns:d="{DAV}" xmlns:c="{CALDAV}"><d:prop>{props}</d:prop><c:filter><c:comp-filter name="VCALENDAR">{filter}</c:comp-filter></c:filter></c:calendar-query>"#
    )
}

/// How an `addressbook-query` combines its property filters (RFC 6352 section 10.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilterTest {
    /// A card matches when any filter does.
    #[default]
    AnyOf,
    /// A card matches when every filter does.
    AllOf,
}

/// How a text match compares (RFC 6352 section 10.5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MatchType {
    /// The property is the text.
    Equals,
    /// The property has the text in it.
    #[default]
    Contains,
    /// The property starts with the text.
    StartsWith,
    /// The property ends with the text.
    EndsWith,
}

impl MatchType {
    fn as_str(self) -> &'static str {
        match self {
            MatchType::Equals => "equals",
            MatchType::Contains => "contains",
            MatchType::StartsWith => "starts-with",
            MatchType::EndsWith => "ends-with",
        }
    }
}

/// How text is compared and ordered: a collation of RFC 4790, which a server lists in its
/// `supported-collation-set` (RFC 6352 section 8.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Collation {
    /// `i;unicode-casemap`: case-insensitive over Unicode, the one `CardDAV` requires of a server
    /// and the default.
    #[default]
    UnicodeCasemap,
    /// `i;ascii-casemap`: case-insensitive for ASCII letters only.
    AsciiCasemap,
    /// `i;octet`: byte for byte.
    Octet,
}

impl Collation {
    /// The collation's identifier, as the `collation` attribute carries it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Collation::UnicodeCasemap => "i;unicode-casemap",
            Collation::AsciiCasemap => "i;ascii-casemap",
            Collation::Octet => "i;octet",
        }
    }
}

/// A `text-match` (RFC 6352 section 10.5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextMatch<'a> {
    /// The text to look for.
    pub value: &'a str,
    /// How it is compared.
    pub collation: Collation,
    /// How the property relates to it.
    pub match_type: MatchType,
    /// Match the cards where it does not hold (`negate-condition`).
    pub negate: bool,
}

impl<'a> TextMatch<'a> {
    /// A match of `value` by `match_type`, in the default collation and not negated.
    #[must_use]
    pub fn new(value: &'a str, match_type: MatchType) -> Self {
        TextMatch {
            value,
            collation: Collation::default(),
            match_type,
            negate: false,
        }
    }
}

/// A `prop-filter`: the cards with a vCard property of this name whose value matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropFilter<'a> {
    /// The vCard property: `FN`, `EMAIL`, `NICKNAME`.
    pub name: &'a str,
    /// What its value must be.
    pub text: TextMatch<'a>,
}

impl<'a> PropFilter<'a> {
    /// A filter on the property `name` with `text`.
    #[must_use]
    pub fn new(name: &'a str, text: TextMatch<'a>) -> Self {
        PropFilter { name, text }
    }
}

/// What an `addressbook-query` asks for of each match's `address-data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AddressData<'a> {
    /// No data: the etags alone.
    Omit,
    /// The card as stored.
    #[default]
    Full,
    /// Only these vCard properties (`FN`, `EMAIL`, ...); the server leaves out the rest.
    Props(&'a [&'a str]),
}

/// An `addressbook-query` (RFC 6352 section 8.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AddressbookQuery<'a> {
    /// How [`AddressbookQuery::filters`] combine.
    pub test: FilterTest,
    /// The filters; with none, every card matches.
    pub filters: &'a [PropFilter<'a>],
    /// What to return of each match's `address-data`.
    pub data: AddressData<'a>,
    /// Other properties to return, namespace-qualified as in [`crate::names`]: usually
    /// [`crate::names::GETETAG`]. `address-data` is [`AddressbookQuery::data`]'s, and a mention
    /// of it here is left out.
    pub props: &'a [&'a str],
    /// At most this many matches. A server that cut the result short says so with a 507
    /// response for the collection in the multistatus (RFC 6352 section 8.6.2), which
    /// [`crate::Response::status`] reads.
    pub limit: Option<u32>,
}

/// An `addressbook-query` REPORT body.
#[must_use]
pub fn addressbook_query(query: &AddressbookQuery<'_>) -> String {
    let others: Vec<&str> = query
        .props
        .iter()
        .copied()
        .filter(|name| *name != ADDRESS_DATA)
        .collect();
    let mut props = asked(&others);
    match query.data {
        AddressData::Omit => {}
        AddressData::Full => props.push_str("<c:address-data/>"),
        AddressData::Props(names) => {
            props.push_str("<c:address-data>");
            for name in names {
                let _ = write!(props, r#"<c:prop name="{}"/>"#, escape(name));
            }
            props.push_str("</c:address-data>");
        }
    }
    let test = match query.test {
        FilterTest::AnyOf => "anyof",
        FilterTest::AllOf => "allof",
    };
    let mut filters = String::new();
    for filter in query.filters {
        let matcher = &filter.text;
        let negate = if matcher.negate {
            r#" negate-condition="yes""#
        } else {
            ""
        };
        let _ = write!(
            filters,
            r#"<c:prop-filter name="{}"><c:text-match collation="{}" match-type="{}"{negate}>{}</c:text-match></c:prop-filter>"#,
            escape(filter.name),
            matcher.collation.as_str(),
            matcher.match_type.as_str(),
            escape(matcher.value)
        );
    }
    let limit = query
        .limit
        .map(|n| format!("<c:limit><c:nresults>{n}</c:nresults></c:limit>"))
        .unwrap_or_default();
    format!(
        r#"{HEAD}<c:addressbook-query xmlns:d="{DAV}" xmlns:c="{CARDDAV}"><d:prop>{props}</d:prop><c:filter test="{test}">{filters}</c:filter>{limit}</c:addressbook-query>"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::GETETAG;

    fn well_formed(xml: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"))
    }

    fn attr<'a>(
        doc: &'a roxmltree::Document<'_>,
        ns: &str,
        name: &str,
        attribute: &str,
    ) -> Option<&'a str> {
        doc.descendants()
            .find(|n| n.has_tag_name((ns, name)))
            .and_then(|n| n.attribute(attribute))
    }

    #[test]
    fn a_calendar_query_filters_events_by_time_range() {
        // RFC 4791 section 7.8.1, with its etag request and a plain calendar-data.
        let body = calendar_query(&CalendarQuery {
            component: Component::Event,
            time_range: Some(TimeRange {
                start: Some("20060104T000000Z"),
                end: Some("20060105T000000Z"),
            }),
            data: CalendarData::Full,
            props: &[GETETAG],
        });
        let doc = well_formed(&body);
        assert!(doc.root_element().has_tag_name((CALDAV, "calendar-query")));
        let comps: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((CALDAV, "comp-filter")))
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(comps, ["VCALENDAR", "VEVENT"]);
        assert_eq!(
            attr(&doc, CALDAV, "time-range", "start"),
            Some("20060104T000000Z")
        );
        assert_eq!(
            attr(&doc, CALDAV, "time-range", "end"),
            Some("20060105T000000Z")
        );
        let asked: Vec<(Option<&str>, &str)> = doc
            .descendants()
            .filter(|n| n.parent().is_some_and(|p| p.has_tag_name((DAV, "prop"))))
            .map(|n| (n.tag_name().namespace(), n.tag_name().name()))
            .collect();
        assert_eq!(
            asked,
            [(Some(DAV), "getetag"), (Some(CALDAV), "calendar-data")]
        );
    }

    #[test]
    fn a_todo_query_with_one_end_open_and_expansion() {
        let body = calendar_query(&CalendarQuery {
            component: Component::Todo,
            time_range: Some(TimeRange {
                start: Some("20060103T000000Z"),
                end: None,
            }),
            data: CalendarData::Expanded(Expand {
                start: "20060103T000000Z",
                end: "20060105T000000Z",
            }),
            // Named here as well as in `data`: it is asked for once, with its expansion.
            props: &[GETETAG, CALENDAR_DATA],
        });
        let doc = well_formed(&body);
        assert!(doc.descendants().any(
            |n| n.has_tag_name((CALDAV, "comp-filter")) && n.attribute("name") == Some("VTODO")
        ));
        assert_eq!(
            attr(&doc, CALDAV, "time-range", "start"),
            Some("20060103T000000Z")
        );
        assert_eq!(attr(&doc, CALDAV, "time-range", "end"), None);
        assert_eq!(
            attr(&doc, CALDAV, "expand", "start"),
            Some("20060103T000000Z")
        );
        assert_eq!(
            attr(&doc, CALDAV, "expand", "end"),
            Some("20060105T000000Z")
        );
        let data = doc
            .descendants()
            .filter(|n| n.has_tag_name((CALDAV, "calendar-data")))
            .count();
        assert_eq!(data, 1);
    }

    #[test]
    fn a_calendar_query_without_a_range_or_data() {
        let body = calendar_query(&CalendarQuery {
            data: CalendarData::Omit,
            props: &[GETETAG],
            ..CalendarQuery::default()
        });
        let doc = well_formed(&body);
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((CALDAV, "time-range")))
        );
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((CALDAV, "calendar-data")))
        );
        // A range with neither end is no range.
        let empty = calendar_query(&CalendarQuery {
            time_range: Some(TimeRange::default()),
            ..CalendarQuery::default()
        });
        assert!(
            !well_formed(&empty)
                .descendants()
                .any(|n| n.has_tag_name((CALDAV, "time-range")))
        );
    }

    #[test]
    fn dates_are_escaped_into_attributes() {
        let body = calendar_query(&CalendarQuery {
            time_range: Some(TimeRange {
                start: Some("a\"b<c"),
                end: None,
            }),
            ..CalendarQuery::default()
        });
        assert_eq!(
            attr(&well_formed(&body), CALDAV, "time-range", "start"),
            Some("a\"b<c")
        );
    }

    #[test]
    fn an_addressbook_query_matches_text_in_properties() {
        // RFC 6352 section 8.6.4: FN or EMAIL contains the text.
        let filters = [
            PropFilter::new("FN", TextMatch::new("daboo", MatchType::Contains)),
            PropFilter::new("EMAIL", TextMatch::new("daboo", MatchType::Contains)),
        ];
        let body = addressbook_query(&AddressbookQuery {
            test: FilterTest::AnyOf,
            filters: &filters,
            data: AddressData::Props(&["VERSION", "UID", "FN", "EMAIL"]),
            props: &[GETETAG],
            limit: None,
        });
        let doc = well_formed(&body);
        assert!(
            doc.root_element()
                .has_tag_name((CARDDAV, "addressbook-query"))
        );
        assert_eq!(attr(&doc, CARDDAV, "filter", "test"), Some("anyof"));
        let names: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((CARDDAV, "prop-filter")))
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(names, ["FN", "EMAIL"]);
        assert_eq!(
            attr(&doc, CARDDAV, "text-match", "collation"),
            Some("i;unicode-casemap")
        );
        assert_eq!(
            attr(&doc, CARDDAV, "text-match", "match-type"),
            Some("contains")
        );
        assert_eq!(attr(&doc, CARDDAV, "text-match", "negate-condition"), None);
        let returned: Vec<&str> = doc
            .descendants()
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.has_tag_name((CARDDAV, "address-data")))
            })
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(returned, ["VERSION", "UID", "FN", "EMAIL"]);
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((CARDDAV, "limit")))
        );
    }

    #[test]
    fn a_negated_match_a_collation_and_a_limit() {
        let filters = [PropFilter::new(
            "NICKNAME",
            TextMatch {
                value: "m&e",
                collation: Collation::Octet,
                match_type: MatchType::StartsWith,
                negate: true,
            },
        )];
        let body = addressbook_query(&AddressbookQuery {
            test: FilterTest::AllOf,
            filters: &filters,
            data: AddressData::Omit,
            props: &[GETETAG],
            limit: Some(2),
        });
        let doc = well_formed(&body);
        assert_eq!(attr(&doc, CARDDAV, "filter", "test"), Some("allof"));
        assert_eq!(
            attr(&doc, CARDDAV, "text-match", "collation"),
            Some("i;octet")
        );
        assert_eq!(
            attr(&doc, CARDDAV, "text-match", "match-type"),
            Some("starts-with")
        );
        assert_eq!(
            attr(&doc, CARDDAV, "text-match", "negate-condition"),
            Some("yes")
        );
        let text = doc
            .descendants()
            .find(|n| n.has_tag_name((CARDDAV, "text-match")))
            .and_then(|n| n.text());
        assert_eq!(text, Some("m&e"));
        let limit = doc
            .descendants()
            .find(|n| n.has_tag_name((CARDDAV, "nresults")))
            .and_then(|n| n.text());
        assert_eq!(limit, Some("2"));
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((CARDDAV, "address-data")))
        );
    }

    #[test]
    fn a_query_with_no_filters_matches_every_card() {
        let body = addressbook_query(&AddressbookQuery::default());
        let doc = well_formed(&body);
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((CARDDAV, "filter")))
        );
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((CARDDAV, "prop-filter")))
        );
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((CARDDAV, "address-data")))
        );
    }
}
