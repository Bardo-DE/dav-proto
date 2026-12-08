//! The public API a sync client leans on: matching by namespace, the typed `CardDAV` view and
//! the request bodies.

use dav_proto::carddav::AddressBookProperties;
use dav_proto::{
    Multiget, Multistatus, PropertyName, Propfind, ResourceType, SyncCollection, SyncToken, ns,
};

fn well_formed(xml: &str) -> roxmltree::Document<'_> {
    roxmltree::Document::parse(xml).unwrap_or_else(|e| panic!("{e}: {xml}"))
}

fn parse(xml: &str) -> Multistatus {
    xml.parse().unwrap()
}

#[test]
fn elements_are_matched_by_namespace_whatever_the_prefix() {
    const CASES: &[&str] = &[
        r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/a</d:href></d:response></d:multistatus>"#,
        r#"<D:multistatus xmlns:D="DAV:"><D:response><D:href>/a</D:href></D:response></D:multistatus>"#,
        r#"<multistatus xmlns="DAV:"><response><href>/a</href></response></multistatus>"#,
    ];
    for xml in CASES {
        let reply = parse(xml);
        assert_eq!(reply.len(), 1, "{xml}");
        assert_eq!(reply.responses()[0].href(), "/a", "{xml}");
    }
}

#[test]
fn an_element_in_another_namespace_is_not_the_dav_one() {
    let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:x="urn:x"><x:response><d:href>/a</d:href></x:response></d:multistatus>"#;
    assert!(parse(xml).is_empty());
}

#[test]
fn properties_from_a_failed_propstat_are_left_out() {
    let xml = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav">
      <d:response><d:href>/p/</d:href>
        <d:propstat><d:prop><d:displayname>Me</d:displayname>
          <d:resourcetype><d:collection/><c:addressbook/><x:other xmlns:x="urn:x"/></d:resourcetype>
        </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
        <d:propstat><d:prop><d:getetag>"lie"</d:getetag></d:prop>
          <d:status>HTTP/1.1 404 Not Found</d:status></d:propstat>
      </d:response></d:multistatus>"#;
    let props = AddressBookProperties::from(&parse(xml).responses()[0]);
    assert_eq!(props.display_name.as_deref(), Some("Me"));
    assert_eq!(props.etag, None);
    assert_eq!(
        props.resource_types,
        [
            ResourceType::Collection,
            ResourceType::AddressBook,
            ResourceType::Other(PropertyName::new("urn:x", "other"))
        ]
    );
    assert!(props.is_address_book());
}

#[test]
fn a_sync_report_carries_its_new_token_and_its_removals() {
    let xml = r#"<d:multistatus xmlns:d="DAV:">
      <d:response><d:href>/book/a.vcf</d:href>
        <d:propstat><d:prop><d:getetag>"1"</d:getetag></d:prop>
        <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
      <d:response><d:href>/book/b.vcf</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>
      <d:sync-token>http://x.test/sync/2</d:sync-token>
    </d:multistatus>"#;
    let reply = parse(xml);
    assert_eq!(
        reply.sync_token(),
        Some(&SyncToken::from("http://x.test/sync/2"))
    );
    assert_eq!(
        AddressBookProperties::from(&reply.responses()[0])
            .etag
            .unwrap(),
        "\"1\""
    );
    assert!(!reply.responses()[0].is_not_found());
    assert!(reply.responses()[1].is_not_found());
}

#[test]
fn a_multistatus_reads_through_each_standard_trait() {
    let xml = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/a</d:href></d:response><d:response><d:href>/b</d:href></d:response></d:multistatus>"#;
    let from_str: Multistatus = xml.parse().unwrap();
    let try_from = Multistatus::try_from(xml).unwrap();
    assert_eq!(from_str, try_from);
    let hrefs: Vec<&str> = (&from_str)
        .into_iter()
        .map(dav_proto::Response::href)
        .collect();
    assert_eq!(hrefs, ["/a", "/b"]);
    assert_eq!(from_str.iter().count(), 2);
    assert_eq!(
        from_str.get("/b").map(dav_proto::Response::href),
        Some("/b")
    );
    let owned: Vec<String> = from_str.into_iter().map(|r| r.href().to_owned()).collect();
    assert_eq!(owned, ["/a", "/b"]);
}

#[test]
fn principal_and_home_hrefs_are_read_from_inside_their_properties() {
    let xml = r#"<multistatus xmlns="DAV:" xmlns:c="urn:ietf:params:xml:ns:carddav"><response><href>/</href>
      <propstat><prop>
        <current-user-principal><href>/principals/me/</href></current-user-principal>
        <c:addressbook-home-set><href>/home/one/</href><href>/home/two/</href></c:addressbook-home-set>
      </prop><status>HTTP/1.1 200 OK</status></propstat></response></multistatus>"#;
    let props = AddressBookProperties::from(&parse(xml).responses()[0]);
    assert_eq!(
        props.current_user_principal.as_deref(),
        Some("/principals/me/")
    );
    assert_eq!(props.address_book_home_set, ["/home/one/", "/home/two/"]);
}

#[test]
fn address_data_in_cdata_is_read_as_text() {
    let xml = "<d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:carddav\"><d:response><d:href>/a</d:href><d:propstat><d:prop><c:address-data><![CDATA[BEGIN:VCARD\r\nFN:A & B\r\nEND:VCARD]]></c:address-data></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>";
    let data = AddressBookProperties::from(&parse(xml).responses()[0])
        .address_data
        .unwrap();
    assert!(data.contains("FN:A & B"), "{data}");
}

#[test]
fn a_reply_that_is_not_a_multistatus_is_an_error_not_an_empty_one() {
    const CASES: &[&str] = &[
        "<html><body>Sign in</body></html>",
        "not xml at all",
        r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><d:multistatus xmlns:d="DAV:">&a;</d:multistatus>"#,
    ];
    for xml in CASES {
        assert!(xml.parse::<Multistatus>().is_err(), "{xml}");
    }
}

#[test]
fn hostile_bodies_never_panic() {
    const CASES: &[&str] = &[
        "",
        "<",
        "<d:multistatus",
        "\u{0}",
        r#"<d:multistatus xmlns:d="DAV:"><d:response><d:propstat><d:status>HTTP/1.1 999999999999 X</d:status></d:propstat></d:response></d:multistatus>"#,
        r#"<d:multistatus xmlns:d="DAV:"><d:response><d:status/></d:response><d:sync-token/></d:multistatus>"#,
    ];
    for xml in CASES {
        let _ = xml.parse::<Multistatus>();
        let _ = xml.parse::<dav_proto::SyncReport>();
        let _ = xml.parse::<dav_proto::ErrorBody>();
        let _ = xml.parse::<dav_proto::Quota>();
    }
}

#[test]
fn a_propfind_names_each_property_in_its_namespace() {
    let request = Propfind::new("/")
        .property(PropertyName::CURRENT_USER_PRINCIPAL)
        .property(PropertyName::ADDRESS_BOOK_HOME_SET)
        .build();
    let doc = well_formed(request.body());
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
            (Some(ns::DAV), "current-user-principal"),
            (Some(ns::CARDDAV), "addressbook-home-set")
        ]
    );
}

#[test]
fn a_sync_token_and_hrefs_are_escaped_into_the_body() {
    let request = SyncCollection::new("/b/")
        .token("http://x.test/sync?a=1&b=<2>")
        .property(PropertyName::GETETAG)
        .build();
    let doc = well_formed(request.body());
    let token = doc
        .descendants()
        .find(|n| n.has_tag_name((ns::DAV, "sync-token")))
        .and_then(|n| n.text());
    assert_eq!(token, Some("http://x.test/sync?a=1&b=<2>"));

    let request = Multiget::address_book("/book/")
        .hrefs(["/book/a&b.vcf", "/book/c.vcf"])
        .build();
    let doc = well_formed(request.body());
    assert!(
        doc.root_element()
            .has_tag_name((ns::CARDDAV, "addressbook-multiget"))
    );
    let hrefs: Vec<&str> = doc
        .descendants()
        .filter(|n| n.has_tag_name((ns::DAV, "href")))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(hrefs, ["/book/a&b.vcf", "/book/c.vcf"]);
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
            (Some(ns::CARDDAV), "address-data")
        ]
    );
}

#[test]
fn a_first_sync_sends_an_empty_token() {
    let request = SyncCollection::new("/b/")
        .property(PropertyName::GETETAG)
        .build();
    assert!(request.body().contains("<d:sync-token></d:sync-token>"));
    assert!(request.body().contains("<d:getetag/>"));
}

#[test]
fn a_reply_is_read_from_bytes_as_well_as_from_text() {
    let xml = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/a</d:href></d:response><d:sync-token>t</d:sync-token></d:multistatus>"#;
    let from_text: Multistatus = xml.parse().unwrap();
    assert_eq!(Multistatus::from_bytes(xml.as_bytes()).unwrap(), from_text);
    assert_eq!(
        Multistatus::try_from(xml.as_bytes()).unwrap(),
        Multistatus::try_from(xml).unwrap()
    );
    let report = dav_proto::SyncReport::from_bytes(xml.as_bytes()).unwrap();
    assert_eq!(report.token(), Some(&SyncToken::from("t")));
    let body = br#"<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#;
    assert!(
        dav_proto::ErrorBody::from_bytes(body)
            .unwrap()
            .is_invalid_sync_token()
    );
    assert!(dav_proto::Quota::from_bytes(xml.as_bytes()).is_ok());
}

#[test]
fn bytes_that_are_not_utf8_are_refused_not_guessed_at() {
    assert!(matches!(
        Multistatus::from_bytes(&[0x3c, 0xff, 0xfe]),
        Err(dav_proto::Error::Xml(_))
    ));
    assert!(dav_proto::ErrorBody::from_bytes(&[0xff]).is_err());
}

#[test]
fn a_document_type_declaration_and_deep_nesting_are_refused() {
    let dtd =
        r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><d:multistatus xmlns:d="DAV:">&a;</d:multistatus>"#;
    assert!(matches!(
        dtd.parse::<Multistatus>(),
        Err(dav_proto::Error::Xml(_))
    ));
    let deep = format!(
        r#"<d:multistatus xmlns:d="DAV:">{}{}</d:multistatus>"#,
        "<x>".repeat(100),
        "</x>".repeat(100)
    );
    let error = deep.parse::<Multistatus>().unwrap_err();
    assert!(matches!(error, dav_proto::Error::Xml(_)));
    assert!(std::error::Error::source(&error).is_some());
    assert!(deep.parse::<dav_proto::ErrorBody>().is_err());
}
