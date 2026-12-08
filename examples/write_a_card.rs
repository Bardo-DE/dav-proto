//! Writes a card safely: create it without replacing anyone's card, update it only if nobody
//! changed it, and cope when somebody did.
//!
//! The "server" here is a function with canned replies, so the example runs without a
//! network. To use a real one, send each request with your HTTP client instead.
//!
//! `cargo run --example write_a_card`

use dav_proto::{ETag, Put, Request, WriteResponse, WriteStatus};

const CARD_URL: &str = "https://dav.example.com/books/ada/lovelace.vcf";

fn card(note: &str) -> String {
    format!("BEGIN:VCARD\r\nVERSION:4.0\r\nFN:Ada Lovelace\r\nNOTE:{note}\r\nEND:VCARD\r\n")
}

/// Stands in for the HTTP round trip: returns the status and headers the server would send.
/// It holds one card, with the etag `"e1"`.
fn canned_server(
    request: &Request,
    stored_etag: &mut Option<&'static str>,
) -> (u16, Vec<(&'static str, &'static str)>) {
    match (request.header("If-None-Match"), request.header("If-Match")) {
        (Some("*"), _) if stored_etag.is_some() => (412, vec![]),
        (Some("*"), _) => {
            *stored_etag = Some("\"e1\"");
            (201, vec![("ETag", "\"e1\"")])
        }
        (_, Some(held)) if Some(held) == *stored_etag => {
            *stored_etag = Some("\"e2\"");
            (204, vec![("ETag", "\"e2\"")])
        }
        (_, Some(_)) => (412, vec![]),
        _ => (204, vec![]),
    }
}

fn main() {
    let mut server = None;

    // 1. Create the card. `create_only` makes the server refuse if something is there.
    let request = Put::card(CARD_URL, card("first draft"))
        .create_only()
        .build();
    let (status, headers) = canned_server(&request, &mut server);
    let written = WriteResponse::from_parts(status, headers);
    println!("create: {:?}", written.status);
    assert_eq!(written.status, WriteStatus::Created);
    let mut etag: ETag = written.etag.expect("the server sent an etag");

    // 2. Update it, but only if it is still the version we wrote.
    let request = Put::card(CARD_URL, card("second draft"))
        .if_match(etag.clone())
        .build();
    let (status, headers) = canned_server(&request, &mut server);
    let written = WriteResponse::from_parts(status, headers);
    println!("update: {:?}", written.status);
    assert_eq!(written.status, WriteStatus::Updated);
    // Keep the new etag. Without one, read the card again before the next update.
    if let Some(new) = written.etag {
        etag = new;
    }
    println!("we now hold {etag}");

    // 3. Update again with an out-of-date etag, as if another client had written in between.
    let stale = ETag::new("\"e1\"");
    let request = Put::card(CARD_URL, card("third draft"))
        .if_match(stale)
        .build();
    let (status, headers) = canned_server(&request, &mut server);
    match WriteResponse::from_parts(status, headers).status {
        WriteStatus::PreconditionFailed => {
            // Nothing was overwritten. Read the card again, merge, and send again.
            println!("update: 412, somebody else changed the card; read it again and merge");
        }
        WriteStatus::Updated => println!("update: done"),
        other if other.is_retryable() => println!("update: {other:?}; try again later"),
        other => println!("update: refused for good ({other:?})"),
    }
}
