use crate::xml::{HEAD, XML_TYPE, asked, escape, push_unique};
use crate::{ETag, PropName, ns};
use std::fmt::{self, Write as _};

/// An HTTP request, ready to send with any client.
///
/// Every builder in this crate ends in a `Request`. It carries the method, the path or URL
/// you gave, the headers that matter (`Depth`, `Content-Type`, `If-Match`) and the body.
/// Headers your client adds itself (`Host`, `Content-Length`, `Authorization`) are not here.
///
/// With the `http` feature, `http::Request::try_from(request)` converts it.
///
/// ```
/// use dav_proto::{Depth, PropName, Propfind};
///
/// let request = Propfind::new("/dav/")
///     .depth(Depth::One)
///     .prop(PropName::DISPLAYNAME)
///     .build();
/// assert_eq!(request.method(), "PROPFIND");
/// assert_eq!(request.path(), "/dav/");
/// assert_eq!(request.header("depth"), Some("1"));
/// assert!(request.body().contains("<d:displayname/>"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Request {
    method: &'static str,
    path: String,
    headers: Vec<(&'static str, String)>,
    body: String,
}

impl Request {
    pub(crate) fn new(method: &'static str, path: String) -> Self {
        Request {
            method,
            path,
            headers: Vec::new(),
            body: String::new(),
        }
    }

    pub(crate) fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub(crate) fn with_body(mut self, body: String) -> Self {
        self.body = body;
        self
    }

    /// An XML request, with its `Depth` header when it has one.
    pub(crate) fn xml(
        method: &'static str,
        path: String,
        depth: Option<Depth>,
        body: String,
    ) -> Self {
        let mut request = Request::new(method, path);
        if let Some(depth) = depth {
            request = request.with_header("Depth", depth.as_str());
        }
        request
            .with_header("Content-Type", XML_TYPE)
            .with_body(body)
    }

    /// The HTTP method, such as `"PROPFIND"`.
    #[must_use]
    pub fn method(&self) -> &'static str {
        self.method
    }

    /// The path or URL, exactly as you gave it to the builder.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The headers to send, as name and value pairs.
    pub fn headers(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
    }

    /// The value of the header called `name`, whatever its case.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, value)| value)
    }

    /// The body, empty when there is none.
    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    /// Takes the body.
    #[must_use]
    pub fn into_body(self) -> String {
        self.body
    }
}

/// The value of a `Depth` header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Depth {
    /// The resource itself.
    #[default]
    Zero,
    /// The resource and its direct members.
    One,
}

impl Depth {
    /// The header value: `"0"` or `"1"`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Depth::Zero => "0",
            Depth::One => "1",
        }
    }
}

impl fmt::Display for Depth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Builds a `PROPFIND` request (RFC 4918), which reads properties.
///
/// With no [`prop`](Propfind::prop) it asks for all of them. The depth is `0` unless you
/// change it.
///
/// ```
/// use dav_proto::{Depth, PropName, Propfind};
///
/// let request = Propfind::new("/dav/addressbooks/ada/")
///     .depth(Depth::One)
///     .prop(PropName::DISPLAYNAME)
///     .prop(PropName::RESOURCETYPE)
///     .build();
/// assert_eq!(request.method(), "PROPFIND");
/// assert_eq!(request.header("Depth"), Some("1"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Propfind {
    path: String,
    depth: Depth,
    props: Vec<PropName>,
}

impl Propfind {
    /// A `PROPFIND` of the resource at `path`, a path or a full URL.
    pub fn new(path: impl Into<String>) -> Self {
        Propfind {
            path: path.into(),
            depth: Depth::Zero,
            props: Vec::new(),
        }
    }

    /// Sets how deep the request goes.
    pub fn depth(mut self, depth: Depth) -> Self {
        self.depth = depth;
        self
    }

    /// Asks for one more property.
    pub fn prop(mut self, name: PropName) -> Self {
        push_unique(&mut self.props, name);
        self
    }

    /// Asks for several more properties.
    pub fn props(mut self, names: impl IntoIterator<Item = PropName>) -> Self {
        for name in names {
            push_unique(&mut self.props, name);
        }
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let what = if self.props.is_empty() {
            "<d:allprop/>".to_owned()
        } else {
            format!("<d:prop>{}</d:prop>", asked(&self.props))
        };
        let body = format!(
            r#"{HEAD}<d:propfind xmlns:d="{}">{what}</d:propfind>"#,
            ns::DAV
        );
        Request::xml("PROPFIND", self.path, Some(self.depth), body)
    }
}

impl From<Propfind> for Request {
    fn from(builder: Propfind) -> Self {
        builder.build()
    }
}

/// How far below the collection a sync-collection report looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SyncLevel {
    /// The collection's own members, as in a calendar or an address book.
    #[default]
    One,
    /// Everything below it, as in a tree of folders.
    Infinite,
}

/// Builds a sync-collection `REPORT` (RFC 6578), which lists what changed since a token.
///
/// Without a [`token`](SyncCollection::token) it lists everything. Read the reply with
/// [`SyncReport`](crate::SyncReport).
///
/// ```
/// use dav_proto::{PropName, SyncCollection};
///
/// let request = SyncCollection::new("/dav/book/")
///     .token("tok-1")
///     .prop(PropName::GETETAG)
///     .build();
/// assert_eq!(request.method(), "REPORT");
/// assert!(request.body().contains("<d:sync-token>tok-1</d:sync-token>"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct SyncCollection {
    path: String,
    token: String,
    level: SyncLevel,
    props: Vec<PropName>,
}

impl SyncCollection {
    /// A report on the collection at `path`, a path or a full URL.
    pub fn new(path: impl Into<String>) -> Self {
        SyncCollection {
            path: path.into(),
            token: String::new(),
            level: SyncLevel::One,
            props: Vec::new(),
        }
    }

    /// Asks for the changes since `token`, the one the last report ended with.
    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = token.into();
        self
    }

    /// Sets how far below the collection to look.
    pub fn level(mut self, level: SyncLevel) -> Self {
        self.level = level;
        self
    }

    /// Asks for one more property of each changed member.
    pub fn prop(mut self, name: PropName) -> Self {
        push_unique(&mut self.props, name);
        self
    }

    /// Asks for several more properties of each changed member.
    pub fn props(mut self, names: impl IntoIterator<Item = PropName>) -> Self {
        for name in names {
            push_unique(&mut self.props, name);
        }
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let token = escape(&self.token);
        let level = match self.level {
            SyncLevel::One => "1",
            SyncLevel::Infinite => "infinite",
        };
        let props = asked(&self.props);
        let body = format!(
            r#"{HEAD}<d:sync-collection xmlns:d="{}"><d:sync-token>{token}</d:sync-token><d:sync-level>{level}</d:sync-level><d:prop>{props}</d:prop></d:sync-collection>"#,
            ns::DAV
        );
        Request::xml("REPORT", self.path, Some(Depth::Zero), body)
    }
}

impl From<SyncCollection> for Request {
    fn from(builder: SyncCollection) -> Self {
        builder.build()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MultigetKind {
    AddressBook,
    Calendar,
}

/// Builds a multiget `REPORT`, which fetches named resources, each with its etag and data.
///
/// This is how a client downloads what a sync report said had changed. `addressbook-multiget`
/// is RFC 6352 section 8.7 and `calendar-multiget` is RFC 4791 section 7.9.
///
/// ```
/// use dav_proto::Multiget;
///
/// let request = Multiget::addressbook("/dav/book/")
///     .href("/dav/book/ada.vcf")
///     .href("/dav/book/grace.vcf")
///     .build();
/// assert_eq!(request.method(), "REPORT");
/// assert!(request.body().contains("addressbook-multiget"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Multiget {
    path: String,
    kind: MultigetKind,
    hrefs: Vec<String>,
}

impl Multiget {
    /// A fetch of cards from the address book at `path`.
    pub fn addressbook(path: impl Into<String>) -> Self {
        Multiget {
            path: path.into(),
            kind: MultigetKind::AddressBook,
            hrefs: Vec::new(),
        }
    }

    /// A fetch of calendar objects from the calendar at `path`.
    pub fn calendar(path: impl Into<String>) -> Self {
        Multiget {
            path: path.into(),
            kind: MultigetKind::Calendar,
            hrefs: Vec::new(),
        }
    }

    /// Fetches one more resource, by the href the server gave for it.
    pub fn href(mut self, href: impl Into<String>) -> Self {
        self.hrefs.push(href.into());
        self
    }

    /// Fetches several more resources.
    pub fn hrefs<S: Into<String>>(mut self, hrefs: impl IntoIterator<Item = S>) -> Self {
        self.hrefs.extend(hrefs.into_iter().map(Into::into));
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let (element, namespace, data) = match self.kind {
            MultigetKind::AddressBook => ("addressbook-multiget", ns::CARDDAV, "address-data"),
            MultigetKind::Calendar => ("calendar-multiget", ns::CALDAV, "calendar-data"),
        };
        let hrefs = self.hrefs.iter().fold(String::new(), |mut out, href| {
            let _ = write!(out, "<d:href>{}</d:href>", escape(href));
            out
        });
        let body = format!(
            r#"{HEAD}<c:{element} xmlns:d="{}" xmlns:c="{namespace}"><d:prop><d:getetag/><c:{data}/></d:prop>{hrefs}</c:{element}>"#,
            ns::DAV
        );
        Request::xml("REPORT", self.path, Some(Depth::One), body)
    }
}

impl From<Multiget> for Request {
    fn from(builder: Multiget) -> Self {
        builder.build()
    }
}

/// What a write requires of the resource it targets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Condition {
    #[default]
    Unconditional,
    CreateOnly,
    IfMatch(String),
}

impl Condition {
    fn from_etag(etag: Option<ETag>) -> Self {
        match etag {
            Some(etag) if !etag.as_str().trim().is_empty() => {
                Condition::IfMatch(etag.as_str().trim().to_owned())
            }
            _ => Condition::Unconditional,
        }
    }

    /// The header this condition is, if it is one.
    ///
    /// An etag is written as an HTTP header value must be: anything but printable ASCII is
    /// dropped, so a stray line break cannot start another header. What is left of such an
    /// etag is not one a server issued, so the write fails with 412 instead of overwriting.
    fn header(&self) -> Option<(&'static str, String)> {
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

const ICAL_TYPE: &str = "text/calendar; charset=utf-8";
const VCARD_TYPE: &str = "text/vcard; charset=utf-8";

/// Builds a `PUT`, which creates or replaces a resource.
///
/// A plain `PUT` overwrites whatever is there. Say what you expect instead:
/// [`create_only`](Put::create_only) fails if something is already at the path, and
/// [`if_match`](Put::if_match) fails if the resource is no longer the version you read. Either
/// way the server answers 412, which [`Outcome::PreconditionFailed`](crate::Outcome) names,
/// and nothing is overwritten.
///
/// ```
/// use dav_proto::{ETag, Put};
///
/// let card = "BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada Lovelace\r\nEND:VCARD\r\n";
/// let create = Put::card("/dav/book/ada.vcf", card).create_only().build();
/// assert_eq!(create.header("If-None-Match"), Some("*"));
///
/// let update = Put::card("/dav/book/ada.vcf", card)
///     .if_match(ETag::new("\"e1\""))
///     .build();
/// assert_eq!(update.header("If-Match"), Some("\"e1\""));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Put {
    path: String,
    content_type: String,
    body: String,
    condition: Condition,
}

impl Put {
    /// A `PUT` of `body` to `path`, with the given `Content-Type`.
    pub fn new(
        path: impl Into<String>,
        content_type: impl Into<String>,
        body: impl Into<String>,
    ) -> Self {
        Put {
            path: path.into(),
            content_type: content_type.into(),
            body: body.into(),
            condition: Condition::Unconditional,
        }
    }

    /// A `PUT` of an iCalendar object (`text/calendar`).
    pub fn calendar(path: impl Into<String>, body: impl Into<String>) -> Self {
        Put::new(path, ICAL_TYPE, body)
    }

    /// A `PUT` of a vCard (`text/vcard`).
    pub fn card(path: impl Into<String>, body: impl Into<String>) -> Self {
        Put::new(path, VCARD_TYPE, body)
    }

    /// Fails with 412 if something is already at the path (`If-None-Match: *`).
    pub fn create_only(mut self) -> Self {
        self.condition = Condition::CreateOnly;
        self
    }

    /// Fails with 412 unless the resource still has `etag` (`If-Match`).
    ///
    /// A weak etag (`W/"..."`) never matches, so a server that sends only those refuses every
    /// update.
    pub fn if_match(mut self, etag: impl Into<ETag>) -> Self {
        let etag: ETag = etag.into();
        self.condition = Condition::IfMatch(etag.into());
        self
    }

    /// Like [`if_match`](Put::if_match), but with no etag (or a blank one) the write is
    /// unconditional. For a resource whose server never gave an etag.
    pub fn if_match_opt(mut self, etag: Option<ETag>) -> Self {
        self.condition = Condition::from_etag(etag);
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut request =
            Request::new("PUT", self.path).with_header("Content-Type", self.content_type);
        if let Some((name, value)) = self.condition.header() {
            request = request.with_header(name, value);
        }
        request.with_body(self.body)
    }
}

impl From<Put> for Request {
    fn from(builder: Put) -> Self {
        builder.build()
    }
}

/// Builds a `DELETE`, which removes a resource or a collection.
///
/// ```
/// use dav_proto::{Delete, ETag};
///
/// let request = Delete::new("/dav/book/ada.vcf")
///     .if_match(ETag::new("\"e1\""))
///     .build();
/// assert_eq!(request.method(), "DELETE");
/// assert_eq!(request.header("If-Match"), Some("\"e1\""));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Delete {
    path: String,
    condition: Condition,
}

impl Delete {
    /// A `DELETE` of the resource at `path`.
    pub fn new(path: impl Into<String>) -> Self {
        Delete {
            path: path.into(),
            condition: Condition::Unconditional,
        }
    }

    /// Fails with 412 unless the resource still has `etag` (`If-Match`).
    pub fn if_match(mut self, etag: impl Into<ETag>) -> Self {
        let etag: ETag = etag.into();
        self.condition = Condition::IfMatch(etag.into());
        self
    }

    /// Like [`if_match`](Delete::if_match), but with no etag (or a blank one) the delete is
    /// unconditional.
    pub fn if_match_opt(mut self, etag: Option<ETag>) -> Self {
        self.condition = Condition::from_etag(etag);
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut request = Request::new("DELETE", self.path);
        if let Some((name, value)) = self.condition.header() {
            request = request.with_header(name, value);
        }
        request
    }
}

impl From<Delete> for Request {
    fn from(builder: Delete) -> Self {
        builder.build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn well_formed(xml: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"))
    }

    fn asked_names(xml: &str) -> Vec<(Option<String>, String)> {
        well_formed(xml)
            .descendants()
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.has_tag_name((ns::DAV, "prop")))
            })
            .map(|n| {
                (
                    n.tag_name().namespace().map(str::to_owned),
                    n.tag_name().name().to_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn a_propfind_names_each_property_in_its_namespace() {
        let request = Propfind::new("/")
            .props([
                PropName::CURRENT_USER_PRINCIPAL,
                PropName::ADDRESSBOOK_HOME_SET,
                PropName::CALENDAR_HOME_SET,
                PropName::CALENDAR_COLOR,
            ])
            .build();
        let want: Vec<(Option<String>, String)> = [
            (ns::DAV, "current-user-principal"),
            (ns::CARDDAV, "addressbook-home-set"),
            (ns::CALDAV, "calendar-home-set"),
            (ns::APPLE_ICAL, "calendar-color"),
        ]
        .iter()
        .map(|(n, local)| (Some((*n).to_owned()), (*local).to_owned()))
        .collect();
        assert_eq!(asked_names(request.body()), want);
        assert_eq!(request.header("Depth"), Some("0"));
    }

    #[test]
    fn a_propfind_with_no_props_asks_for_all() {
        let request = Propfind::new("/").build();
        assert!(
            well_formed(request.body())
                .descendants()
                .any(|n| n.has_tag_name((ns::DAV, "allprop")))
        );
    }

    #[test]
    fn a_repeated_property_is_asked_once() {
        let request = Propfind::new("/")
            .prop(PropName::GETETAG)
            .prop(PropName::GETETAG)
            .build();
        assert_eq!(asked_names(request.body()).len(), 1);
    }

    #[test]
    fn a_sync_collection_carries_its_token_level_and_props() {
        let request = SyncCollection::new("/b/")
            .token("t&<1>")
            .level(SyncLevel::Infinite)
            .props([PropName::GETETAG, PropName::GETCONTENTLENGTH])
            .build();
        assert_eq!(request.method(), "REPORT");
        assert_eq!(request.header("Depth"), Some("0"));
        assert_eq!(request.header("Content-Type"), Some(XML_TYPE));
        let doc = well_formed(request.body());
        let text_of = |name: &str| {
            doc.descendants()
                .find(|n| n.has_tag_name((ns::DAV, name)))
                .and_then(|n| n.text())
                .map(str::to_owned)
        };
        assert_eq!(text_of("sync-token").as_deref(), Some("t&<1>"));
        assert_eq!(text_of("sync-level").as_deref(), Some("infinite"));
        assert_eq!(asked_names(request.body()).len(), 2);
        let first = SyncCollection::new("/b/").prop(PropName::GETETAG).build();
        assert!(first.body().contains("<d:sync-token></d:sync-token>"));
        assert!(first.body().contains("<d:sync-level>1</d:sync-level>"));
    }

    #[test]
    fn a_multiget_names_its_hrefs_and_asks_for_data() {
        let request = Multiget::calendar("/cal/").href("/cal/a&b.ics").build();
        let doc = well_formed(request.body());
        assert!(
            doc.root_element()
                .has_tag_name((ns::CALDAV, "calendar-multiget"))
        );
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((ns::CALDAV, "calendar-data")))
        );
        let hrefs: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((ns::DAV, "href")))
            .filter_map(|n| n.text())
            .collect();
        assert_eq!(hrefs, ["/cal/a&b.ics"]);
        assert_eq!(request.header("Depth"), Some("1"));
    }

    #[test]
    fn a_put_carries_its_type_and_its_condition() {
        let create = Put::calendar("/cal/a.ics", "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n")
            .create_only()
            .build();
        assert_eq!(create.method(), "PUT");
        assert_eq!(create.path(), "/cal/a.ics");
        assert_eq!(create.header("content-type"), Some(ICAL_TYPE));
        assert_eq!(create.header("If-None-Match"), Some("*"));
        assert_eq!(create.header("If-Match"), None);
        assert!(create.body().starts_with("BEGIN:VCALENDAR"));

        let update = Put::card("/book/a.vcf", "BEGIN:VCARD\r\nEND:VCARD\r\n")
            .if_match("\"e1\"")
            .build();
        assert_eq!(update.header("Content-Type"), Some(VCARD_TYPE));
        assert_eq!(update.header("If-Match"), Some("\"e1\""));
        assert_eq!(update.header("If-None-Match"), None);

        let blind = Put::card("/book/a.vcf", "").build();
        assert_eq!(blind.headers().count(), 1);
    }

    #[test]
    fn a_missing_or_blank_etag_is_no_condition() {
        for etag in [None, Some(ETag::new("")), Some(ETag::new("  "))] {
            let put = Put::card("/b/a.vcf", "x")
                .if_match_opt(etag.clone())
                .build();
            assert_eq!(put.header("If-Match"), None, "{etag:?}");
        }
        let put = Put::card("/b/a.vcf", "x")
            .if_match_opt(Some(ETag::new(" \"e\" ")))
            .build();
        assert_eq!(put.header("If-Match"), Some("\"e\""));
    }

    #[test]
    fn an_etag_cannot_start_another_header() {
        let hostile = Delete::new("/a").if_match("\"e1\"\r\nX-Evil: 1").build();
        let value = hostile.header("If-Match").unwrap();
        assert!(!value.contains(['\r', '\n']), "{value:?}");
        assert_eq!(hostile.headers().count(), 1);
        // Nothing printable left: a value no server issued, not an empty header.
        let none = Delete::new("/a").if_match("\r\n").build();
        assert_eq!(none.header("If-Match"), Some("\"\""));
    }

    #[test]
    fn a_delete_has_no_body_and_may_be_conditional() {
        let blind = Delete::new("/cal/a.ics").build();
        assert_eq!(blind.method(), "DELETE");
        assert_eq!(blind.headers().count(), 0);
        assert!(blind.body().is_empty());
        let careful = Delete::new("/cal/a.ics").if_match("\"e2\"").build();
        assert_eq!(careful.header("If-Match"), Some("\"e2\""));
    }

    #[test]
    fn depth_prints_as_the_header_value() {
        assert_eq!(Depth::Zero.to_string(), "0");
        assert_eq!(Depth::One.to_string(), "1");
        assert_eq!(Depth::default(), Depth::Zero);
    }
}
