//! `CardDAV` (RFC 6352): address book queries, making address books, and a typed view of an
//! address book's properties.

use crate::xml::{HEAD, XML_TYPE, asked, escape, push_unique};
use crate::{Depth, ETag, Error, PropertyName, Request, ResourceType, Response, SyncToken, ns};
use std::fmt::{self, Write as _};
use std::str::FromStr;

/// The `CardDAV` properties of one [`Response`], as far as the server returned them.
///
/// A property the server did not return is `None` or empty, never a guess.
///
/// ```
/// use dav_proto::{Multistatus, carddav};
///
/// let body = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
///   <d:response><d:href>/book/</d:href><d:propstat><d:prop>
///     <d:resourcetype><d:collection/><c:addressbook/></d:resourcetype>
///     <d:displayname>Friends</d:displayname>
///   </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
/// </d:multistatus>"#;
/// let reply: Multistatus = body.parse()?;
/// let props = carddav::AddressBookProperties::from(&reply.responses()[0]);
/// assert!(props.is_address_book());
/// assert_eq!(props.display_name.as_deref(), Some("Friends"));
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct AddressBookProperties {
    /// The kinds named in `resourcetype`.
    pub resource_types: Vec<ResourceType>,
    /// `current-user-principal`: the principal's href.
    pub current_user_principal: Option<String>,
    /// `addressbook-home-set`: the collections that hold the principal's address books.
    pub address_book_home_set: Vec<String>,
    /// `displayname`.
    pub display_name: Option<String>,
    /// `addressbook-description`.
    pub description: Option<String>,
    /// `getetag`.
    pub etag: Option<ETag>,
    /// `sync-token` of the collection.
    pub sync_token: Option<SyncToken>,
    /// `address-data`: the card as vCard text.
    pub address_data: Option<String>,
}

impl From<&Response> for AddressBookProperties {
    /// The properties `response` returned with a 2xx status.
    fn from(response: &Response) -> Self {
        let text = |name: &PropertyName| response.value(name).map(str::to_owned);
        AddressBookProperties {
            resource_types: response.resource_types(),
            current_user_principal: response
                .first_href(&PropertyName::CURRENT_USER_PRINCIPAL)
                .map(str::to_owned),
            address_book_home_set: response
                .hrefs(&PropertyName::ADDRESS_BOOK_HOME_SET)
                .into_iter()
                .map(str::to_owned)
                .collect(),
            display_name: text(&PropertyName::DISPLAYNAME),
            description: text(&PropertyName::ADDRESS_BOOK_DESCRIPTION),
            etag: response.value(&PropertyName::GETETAG).map(ETag::from),
            sync_token: text(&PropertyName::SYNC_TOKEN).map(SyncToken::from),
            address_data: text(&PropertyName::ADDRESS_DATA),
        }
    }
}

impl AddressBookProperties {
    /// Whether the resource is an address book.
    #[must_use]
    pub fn is_address_book(&self) -> bool {
        self.resource_types.contains(&ResourceType::AddressBook)
    }
}

/// How text is compared and ordered, by an RFC 4790 collation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Collation {
    /// `i;unicode-casemap`: case-insensitive over Unicode. Every server supports it.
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

impl fmt::Display for Collation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Collation {
    type Err = Error;

    /// Reads a collation identifier, whatever its case. One this crate has no name for is
    /// [`Error::UnknownCollation`].
    fn from_str(name: &str) -> Result<Self, Error> {
        const ALL: [Collation; 3] = [
            Collation::UnicodeCasemap,
            Collation::AsciiCasemap,
            Collation::Octet,
        ];
        ALL.into_iter()
            .find(|c| c.as_str().eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| Error::UnknownCollation(name.to_owned()))
    }
}

/// Whether a card must meet any or all of an [`AddressBookQuery`]'s filters (the `test`
/// attribute of RFC 6352 section 10.5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Test {
    /// A card matches when any filter does.
    #[default]
    AnyOf,
    /// A card matches only when every filter does.
    AllOf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchType {
    Equals,
    Contains,
    StartsWith,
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

/// A text comparison for [`AddressBookQuery::filter`].
///
/// ```
/// use dav_proto::carddav::TextMatch;
///
/// let name = TextMatch::contains("lovelace");
/// let not_work = TextMatch::equals("work").negated();
/// # let _ = (name, not_work);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextMatch {
    value: String,
    match_type: MatchType,
    collation: Collation,
    negate: bool,
}

impl TextMatch {
    fn new(value: impl Into<String>, match_type: MatchType) -> Self {
        TextMatch {
            value: value.into(),
            match_type,
            collation: Collation::default(),
            negate: false,
        }
    }

    /// The property is exactly `value`.
    pub fn equals(value: impl Into<String>) -> Self {
        TextMatch::new(value, MatchType::Equals)
    }

    /// The property has `value` somewhere in it.
    pub fn contains(value: impl Into<String>) -> Self {
        TextMatch::new(value, MatchType::Contains)
    }

    /// The property starts with `value`.
    pub fn starts_with(value: impl Into<String>) -> Self {
        TextMatch::new(value, MatchType::StartsWith)
    }

    /// The property ends with `value`.
    pub fn ends_with(value: impl Into<String>) -> Self {
        TextMatch::new(value, MatchType::EndsWith)
    }

    /// Matches the cards where the comparison does not hold.
    #[must_use]
    pub fn negated(mut self) -> Self {
        self.negate = true;
        self
    }

    /// Compares with this collation instead of the default [`Collation::UnicodeCasemap`].
    #[must_use]
    pub fn collation(mut self, collation: Collation) -> Self {
        self.collation = collation;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum Data {
    Omit,
    #[default]
    Full,
    Only(Vec<String>),
}

/// Builds an `addressbook-query` `REPORT` (RFC 6352 section 8.6), which asks the server for
/// the cards whose properties match.
///
/// Each match comes back with its `getetag` and its `address-data`. With no
/// [`filter`](AddressBookQuery::filter), every card matches. A server that cut the result
/// short says so with a 507 response for the collection in the reply.
///
/// ```
/// use dav_proto::carddav::{AddressBookQuery, TextMatch};
///
/// let request = AddressBookQuery::new("/dav/book/")
///     .filter("FN", TextMatch::contains("lovelace"))
///     .filter("EMAIL", TextMatch::contains("lovelace"))
///     .limit(20)
///     .build();
/// assert_eq!(request.method(), "REPORT");
/// assert!(request.body().contains(r#"<c:filter test="anyof">"#));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct AddressBookQuery {
    uri: String,
    test: Test,
    filters: Vec<(String, TextMatch)>,
    data: Data,
    props: Vec<PropertyName>,
    limit: Option<u32>,
}

impl AddressBookQuery {
    /// A query of the address book at `uri`.
    pub fn new(uri: impl Into<String>) -> Self {
        AddressBookQuery {
            uri: uri.into(),
            test: Test::AnyOf,
            filters: Vec::new(),
            data: Data::Full,
            props: Vec::new(),
            limit: None,
        }
    }

    /// Sets whether a card must meet any or all of the filters. The default is
    /// [`Test::AnyOf`].
    pub fn test(mut self, test: Test) -> Self {
        self.test = test;
        self
    }

    /// Adds a filter on the vCard property `vcard_prop` (`FN`, `EMAIL`, `NICKNAME`).
    pub fn filter(mut self, vcard_prop: impl Into<String>, text: TextMatch) -> Self {
        self.filters.push((vcard_prop.into(), text));
        self
    }

    /// Returns only these vCard properties of each card; the server leaves out the rest.
    pub fn returning<S: Into<String>>(mut self, vcard_props: impl IntoIterator<Item = S>) -> Self {
        self.data = Data::Only(vcard_props.into_iter().map(Into::into).collect());
        self
    }

    /// Returns the etags alone, without `address-data`.
    pub fn without_address_data(mut self) -> Self {
        self.data = Data::Omit;
        self
    }

    /// Asks for one more property of each match.
    pub fn property(mut self, name: PropertyName) -> Self {
        push_unique(&mut self.props, name);
        self
    }

    /// Asks for at most `n` matches.
    pub fn limit(mut self, n: u32) -> Self {
        self.limit = Some(n);
        self
    }

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut wanted = vec![PropertyName::GETETAG];
        for name in self.props {
            if name != PropertyName::ADDRESS_DATA {
                push_unique(&mut wanted, name);
            }
        }
        let mut props = asked(&wanted);
        match &self.data {
            Data::Omit => {}
            Data::Full => props.push_str("<c:address-data/>"),
            Data::Only(names) => {
                props.push_str("<c:address-data>");
                for name in names {
                    let _ = write!(props, r#"<c:prop name="{}"/>"#, escape(name));
                }
                props.push_str("</c:address-data>");
            }
        }
        let test = match self.test {
            Test::AnyOf => "anyof",
            Test::AllOf => "allof",
        };
        let mut filters = String::new();
        for (name, text) in &self.filters {
            let negate = if text.negate {
                r#" negate-condition="yes""#
            } else {
                ""
            };
            let _ = write!(
                filters,
                r#"<c:prop-filter name="{}"><c:text-match collation="{}" match-type="{}"{negate}>{}</c:text-match></c:prop-filter>"#,
                escape(name),
                text.collation.as_str(),
                text.match_type.as_str(),
                escape(&text.value)
            );
        }
        let limit = self
            .limit
            .map(|n| format!("<c:limit><c:nresults>{n}</c:nresults></c:limit>"))
            .unwrap_or_default();
        let body = format!(
            r#"{HEAD}<c:addressbook-query xmlns:d="{}" xmlns:c="{}"><d:prop>{props}</d:prop><c:filter test="{test}">{filters}</c:filter>{limit}</c:addressbook-query>"#,
            ns::DAV,
            ns::CARDDAV
        );
        Request::xml("REPORT", self.uri, Some(Depth::One), body)
    }
}

impl From<AddressBookQuery> for Request {
    fn from(builder: AddressBookQuery) -> Self {
        builder.build()
    }
}

/// Builds an extended `MKCOL` request (RFC 5689, RFC 6352 section 6.3.1), which makes an
/// address book.
///
/// ```
/// use dav_proto::carddav::CreateAddressBook;
///
/// let request = CreateAddressBook::new("/dav/books/friends/")
///     .display_name("Friends")
///     .build();
/// assert_eq!(request.method(), "MKCOL");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct CreateAddressBook {
    uri: String,
    display_name: Option<String>,
    description: Option<String>,
}

impl CreateAddressBook {
    /// A new address book at `uri`.
    pub fn new(uri: impl Into<String>) -> Self {
        CreateAddressBook {
            uri: uri.into(),
            display_name: None,
            description: None,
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

    /// Builds the request.
    pub fn build(self) -> Request {
        let mut props =
            String::from("<d:resourcetype><d:collection/><c:addressbook/></d:resourcetype>");
        if let Some(name) = &self.display_name {
            let _ = write!(props, "<d:displayname>{}</d:displayname>", escape(name));
        }
        if let Some(text) = &self.description {
            let _ = write!(
                props,
                "<c:addressbook-description>{}</c:addressbook-description>",
                escape(text)
            );
        }
        let body = format!(
            r#"{HEAD}<d:mkcol xmlns:d="{}" xmlns:c="{}"><d:set><d:prop>{props}</d:prop></d:set></d:mkcol>"#,
            ns::DAV,
            ns::CARDDAV
        );
        Request::new("MKCOL", self.uri)
            .with_header("Content-Type", XML_TYPE)
            .with_body(body)
    }
}

impl From<CreateAddressBook> for Request {
    fn from(builder: CreateAddressBook) -> Self {
        builder.build()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Multistatus;

    fn well_formed(xml: &str) -> roxmltree::Document<'_> {
        roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"))
    }

    fn attr<'a>(doc: &'a roxmltree::Document<'_>, name: &str, attribute: &str) -> Option<&'a str> {
        doc.descendants()
            .find(|n| n.has_tag_name((ns::CARDDAV, name)))
            .and_then(|n| n.attribute(attribute))
    }

    fn props_of(xml: &str) -> AddressBookProperties {
        AddressBookProperties::from(&xml.parse::<Multistatus>().unwrap().responses()[0])
    }

    #[test]
    fn an_unauthenticated_principal_is_no_principal() {
        let props = props_of(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/</d:href>
          <d:propstat><d:prop><d:current-user-principal><d:unauthenticated/></d:current-user-principal></d:prop>
          <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        );
        assert_eq!(props.current_user_principal, None);
    }

    #[test]
    fn a_collection_sync_token_and_a_name_are_read() {
        let props = props_of(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/book/</d:href>
          <d:propstat><d:prop><d:displayname>Friends</d:displayname><d:sync-token>s-1</d:sync-token>
          <d:resourcetype><d:collection/><d:principal/></d:resourcetype></d:prop>
          <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#,
        );
        assert_eq!(props.display_name.as_deref(), Some("Friends"));
        assert_eq!(props.sync_token, Some(SyncToken::from("s-1")));
        assert_eq!(
            props.resource_types,
            [ResourceType::Collection, ResourceType::Principal]
        );
        assert!(!props.is_address_book());
    }

    #[test]
    fn an_address_book_query_matches_text_in_properties() {
        // RFC 6352 section 8.6.4: FN or EMAIL contains the text.
        let request = AddressBookQuery::new("/book/")
            .filter("FN", TextMatch::contains("daboo"))
            .filter("EMAIL", TextMatch::contains("daboo"))
            .returning(["VERSION", "UID", "FN", "EMAIL"])
            .build();
        assert_eq!(request.header("Depth"), Some("1"));
        let doc = well_formed(request.body());
        assert!(
            doc.root_element()
                .has_tag_name((ns::CARDDAV, "addressbook-query"))
        );
        assert_eq!(attr(&doc, "filter", "test"), Some("anyof"));
        let names: Vec<&str> = doc
            .descendants()
            .filter(|n| n.has_tag_name((ns::CARDDAV, "prop-filter")))
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(names, ["FN", "EMAIL"]);
        assert_eq!(
            attr(&doc, "text-match", "collation"),
            Some("i;unicode-casemap")
        );
        assert_eq!(attr(&doc, "text-match", "match-type"), Some("contains"));
        assert_eq!(attr(&doc, "text-match", "negate-condition"), None);
        let returned: Vec<&str> = doc
            .descendants()
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.has_tag_name((ns::CARDDAV, "address-data")))
            })
            .filter_map(|n| n.attribute("name"))
            .collect();
        assert_eq!(returned, ["VERSION", "UID", "FN", "EMAIL"]);
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((ns::CARDDAV, "limit")))
        );
    }

    #[test]
    fn a_negated_match_a_collation_and_a_limit() {
        let request = AddressBookQuery::new("/book/")
            .test(Test::AllOf)
            .filter(
                "NICKNAME",
                TextMatch::starts_with("m&e")
                    .collation(Collation::Octet)
                    .negated(),
            )
            .without_address_data()
            .limit(2)
            .build();
        let doc = well_formed(request.body());
        assert_eq!(attr(&doc, "filter", "test"), Some("allof"));
        assert_eq!(attr(&doc, "text-match", "collation"), Some("i;octet"));
        assert_eq!(attr(&doc, "text-match", "match-type"), Some("starts-with"));
        assert_eq!(attr(&doc, "text-match", "negate-condition"), Some("yes"));
        let text = doc
            .descendants()
            .find(|n| n.has_tag_name((ns::CARDDAV, "text-match")))
            .and_then(|n| n.text());
        assert_eq!(text, Some("m&e"));
        let limit = doc
            .descendants()
            .find(|n| n.has_tag_name((ns::CARDDAV, "nresults")))
            .and_then(|n| n.text());
        assert_eq!(limit, Some("2"));
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((ns::CARDDAV, "address-data")))
        );
    }

    #[test]
    fn a_query_with_no_filters_matches_every_card() {
        let request = AddressBookQuery::new("/book/").build();
        let doc = well_formed(request.body());
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((ns::CARDDAV, "filter")))
        );
        assert!(
            !doc.descendants()
                .any(|n| n.has_tag_name((ns::CARDDAV, "prop-filter")))
        );
        assert!(
            doc.descendants()
                .any(|n| n.has_tag_name((ns::CARDDAV, "address-data")))
        );
    }

    #[test]
    fn an_extended_mkcol_makes_an_address_book() {
        let request = CreateAddressBook::new("/home/lisa/addressbook/")
            .display_name("Lisa's & Co <Contacts>")
            .description("My primary address book.")
            .build();
        assert_eq!(request.method(), "MKCOL");
        assert_eq!(request.header("Content-Type"), Some(XML_TYPE));
        let doc = well_formed(request.body());
        assert!(doc.root_element().has_tag_name((ns::DAV, "mkcol")));
        let kinds: Vec<(Option<&str>, &str)> = doc
            .descendants()
            .filter(|n| {
                n.parent()
                    .is_some_and(|p| p.has_tag_name((ns::DAV, "resourcetype")))
            })
            .map(|n| (n.tag_name().namespace(), n.tag_name().name()))
            .collect();
        assert_eq!(
            kinds,
            [
                (Some(ns::DAV), "collection"),
                (Some(ns::CARDDAV), "addressbook")
            ]
        );
        let text = |namespace: &str, name: &str| {
            doc.descendants()
                .find(|n| n.has_tag_name((namespace, name)))
                .and_then(|n| n.text())
        };
        assert_eq!(text(ns::DAV, "displayname"), Some("Lisa's & Co <Contacts>"));
        assert_eq!(
            text(ns::CARDDAV, "addressbook-description"),
            Some("My primary address book.")
        );
        let bare = CreateAddressBook::new("/b/").build();
        assert!(
            !well_formed(bare.body())
                .descendants()
                .any(|n| n.has_tag_name((ns::DAV, "displayname")))
        );
    }
}
