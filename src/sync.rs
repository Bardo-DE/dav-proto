use crate::{ETag, Error, ErrorBody, Multistatus, PropertyName};
use std::convert::Infallible;
use std::fmt;
use std::str::FromStr;

/// The token a sync-collection report ends with (RFC 6578).
///
/// The server issues it and the client hands it back unchanged to ask for the changes since.
/// Treat it as opaque: it can be any text, a URL included, and means nothing outside the
/// collection it came from.
///
/// ```
/// use dav_proto::SyncToken;
///
/// let token = SyncToken::from("http://example.com/ns/sync/1234");
/// assert_eq!(token.as_str(), "http://example.com/ns/sync/1234");
/// assert_eq!(token.to_string(), "http://example.com/ns/sync/1234");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct SyncToken(String);

impl SyncToken {
    /// Wraps `token` as the server wrote it.
    #[must_use]
    pub fn new(token: impl Into<String>) -> Self {
        SyncToken(token.into())
    }

    /// The token as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SyncToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for SyncToken {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for SyncToken {
    fn from(token: String) -> Self {
        SyncToken(token)
    }
}

impl From<&str> for SyncToken {
    fn from(token: &str) -> Self {
        SyncToken(token.to_owned())
    }
}

impl From<SyncToken> for String {
    fn from(token: SyncToken) -> Self {
        token.0
    }
}

impl FromStr for SyncToken {
    type Err = Infallible;

    fn from_str(token: &str) -> Result<Self, Infallible> {
        Ok(SyncToken::from(token))
    }
}

impl PartialEq<str> for SyncToken {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for SyncToken {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

/// One change listed by a sync-collection report.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SyncChange {
    /// The resource is new or changed.
    Changed {
        /// Its href.
        href: String,
        /// Its etag, when the server sent one.
        etag: Option<ETag>,
    },
    /// The resource was removed.
    Removed {
        /// Its href.
        href: String,
    },
    /// The server could not report on the resource this time: its row has a status other
    /// than a success or 404, such as 403 or 500. The resource is neither changed nor
    /// removed, so keep what you have and look at it again later.
    Unreadable {
        /// Its href.
        href: String,
        /// The status of its row.
        status: u16,
    },
}

/// How a sync-collection report ends.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum SyncEnd {
    /// Every change is listed. Start the next report from this token.
    Complete(SyncToken),
    /// The server stopped early. The changes listed are good, and a report from this token
    /// lists the rest. Ask again at once; starting over would stop at the same place.
    Truncated(SyncToken),
    /// The reply has no token, so nothing can continue from it. List everything again.
    NoToken,
}

/// The answer to a sync-collection report (RFC 6578): what changed, and where to go next.
///
/// A 404 row is a removal, a 507 row means the server cut the report short, and any other
/// failing row is [`SyncChange::Unreadable`].
///
/// ```
/// use dav_proto::{SyncChange, SyncEnd, SyncReport};
///
/// let body = r#"<d:multistatus xmlns:d="DAV:">
///   <d:response><d:href>/book/a.vcf</d:href>
///     <d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop>
///     <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
///   <d:response><d:href>/book/b.vcf</d:href>
///     <d:status>HTTP/1.1 404 Not Found</d:status></d:response>
///   <d:sync-token>tok-2</d:sync-token>
/// </d:multistatus>"#;
/// let report: SyncReport = body.parse()?;
/// assert_eq!(report.changes.len(), 2);
/// assert!(matches!(report.changes[1], SyncChange::Removed { .. }));
/// assert_eq!(report.end, SyncEnd::Complete("tok-2".into()));
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SyncReport {
    /// What changed, in the server's order.
    pub changes: Vec<SyncChange>,
    /// The token for the next report, and whether that report is due at once.
    pub end: SyncEnd,
}

impl SyncReport {
    /// The token to start the next report from, if the reply gave one.
    #[must_use]
    pub fn token(&self) -> Option<&SyncToken> {
        match &self.end {
            SyncEnd::Complete(token) | SyncEnd::Truncated(token) => Some(token),
            SyncEnd::NoToken => None,
        }
    }

    /// Whether a failed request means the sync token is no longer good, given the HTTP status
    /// and body of the reply.
    ///
    /// That is a 403, 409 or 412 whose `DAV:error` body names the `valid-sync-token`
    /// precondition (RFC 6578 section 3.2). The next report must then start from nothing. A
    /// 507 is not this: a cut-short report is a 207 with a 507 row inside it
    /// ([`SyncEnd::Truncated`]). To test a body you have already read, use
    /// [`ErrorBody::is_invalid_sync_token`].
    ///
    /// ```
    /// use dav_proto::SyncReport;
    ///
    /// let body = br#"<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#;
    /// assert!(SyncReport::is_invalid_token(403, body));
    /// assert!(!SyncReport::is_invalid_token(500, body));
    /// ```
    #[must_use]
    pub fn is_invalid_token(http_status: u16, body: &[u8]) -> bool {
        matches!(http_status, 403 | 409 | 412)
            && ErrorBody::from_bytes(body).is_ok_and(|error| error.is_invalid_sync_token())
    }
}

impl From<&Multistatus> for SyncReport {
    /// Reads the changes and the token out of a sync-collection reply. An empty token counts
    /// as none.
    fn from(reply: &Multistatus) -> Self {
        let mut changes = Vec::new();
        let mut truncated = false;
        for response in reply {
            let href = response.href().to_owned();
            match response.status() {
                Some(404) => changes.push(SyncChange::Removed { href }),
                Some(507) => truncated = true,
                Some(status) if !(200..300).contains(&status) => {
                    changes.push(SyncChange::Unreadable { href, status });
                }
                _ => changes.push(SyncChange::Changed {
                    href,
                    etag: response
                        .value(&PropertyName::GETETAG)
                        .filter(|etag| !etag.is_empty())
                        .map(ETag::from),
                }),
            }
        }
        let end = match reply
            .sync_token()
            .filter(|token| !token.as_str().is_empty())
        {
            None => SyncEnd::NoToken,
            Some(token) if truncated => SyncEnd::Truncated(token.clone()),
            Some(token) => SyncEnd::Complete(token.clone()),
        };
        SyncReport { changes, end }
    }
}

impl FromStr for SyncReport {
    type Err = Error;

    fn from_str(body: &str) -> Result<Self, Error> {
        Ok(SyncReport::from(&body.parse::<Multistatus>()?))
    }
}

crate::xml::reads_bytes!(SyncReport);

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(xml: &str) -> SyncReport {
        xml.parse().unwrap()
    }

    #[test]
    fn a_token_reads_as_the_text_it_wraps() {
        let token = SyncToken::from("tok");
        assert_eq!(token, "tok");
        assert_eq!(token.to_string(), "tok");
        assert_eq!(token.as_ref(), "tok");
        assert_eq!("tok".parse::<SyncToken>(), Ok(token.clone()));
        assert_eq!(SyncToken::from(String::from("tok")), token);
        assert_eq!(String::from(token), "tok");
    }

    #[test]
    fn changes_removals_and_the_next_token() {
        let r = reply(
            r#"<d:multistatus xmlns:d="DAV:">
              <d:response><d:href>/b/a.vcf</d:href><d:propstat><d:prop><d:getetag>"e1"</d:getetag></d:prop>
                <d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response>
              <d:response><d:href>/b/gone.vcf</d:href><d:status>HTTP/1.1 404 Not Found</d:status></d:response>
              <d:sync-token>tok-2</d:sync-token></d:multistatus>"#,
        );
        assert_eq!(
            r.changes,
            [
                SyncChange::Changed {
                    href: "/b/a.vcf".into(),
                    etag: Some("\"e1\"".into())
                },
                SyncChange::Removed {
                    href: "/b/gone.vcf".into()
                },
            ]
        );
        assert_eq!(r.end, SyncEnd::Complete("tok-2".into()));
        assert_eq!(r.token(), Some(&SyncToken::from("tok-2")));
    }

    #[test]
    fn a_507_response_is_a_truncation_that_keeps_its_token() {
        let cut = reply(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/b/</d:href>
              <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>
              <d:sync-token>tok-3</d:sync-token></d:multistatus>"#,
        );
        assert_eq!(cut.end, SyncEnd::Truncated("tok-3".into()));
        assert_eq!(cut.changes, []);
    }

    #[test]
    fn no_token_or_an_empty_one_is_no_token() {
        assert_eq!(
            reply(r#"<d:multistatus xmlns:d="DAV:"/>"#).end,
            SyncEnd::NoToken
        );
        let empty =
            reply(r#"<d:multistatus xmlns:d="DAV:"><d:sync-token></d:sync-token></d:multistatus>"#);
        assert_eq!(empty.token(), None);
        // A truncation with no token cannot be continued either.
        let cut = reply(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/b/</d:href>
              <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response></d:multistatus>"#,
        );
        assert_eq!(cut.end, SyncEnd::NoToken);
    }

    #[test]
    fn a_failed_row_is_neither_a_change_nor_a_removal() {
        let r = reply(
            r#"<d:multistatus xmlns:d="DAV:">
              <d:response><d:href>/b/x</d:href>
                <d:status>HTTP/1.1 403 Forbidden</d:status></d:response>
              <d:response><d:href>/b/y</d:href>
                <d:status>HTTP/1.1 500 Internal Server Error</d:status></d:response>
              <d:sync-token>t</d:sync-token></d:multistatus>"#,
        );
        assert_eq!(
            r.changes,
            [
                SyncChange::Unreadable {
                    href: "/b/x".into(),
                    status: 403
                },
                SyncChange::Unreadable {
                    href: "/b/y".into(),
                    status: 500
                },
            ]
        );
        assert_eq!(r.end, SyncEnd::Complete("t".into()));
    }

    #[test]
    fn invalid_token_answers() {
        const ERR: &[u8] = br#"<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#;
        const EMPTY: &[u8] = b"";
        const BARE: &[u8] = b"<d:error xmlns:d=\"DAV:\"/>";
        const CASES: &[(u16, &[u8], bool)] = &[
            (403, ERR, true),
            (409, ERR, true),
            (412, ERR, true),
            (507, EMPTY, false),
            (507, ERR, false),
            (403, BARE, false),
            (207, ERR, false),
            (401, ERR, false),
        ];
        for (code, body, want) in CASES {
            assert_eq!(
                SyncReport::is_invalid_token(*code, body),
                *want,
                "{code} {body:?}"
            );
        }
    }
}
