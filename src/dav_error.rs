use crate::multistatus::text;
use crate::{Error, PropName, ns};
use roxmltree::{Document, Node};
use std::fmt;
use std::str::FromStr;

/// One condition a `DAV:error` body names.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Violation {
    /// `DAV:valid-sync-token`: the sync token is no longer good. Start again from nothing.
    ValidSyncToken,
    /// `no-uid-conflict`: another resource in the collection already has this `UID`. Holds
    /// that resource's href, which servers should send but need not.
    NoUidConflict(Option<String>),
    /// `valid-calendar-data`: the body is not valid iCalendar.
    ValidCalendarData,
    /// `valid-address-data`: the body is not valid vCard.
    ValidAddressData,
    /// `supported-calendar-component`: the calendar does not take this kind of component, such
    /// as a to-do put into an events-only calendar.
    SupportedCalendarComponent,
    /// `max-resource-size`: the body is larger than the collection allows.
    MaxResourceSize,
    /// Any other condition, by its name.
    Other(PropName),
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::ValidSyncToken => f.write_str("valid-sync-token"),
            Violation::NoUidConflict(None) => f.write_str("no-uid-conflict"),
            Violation::NoUidConflict(Some(href)) => write!(f, "no-uid-conflict ({href})"),
            Violation::ValidCalendarData => f.write_str("valid-calendar-data"),
            Violation::ValidAddressData => f.write_str("valid-address-data"),
            Violation::SupportedCalendarComponent => f.write_str("supported-calendar-component"),
            Violation::MaxResourceSize => f.write_str("max-resource-size"),
            Violation::Other(name) => fmt::Display::fmt(name, f),
        }
    }
}

/// The reason a server gives for refusing a request: a `DAV:error` body (RFC 4918).
///
/// The status says that a request was refused. This says why, by naming the conditions that
/// failed. Not every refusal has a body, so a body that does not parse is usually not a
/// problem; `unwrap_or_default()` gives an error that names nothing.
///
/// ```
/// use dav_proto::{DavError, Violation};
///
/// let body = r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
///   <c:no-uid-conflict><d:href>/cal/old.ics</d:href></c:no-uid-conflict>
/// </d:error>"#;
/// let error: DavError = body.parse()?;
/// assert_eq!(
///     error.violations(),
///     [Violation::NoUidConflict(Some("/cal/old.ics".into()))]
/// );
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DavError {
    violations: Vec<Violation>,
}

impl DavError {
    /// The conditions named, in order.
    #[must_use]
    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    /// Iterates over the conditions named.
    pub fn iter(&self) -> std::slice::Iter<'_, Violation> {
        self.violations.iter()
    }

    /// Whether the body names `violation`.
    #[must_use]
    pub fn contains(&self, violation: &Violation) -> bool {
        self.violations.contains(violation)
    }

    /// Whether the body names no condition.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.violations.is_empty()
    }
}

impl<'a> IntoIterator for &'a DavError {
    type Item = &'a Violation;
    type IntoIter = std::slice::Iter<'a, Violation>;

    fn into_iter(self) -> Self::IntoIter {
        self.violations.iter()
    }
}

impl IntoIterator for DavError {
    type Item = Violation;
    type IntoIter = std::vec::IntoIter<Violation>;

    fn into_iter(self) -> Self::IntoIter {
        self.violations.into_iter()
    }
}

impl fmt::Display for DavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("request refused")?;
        for (i, violation) in self.violations.iter().enumerate() {
            f.write_str(if i == 0 { ": " } else { ", " })?;
            fmt::Display::fmt(violation, f)?;
        }
        Ok(())
    }
}

impl std::error::Error for DavError {}

impl FromStr for DavError {
    type Err = Error;

    /// Reads a `DAV:error` body. A document type declaration is refused, as in
    /// [`Multistatus`](crate::Multistatus).
    fn from_str(body: &str) -> Result<Self, Error> {
        let doc = Document::parse(body).map_err(|e| Error::Xml(e.to_string()))?;
        let root = doc.root_element();
        if !root.has_tag_name((ns::DAV, "error")) {
            return Err(Error::NotDavError);
        }
        Ok(DavError {
            violations: root
                .children()
                .filter(Node::is_element)
                .map(violation)
                .collect(),
        })
    }
}

fn violation(node: Node<'_, '_>) -> Violation {
    let namespace = node.tag_name().namespace().unwrap_or("");
    let local = node.tag_name().name();
    // RFC 4791 and RFC 6352 each define `no-uid-conflict` and `max-resource-size` in their own
    // namespace, with the same meaning.
    match (namespace, local) {
        (ns::DAV, "valid-sync-token") => Violation::ValidSyncToken,
        (ns::CALDAV | ns::CARDDAV, "no-uid-conflict") => Violation::NoUidConflict(
            node.children()
                .find(|c| c.is_element() && c.has_tag_name((ns::DAV, "href")))
                .map(text),
        ),
        (ns::CALDAV, "valid-calendar-data") => Violation::ValidCalendarData,
        (ns::CARDDAV, "valid-address-data") => Violation::ValidAddressData,
        (ns::CALDAV, "supported-calendar-component") => Violation::SupportedCalendarComponent,
        (ns::CALDAV | ns::CARDDAV, "max-resource-size") => Violation::MaxResourceSize,
        _ => Violation::Other(PropName::new(namespace.to_owned(), local.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(inner: &str) -> String {
        format!(
            r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav">{inner}</d:error>"#
        )
    }

    fn violations(body: &str) -> Vec<Violation> {
        body.parse::<DavError>().unwrap().violations
    }

    #[test]
    fn the_conditions_a_put_meets_are_named() {
        let cases = vec![
            ("<d:valid-sync-token/>", Violation::ValidSyncToken),
            ("<c:valid-calendar-data/>", Violation::ValidCalendarData),
            ("<card:valid-address-data/>", Violation::ValidAddressData),
            (
                "<c:supported-calendar-component/>",
                Violation::SupportedCalendarComponent,
            ),
            ("<c:max-resource-size/>", Violation::MaxResourceSize),
            ("<card:max-resource-size/>", Violation::MaxResourceSize),
            ("<c:no-uid-conflict/>", Violation::NoUidConflict(None)),
        ];
        for (inner, want) in cases {
            assert_eq!(violations(&error(inner)), [want], "{inner}");
        }
    }

    #[test]
    fn a_uid_conflict_names_the_resource_that_has_the_uid() {
        for tag in ["c", "card"] {
            let body = error(&format!(
                "<{tag}:no-uid-conflict><d:href> /cal/work/other.ics </d:href></{tag}:no-uid-conflict>"
            ));
            assert_eq!(
                violations(&body),
                [Violation::NoUidConflict(Some("/cal/work/other.ics".into()))],
                "{tag}"
            );
        }
    }

    #[test]
    fn a_condition_in_the_wrong_namespace_is_another_one() {
        assert_eq!(
            violations(&error("<card:valid-calendar-data/>")),
            [Violation::Other(PropName::new(
                ns::CARDDAV,
                "valid-calendar-data"
            ))]
        );
    }

    #[test]
    fn several_conditions_keep_their_order() {
        assert_eq!(
            violations(&error("<c:valid-calendar-data/><c:no-uid-conflict/>")),
            [Violation::ValidCalendarData, Violation::NoUidConflict(None)]
        );
    }

    #[test]
    fn a_body_that_is_not_an_error_is_an_error() {
        const CASES: &[&str] = &[
            "",
            "Forbidden",
            "<html><body>valid-sync-token</body></html>",
            r#"<d:multistatus xmlns:d="DAV:"><d:valid-sync-token/></d:multistatus>"#,
            r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#,
        ];
        for body in CASES {
            assert!(body.parse::<DavError>().is_err(), "{body}");
            assert!(body.parse::<DavError>().unwrap_or_default().is_empty());
        }
        assert!(r#"<d:error xmlns:d="DAV:"/>"#.parse::<DavError>().unwrap().is_empty());
    }

    #[test]
    fn it_prints_the_conditions() {
        let error: DavError = error("<d:valid-sync-token/><c:no-uid-conflict/>")
            .parse()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "request refused: valid-sync-token, no-uid-conflict"
        );
    }
}
