//! The reason a server gives for refusing a request: the `DAV:error` body of RFC 4918 section 16.
//!
//! Its child elements each name a precondition or postcondition that failed.
//! A status says that a write was refused; this says why, in the words of the RFC that defines
//! the condition. `CalDAV` and `CardDAV` add the ones a `PUT` meets (`no-uid-conflict`,
//! `valid-calendar-data`, ...), and RFC 6578 the `valid-sync-token` of a report.

use crate::multistatus::text;
use crate::names::{CALDAV, CARDDAV, DAV, qualify};
use roxmltree::{Document, Node};

/// One condition a `DAV:error` body names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// `DAV:valid-sync-token`: the token of a sync-collection report is no longer good
    /// (RFC 6578 section 3.2). Ask again from nothing.
    ValidSyncToken,
    /// `no-uid-conflict`: another resource of the collection already has the `UID` of the one
    /// put (RFC 4791 section 5.3.2.1, RFC 6352 section 6.3.2.1). Holds the href of that
    /// resource, which servers should report but need not.
    NoUidConflict(Option<String>),
    /// `CALDAV:valid-calendar-data`: the body is not valid iCalendar.
    ValidCalendarData,
    /// `CARDDAV:valid-address-data`: the body is not valid vCard.
    ValidAddressData,
    /// `CALDAV:supported-calendar-component`: the calendar does not take a component of this
    /// kind (a `VTODO` put into an events-only calendar).
    SupportedCalendarComponent,
    /// `max-resource-size`: the body is larger than the collection's limit.
    MaxResourceSize,
    /// Any other condition, by its qualified name (`DAV:lock-token-submitted`,
    /// `urn:ietf:params:xml:ns:caldav:supported-filter`).
    Other(String),
}

/// The conditions a `DAV:error` body names, in order.
///
/// A body that is not XML, whose root is not `DAV:error`, or that has a document type
/// declaration (refused rather than expanded, as in [`crate::parse_multistatus`]) names none:
/// the status alone is then all the server said.
#[must_use]
pub fn parse_error(body: &str) -> Vec<Violation> {
    let Ok(doc) = Document::parse(body) else {
        return Vec::new();
    };
    let root = doc.root_element();
    if !root.has_tag_name((DAV, "error")) {
        return Vec::new();
    }
    root.children()
        .filter(Node::is_element)
        .map(violation)
        .collect()
}

fn violation(node: Node<'_, '_>) -> Violation {
    let namespace = node.tag_name().namespace();
    let local = node.tag_name().name();
    // RFC 4791 and RFC 6352 each define `no-uid-conflict` and `max-resource-size` in their own
    // namespace, with the same meaning.
    match (namespace.unwrap_or(""), local) {
        (DAV, "valid-sync-token") => Violation::ValidSyncToken,
        (CALDAV | CARDDAV, "no-uid-conflict") => Violation::NoUidConflict(
            node.children()
                .find(|c| c.is_element() && c.has_tag_name((DAV, "href")))
                .map(text),
        ),
        (CALDAV, "valid-calendar-data") => Violation::ValidCalendarData,
        (CARDDAV, "valid-address-data") => Violation::ValidAddressData,
        (CALDAV, "supported-calendar-component") => Violation::SupportedCalendarComponent,
        (CALDAV | CARDDAV, "max-resource-size") => Violation::MaxResourceSize,
        _ => Violation::Other(qualify(namespace, local)),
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
            assert_eq!(parse_error(&error(inner)), [want], "{inner}");
        }
    }

    #[test]
    fn a_uid_conflict_names_the_resource_that_has_the_uid() {
        for tag in ["c", "card"] {
            let body = error(&format!(
                "<{tag}:no-uid-conflict><d:href> /cal/work/other.ics </d:href></{tag}:no-uid-conflict>"
            ));
            assert_eq!(
                parse_error(&body),
                [Violation::NoUidConflict(Some("/cal/work/other.ics".into()))],
                "{tag}"
            );
        }
    }

    #[test]
    fn a_condition_in_the_wrong_namespace_is_another_one() {
        // `valid-calendar-data` is CalDAV's; a card server does not mean it.
        assert_eq!(
            parse_error(&error("<card:valid-calendar-data/>")),
            [Violation::Other(
                "urn:ietf:params:xml:ns:carddav:valid-calendar-data".into()
            )]
        );
        let locked = error("<d:lock-token-submitted><d:href>/x/</d:href></d:lock-token-submitted>");
        assert_eq!(
            parse_error(&locked),
            [Violation::Other("DAV:lock-token-submitted".into())]
        );
    }

    #[test]
    fn several_conditions_keep_their_order() {
        assert_eq!(
            parse_error(&error("<c:valid-calendar-data/><c:no-uid-conflict/>")),
            [Violation::ValidCalendarData, Violation::NoUidConflict(None)]
        );
    }

    #[test]
    fn a_body_that_is_not_an_error_names_nothing() {
        const CASES: &[&str] = &[
            "",
            "Forbidden",
            "<html><body>valid-sync-token</body></html>",
            r#"<d:multistatus xmlns:d="DAV:"><d:valid-sync-token/></d:multistatus>"#,
            r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#,
            r#"<d:error xmlns:d="DAV:"/>"#,
        ];
        for body in CASES {
            assert!(parse_error(body).is_empty(), "{body}");
        }
    }
}
