//! The discovery readers over recorded bodies, and discovery over scripted replies.

use crate::fixture;
use dav_proto::carddav::AddressBookProperties;
use dav_proto::discovery::{Discovered, Discovery, Error, Origin, Step, Until, Uri};
use dav_proto::{HomeSetKind, Multistatus, Request};

#[test]
fn nextcloud_discovery() {
    let principal = fixture("nextcloud-principal.xml");
    assert_eq!(
        principal.current_user_principal(),
        Some("/remote.php/dav/principals/users/alice/")
    );
    let homes = fixture("nextcloud-homes.xml");
    assert_eq!(
        homes.home_sets(HomeSetKind::Calendar),
        ["/remote.php/dav/calendars/alice/"]
    );
    assert_eq!(
        homes.home_sets(HomeSetKind::AddressBook),
        ["/remote.php/dav/addressbooks/users/alice/"]
    );
    let calendars = fixture("nextcloud-calendars.xml");
    assert_eq!(
        calendars.collection_hrefs(HomeSetKind::Calendar),
        ["/remote.php/dav/calendars/alice/personal/"]
    );
    assert_eq!(
        calendars.collection_hrefs(HomeSetKind::AddressBook),
        [] as [&str; 0]
    );
}

#[test]
fn fastmail_discovery() {
    let principal = fixture("fastmail-principal.xml");
    assert_eq!(
        principal.current_user_principal(),
        Some("/dav/principals/user/alice@fastmail.example/")
    );
    assert_eq!(
        principal.home_sets(HomeSetKind::Calendar),
        ["/dav/calendars/user/alice@fastmail.example/"]
    );
    assert_eq!(
        principal.home_sets(HomeSetKind::AddressBook),
        ["/dav/addressbooks/user/alice@fastmail.example/"]
    );
}

#[test]
fn a_collection_is_found_beside_failed_members() {
    let ms = fixture("generic-mixed.xml");
    assert_eq!(
        ms.collection_hrefs(HomeSetKind::Calendar),
        ["/dav/cal/work/"]
    );
}

const HOME_SETS: &str = r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"
  xmlns:card="urn:ietf:params:xml:ns:carddav"><d:response><d:href>/p/</d:href>
  <d:propstat><d:prop>
    <d:current-user-principal><d:href>/principals/ada lovelace/</d:href></d:current-user-principal>
    <c:calendar-home-set><d:href>/cal/ada lovelace/</d:href><d:href>/cal/shared/</d:href></c:calendar-home-set>
    <card:addressbook-home-set><d:href> /books/my books/ </d:href></card:addressbook-home-set>
  </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;

#[test]
fn an_href_with_a_space_in_it_is_one_href_not_two() {
    let status: Multistatus = HOME_SETS.parse().unwrap();
    assert_eq!(
        status.current_user_principal(),
        Some("/principals/ada lovelace/")
    );
    assert_eq!(
        status.home_sets(HomeSetKind::Calendar),
        ["/cal/ada lovelace/", "/cal/shared/"]
    );
    assert_eq!(
        status.home_sets(HomeSetKind::AddressBook),
        ["/books/my books/"]
    );
    let props = AddressBookProperties::from(&status.responses()[0]);
    assert_eq!(
        props.current_user_principal.as_deref(),
        Some("/principals/ada lovelace/")
    );
    assert_eq!(props.address_book_home_set, ["/books/my books/"]);
}

fn multi(responses: &str) -> String {
    format!(
        r#"<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav" xmlns:card="urn:ietf:params:xml:ns:carddav" xmlns:ic="http://apple.com/ns/ical/">{responses}</d:multistatus>"#
    )
}

fn response(href: &str, props: &str) -> String {
    format!(
        "<d:response><d:href>{href}</d:href><d:propstat><d:prop>{props}</d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>"
    )
}

/// Runs discovery against `answers` (path, status, body), returning what it found (or why it
/// stopped) and the requests it asked.
fn run(
    endpoint: &str,
    until: Until,
    wants: &[HomeSetKind],
    origin: Origin,
    answers: &[(&str, u16, String)],
) -> (Result<Discovered, Error>, Vec<Request>) {
    let mut discovery = Discovery::new(endpoint.parse::<Uri>().unwrap())
        .until(until)
        .origin(origin);
    for kind in wants {
        discovery = discovery.home_set(*kind);
    }
    let mut asked = Vec::new();
    loop {
        match discovery.poll() {
            Step::Send(request) => {
                let path = request.uri().to_owned();
                let answer = answers
                    .iter()
                    .find(|(p, _, _)| path.ends_with(p))
                    .unwrap_or_else(|| panic!("nothing scripted for {path}"));
                asked.push(request);
                if let Err(error) = discovery.handle_response(answer.1, answer.2.as_bytes()) {
                    return (Err(error), asked);
                }
            }
            Step::Done(discovered) => return (Ok(discovered), asked),
            step => panic!("unexpected {step:?}"),
        }
    }
}

fn principal_body() -> String {
    multi(&response(
        "/dav/",
        "<d:current-user-principal><d:href>/dav/p/a/</d:href></d:current-user-principal>",
    ))
}

fn homes_body() -> String {
    multi(&response(
        "/dav/p/a/",
        "<c:calendar-home-set><d:href>/dav/cal/a/</d:href></c:calendar-home-set>\
         <card:addressbook-home-set><d:href>/dav/books/a/</d:href></card:addressbook-home-set>",
    ))
}

#[test]
fn discovery_goes_endpoint_principal_homes() {
    let (found, asked) = run(
        "http://dav.example.test/dav/",
        Until::HomeSets,
        &[HomeSetKind::Calendar, HomeSetKind::AddressBook],
        Origin::Same,
        &[
            ("/dav/", 207, principal_body()),
            ("/dav/p/a/", 207, homes_body()),
        ],
    );
    let found = found.unwrap();
    assert_eq!(
        found.principal.as_ref().unwrap().to_string(),
        "http://dav.example.test/dav/p/a/"
    );
    assert_eq!(
        found.home_sets(HomeSetKind::Calendar),
        ["http://dav.example.test/dav/cal/a/".parse::<Uri>().unwrap()]
    );
    assert_eq!(
        found.home_sets(HomeSetKind::AddressBook),
        ["http://dav.example.test/dav/books/a/"
            .parse::<Uri>()
            .unwrap()]
    );
    assert_eq!(asked.len(), 2);
    for request in &asked {
        assert_eq!(request.method(), "PROPFIND");
        assert_eq!(request.header("depth"), Some("0"));
    }
    // The first asks for the principal and both home sets; the second only for the homes.
    let first = asked[0].body();
    assert!(first.contains("current-user-principal") && first.contains("calendar-home-set"));
    let second = asked[1].body();
    assert!(!second.contains("current-user-principal") && second.contains("addressbook-home-set"));
}

#[test]
fn discovery_to_the_principal_asks_once() {
    let (found, asked) = run(
        "http://dav.example.test/dav/",
        Until::Principal,
        &[],
        Origin::Same,
        &[("/dav/", 207, principal_body())],
    );
    assert_eq!(found.unwrap().principal.unwrap().path(), "/dav/p/a/");
    assert_eq!(asked.len(), 1);
    let body = asked[0].body();
    assert!(!body.contains("home-set"), "{body}");
}

#[test]
fn discovery_lists_the_collections_of_a_home_with_names_and_colours() {
    let cal = "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype>";
    let listing = multi(
        &[
            response("/dav/cal/a/", "<d:resourcetype><d:collection/></d:resourcetype>"),
            response(
                "/dav/cal/a/personal/",
                &format!("{cal}<d:displayname>Personal</d:displayname><ic:calendar-color>#0082c9FF</ic:calendar-color>"),
            ),
            response(
                "/dav/cal/a/work stuff/",
                &format!("{cal}<d:displayname>Work</d:displayname>"),
            ),
            response(
                "/dav/cal/a/inbox/",
                "<d:resourcetype><d:collection/><c:schedule-inbox/></d:resourcetype>",
            ),
        ]
        .concat(),
    );
    let (found, _) = run(
        "http://dav.example.test/dav/",
        Until::Collections,
        &[HomeSetKind::Calendar],
        Origin::Same,
        &[
            ("/dav/", 207, principal_body()),
            ("/dav/p/a/", 207, homes_body()),
            ("/dav/cal/a/", 207, listing),
        ],
    );
    let got: Vec<_> = found
        .unwrap()
        .collections
        .into_iter()
        .map(|c| (c.url.to_string(), c.display_name, c.color))
        .collect();
    assert_eq!(
        got,
        [
            (
                "http://dav.example.test/dav/cal/a/personal/".to_owned(),
                Some("Personal".to_owned()),
                Some("#0082c9FF".to_owned())
            ),
            (
                "http://dav.example.test/dav/cal/a/work%20stuff/".to_owned(),
                Some("Work".to_owned()),
                None
            ),
        ]
    );
}

#[test]
fn a_server_without_a_principal_is_read_as_a_home_and_a_collection_as_its_own_member() {
    let plain = multi(&response(
        "/dav/",
        "<d:resourcetype><d:collection/></d:resourcetype>",
    ));
    let (found, asked) = run(
        "http://dav.example.test/dav/",
        Until::Collections,
        &[HomeSetKind::Calendar],
        Origin::Same,
        &[("/dav/", 207, plain)],
    );
    assert_eq!(found.unwrap().collections, []);
    assert_eq!(
        asked.len(),
        2,
        "the endpoint is asked for a principal, then listed as the home"
    );

    let book = multi(&response(
        "/dav/contacts/",
        "<d:resourcetype><d:collection/><card:addressbook/></d:resourcetype><d:displayname>Book</d:displayname>",
    ));
    let (found, _) = run(
        "http://dav.example.test/dav/contacts/",
        Until::Collections,
        &[HomeSetKind::AddressBook],
        Origin::Same,
        &[("/dav/contacts/", 207, book)],
    );
    let found = found.unwrap();
    assert_eq!(found.collections.len(), 1);
    assert_eq!(found.collections[0].display_name.as_deref(), Some("Book"));
}

#[test]
fn a_refusal_a_status_and_a_body_that_is_not_a_multistatus_are_told_apart() {
    let cases = [
        (401, String::new(), Some(Error::Unauthorized)),
        (403, String::new(), Some(Error::Forbidden)),
        (301, String::new(), Some(Error::Status(301))),
        (404, String::new(), Some(Error::Status(404))),
        (500, String::new(), Some(Error::Status(500))),
        (207, "nope".to_owned(), None),
        (200, "<html/>".to_owned(), None),
    ];
    for (status, body, want) in cases {
        let (found, _) = run(
            "http://dav.example.test/dav/",
            Until::Collections,
            &[HomeSetKind::Calendar],
            Origin::Same,
            &[("/dav/", status, body)],
        );
        let got = found.unwrap_err();
        match want {
            Some(want) => assert_eq!(got, want, "{status}"),
            None => assert!(matches!(got, Error::InvalidResponse(_)), "{status}"),
        }
    }
}

#[test]
fn the_principal_stays_known_when_a_later_reply_fails() {
    let mut discovery = Discovery::new("http://dav.example.test/dav/".parse().unwrap())
        .until(Until::HomeSets)
        .home_set(HomeSetKind::Calendar);
    assert!(matches!(discovery.poll(), Step::Send(_)));
    discovery
        .handle_response(207, principal_body().as_bytes())
        .unwrap();
    assert!(matches!(discovery.poll(), Step::Send(_)));
    assert_eq!(
        discovery.handle_response(500, b"").unwrap_err(),
        Error::Status(500)
    );
    let Step::Done(found) = discovery.poll() else {
        panic!("an error ends discovery");
    };
    assert_eq!(found.principal.as_ref().unwrap().path(), "/dav/p/a/");
    assert_eq!(discovery.principal().unwrap().path(), "/dav/p/a/");
}

#[test]
fn polling_again_asks_the_same_question_until_it_is_answered() {
    let mut discovery = Discovery::new("http://dav.example.test/dav/".parse().unwrap());
    let first = discovery.poll();
    assert_eq!(discovery.poll(), first);
    assert!(matches!(first, Step::Send(_)));
    discovery
        .handle_response(207, principal_body().as_bytes())
        .unwrap();
    assert_ne!(discovery.poll(), first);
}

#[test]
fn an_answer_nobody_asked_for_is_an_error_and_changes_nothing() {
    let mut discovery =
        Discovery::new("http://dav.example.test/dav/".parse().unwrap()).until(Until::Principal);
    assert!(matches!(discovery.handle_redirect("/elsewhere/"), Ok(())));
    // A redirect is waiting, so a reply is out of turn.
    let waiting = discovery.poll();
    assert!(matches!(waiting, Step::Redirect(_)));
    assert!(matches!(
        discovery.handle_response(207, b""),
        Err(Error::OutOfOrder(_))
    ));
    assert_eq!(discovery.poll(), waiting);
    discovery.stop();
    assert!(matches!(discovery.poll(), Step::Done(_)));
    assert!(matches!(
        discovery.handle_response(207, b""),
        Err(Error::OutOfOrder(_))
    ));
    assert!(matches!(
        discovery.handle_redirect("/x/"),
        Err(Error::OutOfOrder(_))
    ));
    assert!(matches!(
        discovery.follow("http://dav.example.test/".parse().unwrap()),
        Err(Error::OutOfOrder(_))
    ));
}

#[test]
fn a_redirect_is_the_callers_decision_and_the_request_goes_on_to_the_new_address() {
    let mut discovery = Discovery::new("https://example.test/.well-known/caldav".parse().unwrap())
        .until(Until::Principal);
    let Step::Send(first) = discovery.poll() else {
        panic!("a request first");
    };
    assert_eq!(first.uri(), "https://example.test/.well-known/caldav");
    discovery.handle_redirect("/dav/").unwrap();
    let Step::Redirect(to) = discovery.poll() else {
        panic!("the redirect is offered, not followed");
    };
    assert_eq!(to.to_string(), "https://example.test/dav/");
    discovery.follow(to).unwrap();
    let Step::Send(second) = discovery.poll() else {
        panic!("the same request, to the new address");
    };
    assert_eq!(second.uri(), "https://example.test/dav/");
    assert_eq!(second.method(), first.method());
    assert_eq!(second.body(), first.body());
    discovery
        .handle_response(207, principal_body().as_bytes())
        .unwrap();
    let Step::Done(found) = discovery.poll() else {
        panic!("done");
    };
    assert_eq!(
        found.principal.unwrap().to_string(),
        "https://example.test/dav/p/a/"
    );
}

#[test]
fn a_redirect_to_another_host_moves_the_origin_discovery_holds_to() {
    let mut discovery = Discovery::new("https://example.test/.well-known/caldav".parse().unwrap())
        .until(Until::Principal);
    let _ = discovery.poll();
    discovery
        .handle_redirect("https://dav.example.test/dav/")
        .unwrap();
    let Step::Redirect(to) = discovery.poll() else {
        panic!("redirect");
    };
    assert_eq!(to.host(), Some("dav.example.test"));
    discovery.follow(to).unwrap();
    discovery
        .handle_response(207, principal_body().as_bytes())
        .unwrap();
    let Step::Done(found) = discovery.poll() else {
        panic!("done");
    };
    assert_eq!(
        found.principal.unwrap().to_string(),
        "https://dav.example.test/dav/p/a/"
    );
}

#[test]
fn a_caller_who_will_not_follow_stops_with_what_was_found() {
    let mut discovery = Discovery::new("http://dav.example.test/dav/".parse().unwrap())
        .until(Until::HomeSets)
        .home_set(HomeSetKind::Calendar);
    let _ = discovery.poll();
    discovery
        .handle_response(207, principal_body().as_bytes())
        .unwrap();
    let _ = discovery.poll();
    discovery
        .handle_redirect("https://elsewhere.test/p/")
        .unwrap();
    assert!(matches!(discovery.poll(), Step::Redirect(_)));
    discovery.stop();
    let Step::Done(found) = discovery.poll() else {
        panic!("done");
    };
    assert_eq!(found.principal.as_ref().unwrap().path(), "/dav/p/a/");
    assert_eq!(found.home_sets(HomeSetKind::Calendar), [] as [Uri; 0]);
}

#[test]
fn a_redirect_that_is_not_a_web_address_ends_discovery() {
    let mut discovery = Discovery::new("http://dav.example.test/dav/".parse().unwrap());
    let _ = discovery.poll();
    assert!(matches!(
        discovery.handle_redirect("ftp://dav.example.test/"),
        Err(Error::InvalidLocation(_))
    ));
    assert!(matches!(discovery.poll(), Step::Done(_)));
}

#[test]
fn a_request_redirected_for_ever_is_given_up_on() {
    let mut discovery = Discovery::new("http://dav.example.test/a/".parse().unwrap());
    let mut outcome = Ok(());
    for _ in 0..10 {
        let _ = discovery.poll();
        discovery.handle_redirect("/b/").unwrap();
        let Step::Redirect(to) = discovery.poll() else {
            panic!("a redirect is offered");
        };
        outcome = discovery.follow(to);
        if outcome.is_err() {
            break;
        }
    }
    assert_eq!(outcome, Err(Error::TooManyRedirects));
    assert!(matches!(discovery.poll(), Step::Done(_)));
}

#[test]
fn by_default_discovery_looks_for_both_kinds() {
    let (found, asked) = run(
        "http://dav.example.test/dav/",
        Until::HomeSets,
        &[],
        Origin::Same,
        &[
            ("/dav/", 207, principal_body()),
            ("/dav/p/a/", 207, homes_body()),
        ],
    );
    let found = found.unwrap();
    assert_eq!(found.calendar_home_sets.len(), 1);
    assert_eq!(found.address_book_home_sets.len(), 1);
    assert!(asked[0].body().contains("addressbook-home-set"));
    assert!(asked[0].body().contains("calendar-home-set"));
}

#[test]
fn an_href_to_another_origin_is_followed_only_where_the_scope_allows() {
    let elsewhere = multi(&response(
        "/dav/",
        "<d:current-user-principal><d:href>https://other.example.test/p/a/</d:href></d:current-user-principal>",
    ));
    let answers = [
        ("/dav/", 207, elsewhere),
        (
            "/p/a/",
            207,
            multi(&response(
                "/p/a/",
                "<c:calendar-home-set><d:href>/cal/a/</d:href></c:calendar-home-set>",
            )),
        ),
    ];
    let (found, asked) = run(
        "https://dav.example.test/dav/",
        Until::HomeSets,
        &[HomeSetKind::Calendar],
        Origin::Same,
        &answers,
    );
    let found = found.unwrap();
    assert_eq!(found.principal, None);
    assert_eq!(found.home_sets(HomeSetKind::Calendar), [] as [Uri; 0]);
    assert_eq!(asked.len(), 1, "nothing is sent to the other host");

    let (found, asked) = run(
        "https://dav.example.test/dav/",
        Until::HomeSets,
        &[HomeSetKind::Calendar],
        Origin::Any,
        &answers,
    );
    assert_eq!(
        found.unwrap().home_sets(HomeSetKind::Calendar),
        ["https://other.example.test/cal/a/".parse::<Uri>().unwrap()]
    );
    assert!(asked[1].uri().starts_with("https://other.example.test/"));
}

#[test]
fn the_default_port_is_the_same_origin() {
    let explicit = multi(&response(
        "/dav/",
        "<d:current-user-principal><d:href>https://DAV.example.test:443/p/a/</d:href></d:current-user-principal>",
    ));
    let (found, _) = run(
        "https://dav.example.test/dav/",
        Until::Principal,
        &[],
        Origin::Same,
        &[("/dav/", 207, explicit)],
    );
    assert_eq!(found.unwrap().principal.unwrap().path(), "/p/a/");
}

#[test]
fn a_home_named_twice_is_listed_once() {
    let twice = multi(&response(
        "/dav/",
        "<c:calendar-home-set><d:href>/cal/a</d:href><d:href>/cal/a/</d:href></c:calendar-home-set>",
    ));
    let (found, asked) = run(
        "http://dav.example.test/dav/",
        Until::Collections,
        &[HomeSetKind::Calendar],
        Origin::Same,
        &[("/dav/", 207, twice), ("/cal/a/", 207, multi(""))],
    );
    assert_eq!(found.unwrap().home_sets(HomeSetKind::Calendar).len(), 1);
    assert_eq!(asked.len(), 2);
}

#[test]
fn a_path_href_resolves_on_the_endpoints_origin_with_its_port_and_a_relative_one_too() {
    for (href, want) in [
        (
            "/remote.php/dav/p/ada/",
            "http://127.0.0.1:8080/remote.php/dav/p/ada/",
        ),
        ("http://127.0.0.1:8080/dav/", "http://127.0.0.1:8080/dav/"),
        ("dav/p/", "http://127.0.0.1:8080/dav/p/"),
    ] {
        let body = multi(&response(
            "/sub/",
            &format!(
                "<d:current-user-principal><d:href>{href}</d:href></d:current-user-principal>"
            ),
        ));
        let (found, _) = run(
            "http://127.0.0.1:8080/sub",
            Until::Principal,
            &[],
            Origin::Same,
            &[("/sub", 207, body)],
        );
        assert_eq!(
            found.unwrap().principal.unwrap().to_string(),
            want,
            "{href}"
        );
    }
}
