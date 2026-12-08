//! Syncs an address book: a first full listing, then only what changed since the token.
//!
//! The "server" here is a function with canned replies, so the example runs without a
//! network. To use a real one, send each `Request` with your HTTP client instead of calling
//! `canned_server`.
//!
//! `cargo run --example sync_address_book`

use dav_proto::{
    Error, Multiget, PropertyName, Request, SyncChange, SyncCollection, SyncEnd, SyncReport,
    SyncToken,
};

const BOOK: &str = "https://dav.example.com/books/ada/";

/// Stands in for the HTTP round trip: returns the status and body the server would send.
fn canned_server(request: &Request) -> (u16, &'static str) {
    let body = request.body();
    if request.method() == "REPORT" && body.contains("sync-collection") {
        if body.contains("<d:sync-token></d:sync-token>") {
            // First listing: everything there is.
            (207, FIRST)
        } else if body.contains("<d:sync-token>tok-1</d:sync-token>") {
            // Later: one card changed, one removed, one more page to come.
            (207, SECOND)
        } else if body.contains("<d:sync-token>tok-2</d:sync-token>") {
            (207, THIRD)
        } else {
            // A token the server has forgotten.
            (412, EXPIRED)
        }
    } else {
        (404, "")
    }
}

/// Asks for what changed since `token`, and reads the answer.
fn sync(token: &str) -> Result<SyncReport, Error> {
    let request = SyncCollection::new(BOOK)
        .token(token)
        .property(PropertyName::GETETAG)
        .build();
    let (status, body) = canned_server(&request);
    if SyncReport::is_invalid_token(status, body.as_bytes()) {
        println!("the server forgot token {token:?}; listing everything again");
        return sync("");
    }
    body.parse()
}

fn main() -> Result<(), Error> {
    // A token saved by an earlier run, which the server has since forgotten.
    let mut token = SyncToken::from("stale-token");
    loop {
        let report = sync(token.as_str())?;
        let mut to_fetch = Vec::new();
        for change in &report.changes {
            match change {
                SyncChange::Changed { href, etag } => {
                    let etag = etag.as_ref().map_or("no etag", |e| e.as_str());
                    println!("changed {href} ({etag})");
                    to_fetch.push(href.clone());
                }
                SyncChange::Removed { href } => println!("removed {href}"),
                SyncChange::Unreadable { href, status } => {
                    println!("could not read {href} ({status}); keeping what we have");
                }
                _ => {}
            }
        }
        if !to_fetch.is_empty() {
            // Fetch the changed cards in one request.
            let count = to_fetch.len();
            let request = Multiget::address_book(BOOK).hrefs(to_fetch).build();
            println!(
                "fetching {count} card(s) with one {} request",
                request.method()
            );
        }
        match report.end {
            SyncEnd::Complete(next) => {
                println!("complete; next time start from {next}\n");
                if next == "tok-3" {
                    break;
                }
                token = next;
            }
            SyncEnd::Truncated(next) => {
                println!("the server stopped early; asking again from {next}\n");
                token = next;
            }
            SyncEnd::NoToken => {
                println!("no token in the reply; listing everything again\n");
                token = SyncToken::default();
            }
            _ => break,
        }
    }
    Ok(())
}

const FIRST: &str = r#"<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/books/ada/lovelace.vcf</d:href>
    <d:propstat><d:prop><d:getetag>"a1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:response><d:href>/books/ada/babbage.vcf</d:href>
    <d:propstat><d:prop><d:getetag>"b1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:sync-token>tok-1</d:sync-token>
</d:multistatus>"#;

// One change, one removal, and a 507 response: the server stopped early.
const SECOND: &str = r#"<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/books/ada/lovelace.vcf</d:href>
    <d:propstat><d:prop><d:getetag>"a2"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:response><d:href>/books/ada/babbage.vcf</d:href>
    <d:status>HTTP/1.1 404 Not Found</d:status></d:response>
  <d:response><d:href>/books/ada/</d:href>
    <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>
  <d:sync-token>tok-2</d:sync-token>
</d:multistatus>"#;

const THIRD: &str = r#"<d:multistatus xmlns:d="DAV:">
  <d:response><d:href>/books/ada/menabrea.vcf</d:href>
    <d:propstat><d:prop><d:getetag>"c1"</d:getetag></d:prop>
    <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
  <d:sync-token>tok-3</d:sync-token>
</d:multistatus>"#;

const EXPIRED: &str = r#"<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#;
