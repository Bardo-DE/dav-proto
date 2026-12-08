use crate::multistatus::text;
use crate::{Error, PropertyName, ns, xml};
use roxmltree::Node;
use std::fmt;
use std::str::FromStr;

/// One precondition or postcondition a `DAV:error` body names (RFC 4918 section 16).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Precondition {
    /// `DAV:valid-sync-token` (RFC 6578): the sync token is no longer good. Start again from
    /// nothing.
    ValidSyncToken,
    /// `no-uid-conflict` (RFC 4791, RFC 6352): another resource in the collection already has
    /// this `UID`. Holds that resource's href, which servers should send but need not.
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
    /// Any other precondition, by its name.
    Other(PropertyName),
}

impl fmt::Display for Precondition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Precondition::ValidSyncToken => f.write_str("valid-sync-token"),
            Precondition::NoUidConflict(None) => f.write_str("no-uid-conflict"),
            Precondition::NoUidConflict(Some(href)) => write!(f, "no-uid-conflict ({href})"),
            Precondition::ValidCalendarData => f.write_str("valid-calendar-data"),
            Precondition::ValidAddressData => f.write_str("valid-address-data"),
            Precondition::SupportedCalendarComponent => f.write_str("supported-calendar-component"),
            Precondition::MaxResourceSize => f.write_str("max-resource-size"),
            Precondition::Other(name) => fmt::Display::fmt(name, f),
        }
    }
}

/// The reason a server gives for refusing a request: a `DAV:error` body (RFC 4918).
///
/// The status says that a request was refused. This says why, by naming the preconditions that
/// failed. Not every refusal has a body, so a body that does not parse is usually not a
/// problem; `unwrap_or_default()` gives an error body that names nothing.
///
/// ```
/// use dav_proto::{ErrorBody, Precondition};
///
/// let body = r#"<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
///   <c:no-uid-conflict><d:href>/cal/old.ics</d:href></c:no-uid-conflict>
/// </d:error>"#;
/// let error: ErrorBody = body.parse()?;
/// assert_eq!(
///     error.preconditions(),
///     [Precondition::NoUidConflict(Some("/cal/old.ics".into()))]
/// );
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ErrorBody {
    preconditions: Vec<Precondition>,
}

impl ErrorBody {
    /// The preconditions named, in order.
    #[must_use]
    pub fn preconditions(&self) -> &[Precondition] {
        &self.preconditions
    }

    /// Iterates over the preconditions named.
    pub fn iter(&self) -> std::slice::Iter<'_, Precondition> {
        self.preconditions.iter()
    }

    /// Whether the body names `precondition`.
    #[must_use]
    pub fn contains(&self, precondition: &Precondition) -> bool {
        self.preconditions.contains(precondition)
    }

    /// Whether the body says the sync token is no longer good (`DAV:valid-sync-token`, RFC
    /// 6578 section 3.2). The next sync report must then start from nothing.
    #[must_use]
    pub fn is_invalid_sync_token(&self) -> bool {
        self.contains(&Precondition::ValidSyncToken)
    }

    /// Whether the body names no precondition.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.preconditions.is_empty()
    }
}

impl<'a> IntoIterator for &'a ErrorBody {
    type Item = &'a Precondition;
    type IntoIter = std::slice::Iter<'a, Precondition>;

    fn into_iter(self) -> Self::IntoIter {
        self.preconditions.iter()
    }
}

impl IntoIterator for ErrorBody {
    type Item = Precondition;
    type IntoIter = std::vec::IntoIter<Precondition>;

    fn into_iter(self) -> Self::IntoIter {
        self.preconditions.into_iter()
    }
}

impl fmt::Display for ErrorBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("request refused")?;
        for (i, precondition) in self.preconditions.iter().enumerate() {
            f.write_str(if i == 0 { ": " } else { ", " })?;
            fmt::Display::fmt(precondition, f)?;
        }
        Ok(())
    }
}

impl std::error::Error for ErrorBody {}

impl FromStr for ErrorBody {
    type Err = Error;

    /// Reads a `DAV:error` body. A document type declaration and deep nesting are refused, as
    /// in [`Multistatus`](crate::Multistatus).
    fn from_str(body: &str) -> Result<Self, Error> {
        let doc = xml::parse(body)?;
        let root = doc.root_element();
        if !root.has_tag_name((ns::DAV, "error")) {
            return Err(Error::NotErrorBody);
        }
        Ok(ErrorBody {
            preconditions: root
                .children()
                .filter(Node::is_element)
                .map(precondition)
                .collect(),
        })
    }
}

xml::reads_bytes!(ErrorBody);

fn precondition(node: Node<'_, '_>) -> Precondition {
    let namespace = node.tag_name().namespace().unwrap_or("");
    let local = node.tag_name().name();
    // RFC 4791 and RFC 6352 each define `no-uid-conflict` and `max-resource-size` in their own
    // namespace, with the same meaning.
    match (namespace, local) {
        (ns::DAV, "valid-sync-token") => Precondition::ValidSyncToken,
        (ns::CALDAV | ns::CARDDAV, "no-uid-conflict") => Precondition::NoUidConflict(
            node.children()
                .find(|c| c.is_element() && c.has_tag_name((ns::DAV, "href")))
                .map(text),
        ),
        (ns::CALDAV, "valid-calendar-data") => Precondition::ValidCalendarData,
        (ns::CARDDAV, "valid-address-data") => Precondition::ValidAddressData,
        (ns::CALDAV, "supported-calendar-component") => Precondition::SupportedCalendarComponent,
        (ns::CALDAV | ns::CARDDAV, "max-resource-size") => Precondition::MaxResourceSize,
        _ => Precondition::Other(PropertyName::new(namespace.to_owned(), local.to_owned())),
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

    fn preconditions(body: &str) -> Vec<Precondition> {
        body.parse::<ErrorBody>().unwrap().preconditions
    }

    #[test]
    fn the_conditions_a_put_meets_are_named() {
        let cases = vec![
            ("<d:valid-sync-token/>", Precondition::ValidSyncToken),
            ("<c:valid-calendar-data/>", Precondition::ValidCalendarData),
            ("<card:valid-address-data/>", Precondition::ValidAddressData),
            (
                "<c:supported-calendar-component/>",
                Precondition::SupportedCalendarComponent,
            ),
            ("<c:max-resource-size/>", Precondition::MaxResourceSize),
            ("<card:max-resource-size/>", Precondition::MaxResourceSize),
            ("<c:no-uid-conflict/>", Precondition::NoUidConflict(None)),
        ];
        for (inner, want) in cases {
            assert_eq!(preconditions(&error(inner)), [want], "{inner}");
        }
    }

    #[test]
    fn a_uid_conflict_names_the_resource_that_has_the_uid() {
        for tag in ["c", "card"] {
            let body = error(&format!(
                "<{tag}:no-uid-conflict><d:href> /cal/work/other.ics </d:href></{tag}:no-uid-conflict>"
            ));
            assert_eq!(
                preconditions(&body),
                [Precondition::NoUidConflict(Some(
                    "/cal/work/other.ics".into()
                ))],
                "{tag}"
            );
        }
    }

    #[test]
    fn a_condition_in_the_wrong_namespace_is_another_one() {
        assert_eq!(
            preconditions(&error("<card:valid-calendar-data/>")),
            [Precondition::Other(PropertyName::new(
                ns::CARDDAV,
                "valid-calendar-data"
            ))]
        );
    }

    #[test]
    fn several_conditions_keep_their_order() {
        assert_eq!(
            preconditions(&error("<c:valid-calendar-data/><c:no-uid-conflict/>")),
            [
                Precondition::ValidCalendarData,
                Precondition::NoUidConflict(None)
            ]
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
            assert!(body.parse::<ErrorBody>().is_err(), "{body}");
            assert!(body.parse::<ErrorBody>().unwrap_or_default().is_empty());
        }
        assert!(r#"<d:error xmlns:d="DAV:"/>"#.parse::<ErrorBody>().unwrap().is_empty());
    }

    #[test]
    fn it_prints_the_conditions() {
        let error: ErrorBody = error("<d:valid-sync-token/><c:no-uid-conflict/>")
            .parse()
            .unwrap();
        assert_eq!(
            error.to_string(),
            "request refused: valid-sync-token, no-uid-conflict"
        );
    }
}
