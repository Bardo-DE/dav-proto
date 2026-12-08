//! A `207 Multi-Status` body (RFC 4918 section 13).
//!
//! Elements are matched by namespace and local name, never by prefix: one server writes
//! `<d:href>`, another `<D:href>`, a third declares `DAV:` as the default namespace and writes
//! `<href>`, and all three mean the same element.

use crate::Error;
use crate::names::{DAV, qualify};
use roxmltree::{Document, Node};

/// One property and the status it came with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prop {
    /// The property's name, namespace-qualified (`DAV:getetag`).
    pub name: String,
    /// Its text, empty for a property with no value. A property that holds elements reads as
    /// one entry per element joined by spaces: an `href` child gives its text, any other child
    /// its qualified name, so a `resourcetype` reads
    /// `DAV:collection urn:ietf:params:xml:ns:carddav:addressbook`.
    pub value: String,
    /// The same entries as `value` joins, kept apart: one per element of a property that holds
    /// elements (an `href` child gives its text as written, so a literal space inside it stays),
    /// or the property's own text when it has no element, and none when it has neither.
    pub items: Vec<String>,
    /// The property's child elements with their attributes, for a property whose meaning is in
    /// them (`<comp name="VEVENT"/>` in a component set). Empty for a property that holds only
    /// text, which is in `value`.
    pub children: Vec<Element>,
    /// The status of the property's `propstat`.
    pub status: PropStatus,
}

/// One child element of a property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// The element's name, namespace-qualified (`urn:ietf:params:xml:ns:caldav:comp`).
    pub name: String,
    /// Its attributes as (local name, value), in document order. Attributes in a namespace
    /// (`xml:lang`) are listed by their local name.
    pub attributes: Vec<(String, String)>,
    /// Its text, trimmed: for an `href` the href, otherwise every piece of text under it.
    pub text: String,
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

/// The status of a property group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropStatus {
    /// 2xx, or no status line.
    Found,
    /// 404: the server does not have it.
    Missing,
    /// Another status.
    Other(u16),
}

/// One `response` element: an href and its properties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// The resource as the server wrote it: usually an absolute path, sometimes a full URL,
    /// possibly percent-encoded. Resolving it against the request's URL is the caller's.
    pub href: String,
    /// The status of the response as a whole, where it has one instead of per-property ones
    /// (in a sync-collection reply, 404 reports a removed member and 507 a cut-short report).
    pub status: Option<u16>,
    /// Its properties, from every `propstat`.
    pub props: Vec<Prop>,
}

/// A parsed multistatus.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Multistatus {
    /// The responses, in order.
    pub responses: Vec<Response>,
    /// The `sync-token` a sync-collection reply ends with.
    pub sync_token: Option<String>,
}

/// Reads a multistatus body.
///
/// A document type declaration is refused rather than expanded (roxmltree's default): a server
/// has no reason to send one, and entity expansion is how an XML reply is made to eat memory.
///
/// # Errors
///
/// Fails with [`Error::Xml`] when `xml` is not well-formed (or has a document type
/// declaration), and with [`Error::NotMultistatus`] when its root is not `DAV:multistatus`.
pub fn parse_multistatus(xml: &str) -> Result<Multistatus, Error> {
    let doc = Document::parse(xml).map_err(|e| Error::Xml(e.to_string()))?;
    let root = doc.root_element();
    if !root.has_tag_name((DAV, "multistatus")) {
        return Err(Error::NotMultistatus);
    }
    Ok(Multistatus {
        responses: children(root, "response").map(response).collect(),
        sync_token: children(root, "sync-token").next().map(text),
    })
}

/// The code of an HTTP status line: `HTTP/1.1 404 Not Found` is 404.
#[must_use]
pub fn parse_status_line(line: &str) -> Option<u16> {
    line.split_whitespace().nth(1)?.parse().ok()
}

impl Multistatus {
    /// The value of `name` in the first response that found it, when it is not empty.
    #[must_use]
    pub fn first_found(&self, name: &str) -> Option<&str> {
        self.responses
            .iter()
            .find_map(|r| r.found(name))
            .filter(|v| !v.is_empty())
    }

    /// The entries of `name` in the first response that found it with a non-empty value
    /// ([`Prop::items`]).
    #[must_use]
    pub fn first_found_items(&self, name: &str) -> Option<&[String]> {
        self.responses
            .iter()
            .find(|r| r.found(name).is_some_and(|v| !v.is_empty()))
            .and_then(|r| r.found_items(name))
    }
}

impl Response {
    /// The first property called `name` (qualified), whatever its status.
    #[must_use]
    pub fn prop(&self, name: &str) -> Option<&Prop> {
        self.props.iter().find(|p| p.name == name)
    }

    /// The value of `name` when the server found it.
    #[must_use]
    pub fn found(&self, name: &str) -> Option<&str> {
        self.found_prop(name).map(|p| p.value.as_str())
    }

    /// The entries of `name` when the server found it, each kept whole: an href with a space
    /// in it is one entry ([`Prop::items`]).
    #[must_use]
    pub fn found_items(&self, name: &str) -> Option<&[String]> {
        self.found_prop(name).map(|p| p.items.as_slice())
    }

    /// The hrefs inside `name` when the server found it: what a principal or a home set holds.
    /// A child that is not an href (`DAV:unauthenticated`) is none.
    pub(crate) fn found_hrefs(&self, name: &str) -> Vec<String> {
        self.found_items(name)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| !item.starts_with(DAV))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn found_prop(&self, name: &str) -> Option<&Prop> {
        self.props
            .iter()
            .find(|p| p.name == name && p.status == PropStatus::Found)
    }

    /// Whether the response reports the resource as no longer there (a 404 status).
    #[must_use]
    pub fn gone(&self) -> bool {
        self.status == Some(404)
    }
}

fn response(node: Node<'_, '_>) -> Response {
    let mut props = Vec::new();
    for propstat in children(node, "propstat") {
        let status = children(propstat, "status")
            .next()
            .and_then(|s| parse_status_line(&text(s)))
            .map_or(PropStatus::Found, prop_status);
        for prop in children(propstat, "prop") {
            props.extend(prop.children().filter(Node::is_element).map(|p| {
                let items = items(p);
                Prop {
                    name: qualify(p.tag_name().namespace(), p.tag_name().name()),
                    value: items.join(" "),
                    items,
                    children: children_of(p),
                    status,
                }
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

/// The child elements of a property, as [`Prop::children`] describes them.
fn children_of(node: Node<'_, '_>) -> Vec<Element> {
    node.children()
        .filter(Node::is_element)
        .map(|c| Element {
            name: qualify(c.tag_name().namespace(), c.tag_name().name()),
            attributes: c
                .attributes()
                .map(|a| (a.name().to_owned(), a.value().to_owned()))
                .collect(),
            text: text(c),
        })
        .collect()
}

/// A property's entries, as [`Prop::items`] describes them.
fn items(node: Node<'_, '_>) -> Vec<String> {
    let elements: Vec<String> = node
        .children()
        .filter(Node::is_element)
        .map(|c| {
            if c.has_tag_name((DAV, "href")) {
                text(c)
            } else {
                qualify(c.tag_name().namespace(), c.tag_name().name())
            }
        })
        .collect();
    if elements.is_empty() {
        Some(text(node))
            .filter(|t| !t.is_empty())
            .into_iter()
            .collect()
    } else {
        elements
    }
}

fn children<'a, 'input: 'a>(
    node: Node<'a, 'input>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    node.children()
        .filter(move |c| c.is_element() && c.has_tag_name((DAV, name)))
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

    #[test]
    fn a_failed_propstat_is_marked_not_dropped() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
          <d:response><d:href>/p/</d:href>
            <d:propstat><d:prop><d:displayname>Me</d:displayname>
              <d:resourcetype><d:collection/><c:addressbook/><x:other xmlns:x="urn:x"/></d:resourcetype>
            </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
            <d:propstat><d:prop><d:getetag>"lie"</d:getetag></d:prop>
              <d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
            <d:propstat><d:prop><d:sync-token/></d:prop>
              <d:status>HTTP/1.1 403 Forbidden</d:status></d:propstat>
          </d:response></d:multistatus>"#;
        let r = &parse_multistatus(xml).unwrap().responses[0];
        assert_eq!(r.found("DAV:displayname"), Some("Me"));
        assert_eq!(r.found("DAV:getetag"), None);
        assert_eq!(r.prop("DAV:getetag").unwrap().status, PropStatus::Missing);
        assert_eq!(
            r.prop("DAV:sync-token").unwrap().status,
            PropStatus::Other(403)
        );
        assert_eq!(
            r.found("DAV:resourcetype"),
            Some("DAV:collection urn:ietf:params:xml:ns:carddav:addressbook urn:x:other")
        );
    }

    #[test]
    fn a_property_keeps_its_child_elements_with_their_attributes() {
        let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
          <d:response><d:href>/c/</d:href><d:propstat><d:prop>
            <c:supported-calendar-component-set><c:comp name="VEVENT"/><c:comp name="VTODO" x="1"/></c:supported-calendar-component-set>
            <c:schedule-inbox-URL><d:href> /c/inbox/ </d:href></c:schedule-inbox-URL>
            <d:displayname>Work</d:displayname>
          </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let r = &parse_multistatus(xml).unwrap().responses[0];
        let set = &r
            .prop("urn:ietf:params:xml:ns:caldav:supported-calendar-component-set")
            .unwrap()
            .children;
        assert_eq!(set.len(), 2);
        assert_eq!(set[0].name, "urn:ietf:params:xml:ns:caldav:comp");
        assert_eq!(set[0].attribute("name"), Some("VEVENT"));
        assert_eq!(set[0].attribute("x"), None);
        assert_eq!(
            set[1].attributes,
            [("name".into(), "VTODO".into()), ("x".into(), "1".into())]
        );
        let inbox = &r
            .prop("urn:ietf:params:xml:ns:caldav:schedule-inbox-URL")
            .unwrap()
            .children;
        assert_eq!(inbox[0].name, "DAV:href");
        assert_eq!(inbox[0].text, "/c/inbox/");
        // Text only: no children, the text is the value.
        assert!(r.prop("DAV:displayname").unwrap().children.is_empty());
        assert_eq!(r.found("DAV:displayname"), Some("Work"));
        // Items keep their previous form: no attribute text.
        assert_eq!(
            r.found("urn:ietf:params:xml:ns:caldav:supported-calendar-component-set"),
            Some("urn:ietf:params:xml:ns:caldav:comp urn:ietf:params:xml:ns:caldav:comp")
        );
    }

    #[test]
    fn a_property_found_in_a_later_propstat_is_found() {
        let xml = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/a</d:href>
            <d:propstat><d:prop><d:getetag/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
            <d:propstat><d:prop><d:getetag>"2"</d:getetag></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
          </d:response></d:multistatus>"#;
        let r = &parse_multistatus(xml).unwrap().responses[0];
        assert_eq!(r.found("DAV:getetag"), Some("\"2\""));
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
            parse_multistatus("<html><body>Sign in</body></html>"),
            Err(Error::NotMultistatus)
        );
        assert!(matches!(
            parse_multistatus("not xml at all"),
            Err(Error::Xml(_))
        ));
    }
}
