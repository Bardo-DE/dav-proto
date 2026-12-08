//! Conversions to and from the `http` crate's types (feature `http`).

use crate::{Outcome, Request, Written};

/// Converts to an `http::Request<String>`. The request's path must be a full URL, which is
/// what the builders take when you give them one.
///
/// ```
/// use dav_proto::{PropName, Propfind};
///
/// let request = Propfind::new("https://dav.example.com/dav/")
///     .prop(PropName::DISPLAYNAME)
///     .build();
/// let request = http::Request::try_from(request)?;
/// assert_eq!(request.method(), "PROPFIND");
/// assert_eq!(request.headers()["depth"], "0");
/// # Ok::<(), http::Error>(())
/// ```
impl TryFrom<Request> for http::Request<String> {
    type Error = http::Error;

    fn try_from(request: Request) -> Result<Self, http::Error> {
        let mut builder = http::Request::builder()
            .method(request.method())
            .uri(request.path());
        for (name, value) in request.headers() {
            builder = builder.header(name, value);
        }
        builder.body(request.into_body())
    }
}

impl From<http::StatusCode> for Outcome {
    /// The outcome of a `PUT`, `MKCOL` or `MKCALENDAR`. See [`Outcome::from_delete`] for a
    /// `DELETE`.
    fn from(status: http::StatusCode) -> Self {
        Outcome::from(status.as_u16())
    }
}

impl<B> From<&http::Response<B>> for Written {
    /// Reads the status and the `ETag` header of a reply.
    fn from(response: &http::Response<B>) -> Self {
        let headers = response
            .headers()
            .iter()
            .filter_map(|(name, value)| Some((name.as_str(), value.to_str().ok()?)));
        Written::new(response.status().as_u16(), headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Delete, Depth, Multiget, Put, SyncCollection};

    const URL: &str = "https://dav.example.test/remote.php/dav/";

    #[test]
    fn a_request_keeps_its_method_headers_and_body() {
        let request = Multiget::addressbook(URL).href("/a.vcf").build();
        let converted = http::Request::try_from(request.clone()).unwrap();
        assert_eq!(converted.method().as_str(), "REPORT");
        assert_eq!(converted.uri(), URL);
        assert_eq!(converted.headers()["depth"], Depth::One.as_str());
        assert_eq!(
            converted.headers()["content-type"],
            "application/xml; charset=utf-8"
        );
        assert_eq!(converted.body(), request.body());
        let sync = http::Request::try_from(SyncCollection::new(URL).build()).unwrap();
        assert_eq!(sync.headers()["depth"], "0");
    }

    #[test]
    fn a_conditional_put_has_its_headers() {
        let request = Put::card(URL, "BEGIN:VCARD\r\nEND:VCARD\r\n")
            .if_match("\"e1\"")
            .build();
        let converted = http::Request::try_from(request).unwrap();
        assert_eq!(converted.method().as_str(), "PUT");
        assert_eq!(converted.headers()["if-match"], "\"e1\"");
        assert_eq!(
            converted.headers()["content-type"],
            "text/vcard; charset=utf-8"
        );
        assert!(converted.headers().get("if-none-match").is_none());
    }

    #[test]
    fn a_hostile_etag_is_still_one_header() {
        let request = Delete::new(URL).if_match("\"e\"\r\nX-Evil: 1").build();
        let converted = http::Request::try_from(request).unwrap();
        assert!(converted.headers().get("x-evil").is_none());
        assert!(converted.headers().contains_key("if-match"));
        assert!(converted.body().is_empty());
    }

    #[test]
    fn a_path_that_is_not_a_url_is_an_error() {
        assert!(http::Request::try_from(Delete::new("not a url").build()).is_err());
    }

    #[test]
    fn a_reply_is_read_from_its_status_and_etag() {
        let reply = http::Response::builder()
            .status(204)
            .header("ETag", "\"e2\"")
            .body(())
            .unwrap();
        let written = Written::from(&reply);
        assert_eq!(written.outcome, Outcome::Updated);
        assert_eq!(written.etag, Some("\"e2\"".into()));
        assert_eq!(
            Outcome::from(http::StatusCode::PRECONDITION_FAILED),
            Outcome::PreconditionFailed
        );
    }
}
