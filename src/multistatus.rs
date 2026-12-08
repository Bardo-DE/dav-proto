use crate::{Error, PropName, Resource, SyncReport, ns};
use roxmltree::{Document, Node};
use std::str::FromStr;

/// A `207 Multi-Status` reply (RFC 4918): one [`Response`] per resource.
///
/// Elements are matched by namespace and local name, never by prefix, so `<d:href>`,
/// `<D:href>` and `<href xmlns="DAV:">` are the same element. A document type declaration is
/// refused rather than expanded.
///
/// ```
/// use dav_proto::{Multistatus, PropName};
///
/// let body = r#"<d:multistatus xmlns:d="DAV:">
///   <d:response>
///     <d:href>/book/ada.vcf</d:href>
///     <d:propstat>
///       <d:prop><d:getetag>"e1"</d:getetag></d:prop>
///       <d:status>HTTP/1.1 200 OK</d:status>
///     </d:propstat>
///   </d:response>
/// </d:multistatus>"#;
/// let reply: Multistatus = body.parse()?;
/// for response in &reply {
///     assert_eq!(response.href(), "/book/ada.vcf");
///     assert_eq!(response.value(&PropName::GETETAG), Some("\"e1\""));
/// }
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Multistatus {
    responses: Vec<Response>,
    sync_token: Option<String>,
}

/// One resource in a [`Multistatus`]: its href and its properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    href: String,
    status: Option<u16>,
    props: Vec<Prop>,
}

/// One property of a [`Response`], with the status of the `propstat` it came in.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Prop {
    /// The property's name.
    pub name: PropName,
    /// All the text inside the property, trimmed. Empty when it has none.
    pub text: String,
    /// The elements inside the property, for one whose meaning is in them (a `resourcetype`,
    /// or the `comp` elements of a component set).
    pub children: Vec<Element>,
    /// The status of the property's `propstat`.
    pub status: PropStatus,
}

/// An element inside a [`Prop`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Element {
    /// The element's name.
    pub name: PropName,
    /// Its attributes as (local name, value), in document order.
    pub attributes: Vec<(String, String)>,
    /// Its text, trimmed.
    pub text: String,
}

/// Whether the server returned a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropStatus {
    /// The property was returned: a 2xx status, or no status line.
    Found,
    /// The server does not have it (404).
    Missing,
    /// Another status, such as 403.
    Other(u16),
}

impl Element {
    /// The value of the attribute called `name`.
    #[must_use]
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

impl Prop {
    /// The hrefs inside the property, each kept whole. A child that is not an `href`
    /// (`DAV:unauthenticated`) is not one.
    #[must_use]
    pub fn hrefs(&self) -> Vec<&str> {
        if self.children.is_empty() {
            return if self.text.is_empty() {
                Vec::new()
            } else {
                vec![self.text.as_str()]
            };
        }
        self.children
            .iter()
            .filter(|c| c.name.is(ns::DAV, "href"))
            .map(|c| c.text.as_str())
            .collect()
    }
}

impl Response {
    /// The resource, as the server wrote it: a path or a full URL, possibly percent-encoded.
    #[must_use]
    pub fn href(&self) -> &str {
        &self.href
    }

    /// The status of the response as a whole, where it has one instead of per-property ones.
    /// A sync-collection reply uses 404 for a removed member and 507 for a report cut short.
    #[must_use]
    pub fn status(&self) -> Option<u16> {
        self.status
    }

    /// Whether the response says the resource is gone (404).
    #[must_use]
    pub fn is_gone(&self) -> bool {
        self.status == Some(404)
    }

    /// Every property, from every `propstat`, whatever its status.
    #[must_use]
    pub fn props(&self) -> &[Prop] {
        &self.props
    }

    /// The first property called `name`, whatever its status.
    #[must_use]
    pub fn prop(&self, name: &PropName) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == *name)
    }

    /// The text of `name`, when the server returned it.
    #[must_use]
    pub fn value(&self, name: &PropName) -> Option<&str> {
        self.found_prop(name).map(|p| p.text.as_str())
    }

    /// The hrefs inside `name`, when the server returned it. See [`Prop::hrefs`].
    #[must_use]
    pub fn hrefs(&self, name: &PropName) -> Vec<&str> {
        self.found_prop(name).map(Prop::hrefs).unwrap_or_default()
    }

    /// The kinds named in `DAV:resourcetype`.
    #[must_use]
    pub fn resources(&self) -> Vec<Resource> {
        self.found_prop(&PropName::RESOURCETYPE)
            .map(|prop| {
                prop.children
                    .iter()
                    .map(|c| Resource::from_name(&c.name))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn found_prop(&self, name: &PropName) -> Option<&Prop> {
        self.props
            .iter()
            .find(|p| p.name == *name && p.status == PropStatus::Found)
    }

    pub(crate) fn first_href(&self, name: &PropName) -> Option<&str> {
        self.found_prop(name)?.hrefs().into_iter().next()
    }
}

impl Multistatus {
    /// The responses, in order.
    #[must_use]
    pub fn responses(&self) -> &[Response] {
        &self.responses
    }

    /// Iterates over the responses.
    pub fn iter(&self) -> std::slice::Iter<'_, Response> {
        self.responses.iter()
    }

    /// How many responses there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.responses.len()
    }

    /// Whether there are no responses.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.responses.is_empty()
    }

    /// The response for `href`, compared as written.
    #[must_use]
    pub fn get(&self, href: &str) -> Option<&Response> {
        self.responses.iter().find(|r| r.href == href)
    }

    /// The `sync-token` a sync-collection reply ends with.
    #[must_use]
    pub fn sync_token(&self) -> Option<&str> {
        self.sync_token.as_deref()
    }

    /// Reads this reply as the answer to a sync-collection report.
    #[must_use]
    pub fn sync_report(&self) -> SyncReport {
        SyncReport::from(self)
    }

    /// The text of `name` in the first response that returned it with a value.
    pub(crate) fn first_value(&self, name: &PropName) -> Option<&str> {
        self.responses
            .iter()
            .find_map(|r| r.value(name))
            .filter(|v| !v.is_empty())
    }

    /// The hrefs of `name` in the first response that returned any.
    #[cfg(feature = "discover")]
    pub(crate) fn first_hrefs(&self, name: &PropName) -> Vec<&str> {
        self.responses
            .iter()
            .map(|r| r.hrefs(name))
            .find(|hrefs| !hrefs.is_empty())
            .unwrap_or_default()
    }
}

impl<'a> IntoIterator for &'a Multistatus {
    type Item = &'a Response;
    type IntoIter = std::slice::Iter<'a, Response>;

    fn into_iter(self) -> Self::IntoIter {
        self.responses.iter()
    }
}

impl IntoIterator for Multistatus {
    type Item = Response;
    type IntoIter = std::vec::IntoIter<Response>;

    fn into_iter(self) -> Self::IntoIter {
        self.responses.into_iter()
    }
}

impl FromStr for Multistatus {
    type Err = Error;

    fn from_str(xml: &str) -> Result<Self, Error> {
        let doc = Document::parse(xml).map_err(|e| Error::Xml(e.to_string()))?;
        let root = doc.root_element();
        if !root.has_tag_name((ns::DAV, "multistatus")) {
            return Err(Error::NotMultistatus);
        }
        Ok(Multistatus {
            responses: children(root, "response").map(response).collect(),
            sync_token: children(root, "sync-token").next().map(text),
        })
    }
}

impl TryFrom<&str> for Multistatus {
    type Error = Error;

    fn try_from(xml: &str) -> Result<Self, Error> {
        xml.parse()
    }
}

/// The code of an HTTP status line: `HTTP/1.1 404 Not Found` is 404.
pub(crate) fn parse_status_line(line: &str) -> Option<u16> {
    line.split_whitespace().nth(1)?.parse().ok()
}

fn response(node: Node<'_, '_>) -> Response {
    let mut props = Vec::new();
    for propstat in children(node, "propstat") {
        let status = children(propstat, "status")
            .next()
            .and_then(|s| parse_status_line(&text(s)))
            .map_or(PropStatus::Found, prop_status);
        for prop in children(propstat, "prop") {
            props.extend(prop.children().filter(Node::is_element).map(|p| Prop {
                name: name_of(p),
                text: text(p),
                children: elements(p),
                status,
            }));
        }
    }
    Response {
        href: children(node, "href").next().map(text).unwrap_or_default(),
        status: children(node, "status")
            .next()
            .and_then(|s| parse_status_line(&text(s))),
        props,
    }
}

fn prop_status(code: u16) -> PropStatus {
    match code {
        200..=299 => PropStatus::Found,
        404 => PropStatus::Missing,
        other => PropStatus::Other(other),
    }
}

fn name_of(node: Node<'_, '_>) -> PropName {
    PropName::new(
        node.tag_name().namespace().unwrap_or("").to_owned(),
        node.tag_name().name().to_owned(),
    )
}

fn elements(node: Node<'_, '_>) -> Vec<Element> {
    node.children()
        .filter(Node::is_element)
        .map(|c| Element {
            name: name_of(c),
            attributes: c
                .attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect(),
            text: text(c),
        })
        .collect()
}

fn children<'a, 'input: 'a>(
    node: Node<'a, 'input>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    node.children()
        .filter(move |c| c.is_element() && c.has_tag_name((ns::DAV, name)))
}

/// Every piece of text under `node`, joined (CDATA included) and trimmed.
pub(crate) fn text(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(xml: &str) -> Response {
        xml.parse::<Multistatus>().unwrap().responses[0].clone()
    }

    #[test]
    fn a_failed_propstat_is_marked_not_dropped() {
        let r = first(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
          <d:response><d:href>/p/</d:href>
            <d:propstat><d:prop><d:displayname>Me</d:displayname>
              <d:resourcetype><d:collection/><c:addressbook/><x:other xmlns:x="urn:x"/></d:resourcetype>
            </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
            <d:propstat><d:prop><d:getetag>"lie"</d:getetag></d:prop>
              <d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
            <d:propstat><d:prop><d:sync-token/></d:prop>
              <d:status>HTTP/1.1 403 Forbidden</d:status></d:propstat>
          </d:response></d:multistatus>"#,
        );
        assert_eq!(r.value(&PropName::DISPLAYNAME), Some("Me"));
        assert_eq!(r.value(&PropName::GETETAG), None);
        assert_eq!(
            r.prop(&PropName::GETETAG).unwrap().status,
            PropStatus::Missing
        );
        assert_eq!(
            r.prop(&PropName::SYNC_TOKEN).unwrap().status,
            PropStatus::Other(403)
        );
        assert_eq!(
            r.resources(),
            [
                Resource::Collection,
                Resource::AddressBook,
                Resource::Other(PropName::new("urn:x", "other"))
            ]
        );
    }

    #[test]
    fn a_property_keeps_its_child_elements_with_their_attributes() {
        let r = first(
            r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/c/</d:href><d:propstat><d:prop>
            <c:supported-calendar-component-set><c:comp name="VEVENT"/><c:comp name="VTODO" x="1"/></c:supported-calendar-component-set>
            <c:schedule-inbox-URL><d:href> /c/inbox/ </d:href></c:schedule-inbox-URL>
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        );
        let set = &r
            .prop(&PropName::SUPPORTED_CALENDAR_COMPONENT_SET)
            .unwrap()
            .children;
        assert_eq!(set.len(), 2);
        assert_eq!(set[0].name, PropName::new(ns::CALDAV, "comp"));
        assert_eq!(set[0].attribute("name"), Some("VEVENT"));
        assert_eq!(set[0].attribute("x"), None);
        assert_eq!(
            set[1].attributes,
            [("name".into(), "VTODO".into()), ("x".into(), "1".into())]
        );
        assert_eq!(r.hrefs(&PropName::SCHEDULE_INBOX_URL), ["/c/inbox/"]);
    }

    #[test]
    fn a_property_found_in_a_later_propstat_is_found() {
        let r = first(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/a</d:href>
            <d:propstat><d:prop><d:getetag/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
            <d:propstat><d:prop><d:getetag>"2"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
          </d:response></d:multistatus>"#,
        );
        assert_eq!(r.value(&PropName::GETETAG), Some("\"2\""));
    }

    #[test]
    fn status_lines() {
        const CASES: &[(&str, Option<u16>)] = &[
            ("HTTP/1.1 404 Not Found", Some(404)),
            ("HTTP/1.1 207 Multi-Status", Some(207)),
            ("  HTTP/1.1   200   OK ", Some(200)),
            ("HTTP/1.1", None),
            ("HTTP/1.1 OK", None),
            ("", None),
        ];
        for (line, want) in CASES {
            assert_eq!(parse_status_line(line), *want, "{line}");
        }
    }

    #[test]
    fn a_reply_that_is_not_a_multistatus_says_why() {
        assert_eq!(
            "<html><body>Sign in</body></html>".parse::<Multistatus>(),
            Err(Error::NotMultistatus)
        );
        assert!(matches!(
            Multistatus::try_from("not xml at all"),
            Err(Error::Xml(_))
        ));
    }
}
