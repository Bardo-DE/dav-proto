//! The requests as `http::Request<String>` (feature `http`), and as `http::Request<Vec<u8>>`.
//!
//! The latter are in [`bytes`]: the bodies of the crate root with their method, `Depth` and `Content-Type`. The URI
//! is the caller's, already resolved.

use crate::write::{Condition, NewAddressBook, NewCalendar, ObjectKind, Write, Written};
use crate::{AddressbookQuery, CalendarQuery, Depth, Multiget, SyncLevel};
use ::http::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use ::http::{Method, Request, Response, Uri};

const XML: &str = "application/xml; charset=utf-8";

/// A PROPFIND of `props` on `uri` at `depth`.
pub fn propfind(uri: Uri, depth: Depth, props: &[&str]) -> Request<String> {
    xml(method(b"PROPFIND"), uri, depth, crate::propfind(props))
}

/// A sync-collection REPORT on `uri` from `token` (empty for the first listing).
pub fn sync_collection(uri: Uri, token: &str, level: SyncLevel, props: &[&str]) -> Request<String> {
    let body = crate::sync_collection(token, level, props);
    xml(method(b"REPORT"), uri, Depth::Zero, body)
}

/// A multiget REPORT on the collection at `uri` for `hrefs`.
pub fn multiget(uri: Uri, kind: Multiget, hrefs: &[&str]) -> Request<String> {
    xml(
        method(b"REPORT"),
        uri,
        Depth::One,
        crate::multiget(kind, hrefs),
    )
}

/// A calendar-query REPORT on the calendar at `uri`.
pub fn calendar_query(uri: Uri, query: &CalendarQuery<'_>) -> Request<String> {
    xml(
        method(b"REPORT"),
        uri,
        Depth::One,
        crate::calendar_query(query),
    )
}

/// An addressbook-query REPORT on the address book at `uri`.
pub fn addressbook_query(uri: Uri, query: &AddressbookQuery<'_>) -> Request<String> {
    xml(
        method(b"REPORT"),
        uri,
        Depth::One,
        crate::addressbook_query(query),
    )
}

/// A PUT of an iCalendar object or a vCard (by `kind`) to `uri` under `condition`.
pub fn put(
    uri: Uri,
    kind: ObjectKind,
    body: impl Into<String>,
    condition: &Condition,
) -> Request<String> {
    from_write(uri, crate::write::put("", kind, body, condition))
}

/// A DELETE of `uri` under `condition`.
pub fn delete(uri: Uri, condition: &Condition) -> Request<String> {
    from_write(uri, crate::write::delete("", condition))
}

/// An extended MKCOL at `uri` that makes an address book.
pub fn mkcol_addressbook(uri: Uri, book: &NewAddressBook<'_>) -> Request<String> {
    from_write(uri, crate::write::mkcol_addressbook("", book))
}

/// A MKCALENDAR at `uri`.
pub fn mkcalendar(uri: Uri, calendar: &NewCalendar<'_>) -> Request<String> {
    from_write(uri, crate::write::mkcalendar("", calendar))
}

/// `write` sent to `uri`: the [`Write`]'s method, headers and body, and `uri` for its path.
pub fn from_write(uri: Uri, write: Write) -> Request<String> {
    let mut request = Request::new(write.body);
    *request.method_mut() = method(write.method.as_bytes());
    *request.uri_mut() = uri;
    for (name, value) in write.headers {
        // A header this crate wrote is printable ASCII and never fails here. If one a caller put
        // in a `Write` does, a value that matches no etag stands in rather than dropping it:
        // dropping an `If-Match` would turn a conditional write into a blind one.
        let value =
            HeaderValue::from_str(&value).unwrap_or_else(|_| HeaderValue::from_static("\"\""));
        if let Ok(name) = HeaderName::from_bytes(name.as_bytes()) {
            request.headers_mut().insert(name, value);
        }
    }
    request
}

/// How a write went, read from the reply: its status and its `ETag` header.
#[must_use]
pub fn written<B>(response: &Response<B>) -> Written {
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?)));
    Written::read(response.status().as_u16(), headers)
}

/// The same requests with the body as bytes, `http::Request<Vec<u8>>`, which is what an HTTP
/// seam sends.
pub mod bytes {
    use crate::write::{Condition, NewAddressBook, NewCalendar, ObjectKind};
    use crate::{AddressbookQuery, CalendarQuery, Depth, Multiget, SyncLevel};
    use ::http::{Request, Uri};

    /// [`super::propfind`] with a byte body.
    pub fn propfind(uri: Uri, depth: Depth, props: &[&str]) -> Request<Vec<u8>> {
        super::propfind(uri, depth, props).map(String::into_bytes)
    }

    /// [`super::sync_collection`] with a byte body.
    pub fn sync_collection(
        uri: Uri,
        token: &str,
        level: SyncLevel,
        props: &[&str],
    ) -> Request<Vec<u8>> {
        super::sync_collection(uri, token, level, props).map(String::into_bytes)
    }

    /// [`super::multiget`] with a byte body.
    pub fn multiget(uri: Uri, kind: Multiget, hrefs: &[&str]) -> Request<Vec<u8>> {
        super::multiget(uri, kind, hrefs).map(String::into_bytes)
    }

    /// [`super::calendar_query`] with a byte body.
    pub fn calendar_query(uri: Uri, query: &CalendarQuery<'_>) -> Request<Vec<u8>> {
        super::calendar_query(uri, query).map(String::into_bytes)
    }

    /// [`super::addressbook_query`] with a byte body.
    pub fn addressbook_query(uri: Uri, query: &AddressbookQuery<'_>) -> Request<Vec<u8>> {
        super::addressbook_query(uri, query).map(String::into_bytes)
    }

    /// [`super::put`] with a byte body.
    pub fn put(
        uri: Uri,
        kind: ObjectKind,
        body: impl Into<String>,
        condition: &Condition,
    ) -> Request<Vec<u8>> {
        super::put(uri, kind, body, condition).map(String::into_bytes)
    }

    /// [`super::delete`] with a byte body (empty).
    pub fn delete(uri: Uri, condition: &Condition) -> Request<Vec<u8>> {
        super::delete(uri, condition).map(String::into_bytes)
    }

    /// [`super::mkcol_addressbook`] with a byte body.
    pub fn mkcol_addressbook(uri: Uri, book: &NewAddressBook<'_>) -> Request<Vec<u8>> {
        super::mkcol_addressbook(uri, book).map(String::into_bytes)
    }

    /// [`super::mkcalendar`] with a byte body.
    pub fn mkcalendar(uri: Uri, calendar: &NewCalendar<'_>) -> Request<Vec<u8>> {
        super::mkcalendar(uri, calendar).map(String::into_bytes)
    }
}

fn xml(method: Method, uri: Uri, depth: Depth, body: String) -> Request<String> {
    let mut request = Request::new(body);
    *request.method_mut() = method;
    *request.uri_mut() = uri;
    let headers = request.headers_mut();
    headers.insert(
        HeaderName::from_static("depth"),
        HeaderValue::from_static(depth.as_str()),
    );
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(XML));
    request
}

/// An extension method. Both names used here are valid tokens, so this never fails.
fn method(name: &'static [u8]) -> Method {
    Method::from_bytes(name).unwrap_or(Method::GET)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::names::GETETAG;

    fn uri() -> Uri {
        Uri::from_static("https://dav.example.test/remote.php/dav/")
    }

    #[test]
    fn a_propfind_has_its_method_depth_and_type() {
        let request = propfind(uri(), Depth::One, &[GETETAG]);
        assert_eq!(request.method().as_str(), "PROPFIND");
        assert_eq!(request.uri(), &uri());
        assert_eq!(request.headers()["depth"], "1");
        assert_eq!(request.headers()[CONTENT_TYPE], XML);
        assert!(request.body().contains("<d:getetag/>"));
    }

    #[test]
    fn the_byte_requests_are_the_string_requests_with_their_body_as_bytes() {
        let text = propfind(uri(), Depth::One, &[GETETAG]);
        let request = bytes::propfind(uri(), Depth::One, &[GETETAG]);
        assert_eq!(request.body(), text.body().as_bytes());
        assert_eq!(request.method(), text.method());
        assert_eq!(request.headers(), text.headers());
        let get = bytes::multiget(uri(), Multiget::Addressbook, &["/a.vcf"]);
        assert_eq!(get.headers()["depth"], "1");
        let sync = bytes::sync_collection(uri(), "t", SyncLevel::One, &[GETETAG]);
        assert_eq!(sync.headers()["depth"], "0");
    }

    #[test]
    fn reports_are_depth_zero_for_sync_and_one_for_multiget() {
        let sync = sync_collection(uri(), "t", SyncLevel::One, &[GETETAG]);
        assert_eq!(sync.method().as_str(), "REPORT");
        assert_eq!(sync.headers()["depth"], "0");
        let get = multiget(uri(), Multiget::Addressbook, &["/a.vcf"]);
        assert_eq!(get.method().as_str(), "REPORT");
        assert_eq!(get.headers()["depth"], "1");
        assert!(get.body().contains("addressbook-multiget"));
    }

    #[test]
    fn a_conditional_put_has_its_headers_and_body() {
        let request = put(
            uri(),
            ObjectKind::Addressbook,
            "BEGIN:VCARD\r\nEND:VCARD\r\n",
            &Condition::IfMatch("\"e1\"".into()),
        );
        assert_eq!(request.method().as_str(), "PUT");
        assert_eq!(request.uri(), &uri());
        assert_eq!(request.headers()["if-match"], "\"e1\"");
        assert_eq!(request.headers()[CONTENT_TYPE], "text/vcard; charset=utf-8");
        assert!(request.headers().get("if-none-match").is_none());
        assert!(request.body().starts_with("BEGIN:VCARD"));
        let create = put(uri(), ObjectKind::Calendar, "x", &Condition::CreateOnly);
        assert_eq!(create.headers()["if-none-match"], "*");
    }

    #[test]
    fn a_hostile_etag_is_still_one_header() {
        let request = delete(uri(), &Condition::IfMatch("\"e\"\r\nX-Evil: 1".into()));
        assert_eq!(request.method().as_str(), "DELETE");
        assert!(request.headers().get("x-evil").is_none());
        assert!(request.headers().contains_key("if-match"));
        assert!(request.body().is_empty());
    }

    #[test]
    fn collections_are_made_with_their_methods() {
        let book = mkcol_addressbook(uri(), &NewAddressBook::default());
        assert_eq!(book.method().as_str(), "MKCOL");
        assert_eq!(book.headers()[CONTENT_TYPE], XML);
        let calendar = bytes::mkcalendar(uri(), &NewCalendar::default());
        assert_eq!(calendar.method().as_str(), "MKCALENDAR");
        assert!(!calendar.body().is_empty());
    }

    #[test]
    fn queries_are_depth_one_reports() {
        let calendar = calendar_query(uri(), &CalendarQuery::default());
        assert_eq!(calendar.method().as_str(), "REPORT");
        assert_eq!(calendar.headers()["depth"], "1");
        assert!(calendar.body().contains("calendar-query"));
        let book = bytes::addressbook_query(uri(), &AddressbookQuery::default());
        assert_eq!(book.method().as_str(), "REPORT");
        assert_eq!(book.headers()["depth"], "1");
    }

    #[test]
    fn a_reply_is_read_from_its_status_and_etag() {
        let reply = Response::builder()
            .status(204)
            .header("ETag", "\"e2\"")
            .body(())
            .unwrap();
        let written = written(&reply);
        assert_eq!(written.outcome, crate::Outcome::Updated);
        assert_eq!(written.etag.as_deref(), Some("\"e2\""));
    }
}
