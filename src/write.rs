//! Writes: `PUT` of an object, `DELETE`, the extended `MKCOL` of an address book and `MKCALENDAR`.
//!
//! A request is a [`Write`], a value of what to send: the method, the path, the headers and the
//! body. The caller sends it with whatever HTTP client it has; with the `http` feature, the
//! `http` module builds the same requests as `http::Request<String>`. The extended `MKCOL` is
//! RFC 5689 as RFC 6352 section 6.3.1 uses it, and `MKCALENDAR` is RFC 4791 section 5.3.1.
//!
//! What makes a write safe is its [`Condition`]: a `PUT` that must not overwrite
//! (`If-None-Match: *`), or must replace only the version last read (`If-Match: <etag>`, RFC
//! 9110 section 13.1.1). A write another client got to first fails with 412
//! ([`Outcome::PreconditionFailed`]) instead of undoing theirs. The reply is read by
//! [`Written::read`], and the body of a refusal by [`crate::parse_error`].

use crate::body::{HEAD, escape};
use crate::caldav::Component;
use crate::names::{CALDAV, CARDDAV, DAV};
use std::fmt::Write as _;

const XML: &str = "application/xml; charset=utf-8";

/// What an object is, which decides the `Content-Type` of a `PUT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObjectKind {
    /// An iCalendar object (RFC 4791 section 4.1): `text/calendar`.
    Calendar,
    /// A vCard (RFC 6352 section 6.3.2): `text/vcard`.
    Addressbook,
}

impl ObjectKind {
    /// The `Content-Type` header's value.
    #[must_use]
    pub fn content_type(self) -> &'static str {
        match self {
            ObjectKind::Calendar => "text/calendar; charset=utf-8",
            ObjectKind::Addressbook => "text/vcard; charset=utf-8",
        }
    }
}

/// What a write requires of the resource it targets.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Condition {
    /// Nothing: the write replaces whatever is there. For a server that never gave an etag.
    #[default]
    Unconditional,
    /// `If-None-Match: *`: the resource must not exist yet, so that a create never replaces
    /// another client's resource at the same path.
    CreateOnly,
    /// `If-Match: <etag>`: the resource must still have this etag, quotes included, as
    /// `getetag` gave it. A weak etag (`W/"..."`) never matches in a strong comparison, so a
    /// server that sends only those refuses every update.
    IfMatch(String),
}

impl Condition {
    /// [`Condition::IfMatch`] for `etag`, or [`Condition::Unconditional`] when `etag` is empty:
    /// the etag a caller stored for a resource whose server never gave one.
    #[must_use]
    pub fn from_etag(etag: &str) -> Self {
        let etag = etag.trim();
        if etag.is_empty() {
            Condition::Unconditional
        } else {
            Condition::IfMatch(etag.to_owned())
        }
    }

    /// The header this condition is, if it is one.
    ///
    /// An etag is written as an HTTP header value must be: anything but printable ASCII is
    /// dropped, so a stray line break cannot start another header. What is left of such an etag
    /// is not one a server issued, and the write fails with 412 rather than overwriting.
    #[must_use]
    pub fn header(&self) -> Option<(&'static str, String)> {
        match self {
            Condition::Unconditional => None,
            Condition::CreateOnly => Some(("If-None-Match", "*".to_owned())),
            Condition::IfMatch(etag) => {
                let printable: String = etag
                    .chars()
                    .filter(|c| c.is_ascii_graphic() || *c == ' ')
                    .collect();
                // An empty value would be a malformed header, not a condition that fails.
                let value = if printable.trim().is_empty() {
                    "\"\"".to_owned()
                } else {
                    printable
                };
                Some(("If-Match", value))
            }
        }
    }
}

/// A write to send: what the caller hands its HTTP client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Write {
    /// The HTTP method: `PUT`, `DELETE`, `MKCOL` or `MKCALENDAR`.
    pub method: &'static str,
    /// The resource, as the caller gave it: a path or a full URL, not resolved or encoded here.
    pub path: String,
    /// The headers beyond the ones a client sets itself (`Host`, `Content-Length`,
    /// `Authorization`).
    pub headers: Vec<(&'static str, String)>,
    /// The body, empty for a `DELETE`.
    pub body: String,
}

impl Write {
    /// The value of the header called `name`, whatever its case.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A `PUT` of `body`, an iCalendar object or a vCard by `kind`, to `path` under `condition`.
#[must_use]
pub fn put(path: &str, kind: ObjectKind, body: impl Into<String>, condition: &Condition) -> Write {
    let mut headers = vec![("Content-Type", kind.content_type().to_owned())];
    headers.extend(condition.header());
    Write {
        method: "PUT",
        path: path.to_owned(),
        headers,
        body: body.into(),
    }
}

/// A `DELETE` of `path` under `condition`: [`Condition::IfMatch`] removes it only if nobody
/// changed it since it was read.
#[must_use]
pub fn delete(path: &str, condition: &Condition) -> Write {
    Write {
        method: "DELETE",
        path: path.to_owned(),
        headers: condition.header().into_iter().collect(),
        body: String::new(),
    }
}

/// The properties a new address book is made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewAddressBook<'a> {
    /// `displayname`, the name shown to the user.
    pub display_name: Option<&'a str>,
    /// `addressbook-description`.
    pub description: Option<&'a str>,
}

/// An extended `MKCOL` (RFC 5689) at `path` that makes an address book (RFC 6352 section
/// 6.3.1): the collection's `resourcetype` is the body's, with the name and description set in
/// the same request.
#[must_use]
pub fn mkcol_addressbook(path: &str, book: &NewAddressBook<'_>) -> Write {
    let mut props =
        String::from("<d:resourcetype><d:collection/><c:addressbook/></d:resourcetype>");
    element(&mut props, "d:displayname", book.display_name);
    element(&mut props, "c:addressbook-description", book.description);
    let body = format!(
        r#"{HEAD}<d:mkcol xmlns:d="{DAV}" xmlns:c="{CARDDAV}"><d:set><d:prop>{props}</d:prop></d:set></d:mkcol>"#
    );
    xml_write("MKCOL", path, body)
}

/// The properties a new calendar is made with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NewCalendar<'a> {
    /// `displayname`, the name shown to the user.
    pub display_name: Option<&'a str>,
    /// `calendar-description`.
    pub description: Option<&'a str>,
    /// The component kinds the calendar takes (`supported-calendar-component-set`): a task list
    /// is `[Component::Todo]`. Empty leaves it to the server, which then takes every kind.
    pub components: &'a [Component],
}

/// A `MKCALENDAR` (RFC 4791 section 5.3.1) at `path` with `calendar`'s properties set.
#[must_use]
pub fn mkcalendar(path: &str, calendar: &NewCalendar<'_>) -> Write {
    let mut props = String::new();
    element(&mut props, "d:displayname", calendar.display_name);
    element(&mut props, "c:calendar-description", calendar.description);
    if !calendar.components.is_empty() {
        props.push_str("<c:supported-calendar-component-set>");
        for component in calendar.components {
            let _ = write!(props, r#"<c:comp name="{}"/>"#, component.as_str());
        }
        props.push_str("</c:supported-calendar-component-set>");
    }
    let body = format!(
        r#"{HEAD}<c:mkcalendar xmlns:d="{DAV}" xmlns:c="{CALDAV}"><d:set><d:prop>{props}</d:prop></d:set></c:mkcalendar>"#
    );
    xml_write("MKCALENDAR", path, body)
}

fn xml_write(method: &'static str, path: &str, body: String) -> Write {
    Write {
        method,
        path: path.to_owned(),
        headers: vec![("Content-Type", XML.to_owned())],
        body,
    }
}

/// `<tag>text</tag>` appended to `out`, when there is a text.
fn element(out: &mut String, tag: &str, text: Option<&str>) {
    if let Some(text) = text {
        let _ = write!(out, "<{tag}>{}</{tag}>", escape(text));
    }
}

/// How a write went, by its status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Outcome {
    /// 201: the resource or collection is new.
    Created,
    /// 200 or 204: the resource was replaced.
    Updated,
    /// 200 or 204 for a `DELETE`: the resource is gone.
    Deleted,
    /// 412: the [`Condition`] did not hold. For [`Condition::IfMatch`] the resource changed
    /// since its etag was read (read it again, merge, send again); for
    /// [`Condition::CreateOnly`] something is already there.
    PreconditionFailed,
    /// 404: the resource, or the collection it goes in, is not there.
    NotFound,
    /// 409: the write cannot be done in the state the server is in, such as a missing parent
    /// collection. The body may say which condition ([`crate::parse_error`]).
    Conflict,
    /// 403: the server refuses it, as it will again: a read-only collection, or a body that
    /// breaks a precondition. The body may say which ([`crate::parse_error`]).
    Forbidden,
    /// Any other status, 2xx included: 207 is a `DELETE` that failed for some members.
    Other(u16),
}

impl Outcome {
    /// The outcome of a `PUT`, `MKCOL` or `MKCALENDAR` that was answered with `status`.
    #[must_use]
    pub fn from_status(status: u16) -> Self {
        match status {
            201 => Outcome::Created,
            200 | 204 => Outcome::Updated,
            _ => Outcome::failure(status),
        }
    }

    /// The outcome of a `DELETE` that was answered with `status`.
    #[must_use]
    pub fn from_delete_status(status: u16) -> Self {
        match status {
            200 | 204 => Outcome::Deleted,
            _ => Outcome::failure(status),
        }
    }

    fn failure(status: u16) -> Self {
        match status {
            403 => Outcome::Forbidden,
            404 => Outcome::NotFound,
            409 => Outcome::Conflict,
            412 => Outcome::PreconditionFailed,
            other => Outcome::Other(other),
        }
    }

    /// Whether the write took effect.
    #[must_use]
    pub fn is_success(self) -> bool {
        matches!(self, Outcome::Created | Outcome::Updated | Outcome::Deleted)
    }

    /// Whether the same write will be refused again, so that retrying it is no use: a client
    /// error other than a timeout (408) or a rate limit (429). A 412 is not one: reading the
    /// resource again and sending a merged version can succeed.
    #[must_use]
    pub fn refused_for_good(self) -> bool {
        match self {
            Outcome::NotFound | Outcome::Conflict | Outcome::Forbidden => true,
            Outcome::Other(status) => (400..500).contains(&status) && !matches!(status, 408 | 429),
            Outcome::Created
            | Outcome::Updated
            | Outcome::Deleted
            | Outcome::PreconditionFailed => false,
        }
    }
}

/// A write's reply, read: how it went and the etag the server gave the new version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// How the write went.
    pub outcome: Outcome,
    /// The `ETag` header of the reply, as sent (quotes included). `None` when the server sent
    /// none, which for a successful `PUT` means it may have changed what it stored
    /// (RFC 6352 section 6.3.2.3, RFC 4791 section 5.3.4): the caller reads the resource, or
    /// the next listing, for the etag instead of assuming the one it had still holds.
    pub etag: Option<String>,
}

impl Written {
    /// Reads the reply to a `PUT`, `MKCOL` or `MKCALENDAR`: its status and its headers, as
    /// name and value pairs. Names are matched whatever their case.
    #[must_use]
    pub fn read<N, V>(status: u16, headers: impl IntoIterator<Item = (N, V)>) -> Self
    where
        N: AsRef<str>,
        V: AsRef<str>,
    {
        let etag = headers
            .into_iter()
            .find(|(name, _)| name.as_ref().eq_ignore_ascii_case("etag"))
            .map(|(_, value)| value.as_ref().trim().to_owned())
            .filter(|etag| !etag.is_empty());
        Written {
            outcome: Outcome::from_status(status),
            etag,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn well_formed(xml: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"))
    }

    #[test]
    fn a_put_carries_its_type_and_its_condition() {
        let create = put(
            "/cal/a.ics",
            ObjectKind::Calendar,
            "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
            &Condition::CreateOnly,
        );
        assert_eq!(create.method, "PUT");
        assert_eq!(create.path, "/cal/a.ics");
        assert_eq!(
            create.header("content-type"),
            Some("text/calendar; charset=utf-8")
        );
        assert_eq!(create.header("If-None-Match"), Some("*"));
        assert_eq!(create.header("If-Match"), None);
        assert!(create.body.starts_with("BEGIN:VCALENDAR"));

        let update = put(
            "/book/a.vcf",
            ObjectKind::Addressbook,
            String::from("BEGIN:VCARD\r\nEND:VCARD\r\n"),
            &Condition::IfMatch("\"e1\"".into()),
        );
        assert_eq!(
            update.header("Content-Type"),
            Some("text/vcard; charset=utf-8")
        );
        assert_eq!(update.header("If-Match"), Some("\"e1\""));
        assert_eq!(update.header("If-None-Match"), None);

        let blind = put(
            "/book/a.vcf",
            ObjectKind::Addressbook,
            "",
            &Condition::Unconditional,
        );
        assert_eq!(blind.headers.len(), 1);
    }

    #[test]
    fn an_empty_etag_is_no_condition() {
        assert_eq!(Condition::from_etag(""), Condition::Unconditional);
        assert_eq!(Condition::from_etag("  "), Condition::Unconditional);
        assert_eq!(
            Condition::from_etag(" \"e\" "),
            Condition::IfMatch("\"e\"".into())
        );
        assert_eq!(Condition::default().header(), None);
    }

    #[test]
    fn an_etag_cannot_start_another_header() {
        let hostile = Condition::IfMatch("\"e1\"\r\nX-Evil: 1".into());
        let (name, value) = hostile.header().unwrap();
        assert_eq!(name, "If-Match");
        assert!(!value.contains(['\r', '\n']), "{value:?}");
        // Nothing printable left: a value no server issued, not an empty header.
        let none = Condition::IfMatch("\r\n".into());
        assert_eq!(none.header(), Some(("If-Match", "\"\"".to_owned())));
    }

    #[test]
    fn a_delete_has_no_body_and_may_be_conditional() {
        let blind = delete("/cal/a.ics", &Condition::Unconditional);
        assert_eq!(blind.method, "DELETE");
        assert!(blind.headers.is_empty());
        assert!(blind.body.is_empty());
        let careful = delete("/cal/a.ics", &Condition::IfMatch("\"e2\"".into()));
        assert_eq!(careful.header("If-Match"), Some("\"e2\""));
    }

    #[test]
    fn an_extended_mkcol_makes_an_address_book() {
        let write = mkcol_addressbook(
            "/home/lisa/addressbook/",
            &NewAddressBook {
                display_name: Some("Lisa's & Co <Contacts>"),
                description: Some("My primary address book."),
            },
        );
        assert_eq!(write.method, "MKCOL");
        assert_eq!(write.header("Content-Type"), Some(XML));
        let doc = well_formed(&write.body);
        assert!(doc.root_element().has_tag_name((DAV, "mkcol")));
        let kinds: Vec<(Option<&str>, &str)> = doc
            .descendants()
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.has_tag_name((DAV, "resourcetype")))
            })
            .map(|n| (n.tag_name().namespace(), n.tag_name().name()))
            .collect();
        assert_eq!(
            kinds,
            [(Some(DAV), "collection"), (Some(CARDDAV), "addressbook")]
        );
        let text = |ns: &str, name: &str| {
            doc.descendants()
                .find(|n| n.has_tag_name((ns, name)))
                .and_then(|n| n.text())
        };
        assert_eq!(text(DAV, "displayname"), Some("Lisa's & Co <Contacts>"));
        assert_eq!(
            text(CARDDAV, "addressbook-description"),
            Some("My primary address book.")
        );
        let bare = mkcol_addressbook("/b/", &NewAddressBook::default());
        assert!(
            !well_formed(&bare.body)
                .descendants()
                .any(|n| n.has_tag_name((DAV, "displayname")))
        );
    }

    #[test]
    fn a_mkcalendar_sets_its_name_and_components() {
        let write = mkcalendar(
            "/home/lisa/calendars/events/",
            &NewCalendar {
                display_name: Some("Lisa's Events"),
                description: Some("Calendar restricted to events."),
                components: &[Component::Event, Component::Todo],
            },
        );
        assert_eq!(write.method, "MKCALENDAR");
        let doc = well_formed(&write.body);
        assert!(doc.root_element().has_tag_name((CALDAV, "mkcalendar")));
        let comps: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((CALDAV, "comp")))
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(comps, ["VEVENT", "VTODO"]);
        let name = doc
            .descendants()
            .find(|n| n.has_tag_name((DAV, "displayname")))
            .and_then(|n| n.text());
        assert_eq!(name, Some("Lisa's Events"));
        // No kinds named: the property is left out, and the server takes every kind.
        let open = mkcalendar("/c/", &NewCalendar::default());
        assert!(
            !open.body.contains("supported-calendar-component-set"),
            "{}",
            open.body
        );
        well_formed(&open.body);
    }

    #[test]
    fn statuses_become_outcomes() {
        const CASES: &[(u16, Outcome)] = &[
            (201, Outcome::Created),
            (200, Outcome::Updated),
            (204, Outcome::Updated),
            (412, Outcome::PreconditionFailed),
            (404, Outcome::NotFound),
            (409, Outcome::Conflict),
            (403, Outcome::Forbidden),
            (405, Outcome::Other(405)),
            (207, Outcome::Other(207)),
            (500, Outcome::Other(500)),
        ];
        for (status, want) in CASES {
            assert_eq!(Outcome::from_status(*status), *want, "{status}");
        }
        assert_eq!(Outcome::from_delete_status(204), Outcome::Deleted);
        assert_eq!(Outcome::from_delete_status(200), Outcome::Deleted);
        assert_eq!(Outcome::from_delete_status(201), Outcome::Other(201));
        assert_eq!(
            Outcome::from_delete_status(412),
            Outcome::PreconditionFailed
        );
    }

    #[test]
    fn which_refusals_are_for_good() {
        assert!(Outcome::Forbidden.refused_for_good());
        assert!(Outcome::NotFound.refused_for_good());
        assert!(Outcome::Conflict.refused_for_good());
        assert!(Outcome::Other(415).refused_for_good());
        assert!(!Outcome::Other(408).refused_for_good());
        assert!(!Outcome::Other(429).refused_for_good());
        assert!(!Outcome::Other(503).refused_for_good());
        assert!(!Outcome::PreconditionFailed.refused_for_good());
        assert!(!Outcome::Created.refused_for_good());
        assert!(Outcome::Created.is_success());
        assert!(Outcome::Deleted.is_success());
        assert!(!Outcome::PreconditionFailed.is_success());
    }

    #[test]
    fn the_new_etag_is_read_from_the_headers_whatever_their_case() {
        let written = Written::read(204, [("Content-Length", "0"), ("eTaG", " \"e9\" ")]);
        assert_eq!(written.outcome, Outcome::Updated);
        assert_eq!(written.etag.as_deref(), Some("\"e9\""));
        let owned = Written::read(
            201,
            vec![(String::from("ETag"), String::from("W/\"weak\""))],
        );
        assert_eq!(owned.outcome, Outcome::Created);
        assert_eq!(owned.etag.as_deref(), Some("W/\"weak\""));
        let none = Written::read(204, [("Date", "now")]);
        assert_eq!(none.etag, None);
        let empty = Written::read(412, [("ETag", "")]);
        assert_eq!(empty.outcome, Outcome::PreconditionFailed);
        assert_eq!(empty.etag, None);
        let no_headers: [(&str, &str); 0] = [];
        assert_eq!(Written::read(204, no_headers).etag, None);
    }
}
