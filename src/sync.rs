use crate::{DavError, ETag, Error, Multistatus, PropName, Violation};
use std::str::FromStr;

/// One change listed by a sync-collection report.
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

/// How a sync-collection report ends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncEnd {
    /// Every change is listed. Start the next report from this token.
    Complete(String),
    /// The server stopped early. The changes listed are good, and a report from this token
    /// lists the rest. Ask again at once; starting over would stop at the same place.
    Truncated(String),
    /// The reply has no token, so nothing can continue from it. List everything again.
    Missing,
}

/// The answer to a sync-collection report (RFC 6578): what changed, and where to go next.
///
/// A 404 response is a removal, and a 507 response means the server cut the report short.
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
pub struct SyncReport {
    /// What changed, in the server's order.
    pub changes: Vec<SyncChange>,
    /// The token for the next report, and whether that report is due at once.
    pub end: SyncEnd,
}

impl SyncReport {
    /// The token to start the next report from, if the reply gave one.
    #[must_use]
    pub fn token(&self) -> Option<&str> {
        match &self.end {
            SyncEnd::Complete(token) | SyncEnd::Truncated(token) => Some(token),
            SyncEnd::Missing => None,
        }
    }

    /// Whether a failed report means the token is no longer good.
    ///
    /// That is a 403, 409 or 412 whose `DAV:error` body names `valid-sync-token`. The next
    /// report must then start from nothing. A 507 is not this: a cut-short report is a 207
    /// with a 507 response inside it ([`SyncEnd::Truncated`]).
    #[must_use]
    pub fn token_expired(http_status: u16, body: &str) -> bool {
        matches!(http_status, 403 | 409 | 412)
            && body
                .parse::<DavError>()
                .is_ok_and(|error| error.contains(&Violation::ValidSyncToken))
    }
}

impl From<&Multistatus> for SyncReport {
    /// Reads the changes and the token out of a sync-collection reply.
    ///
    /// Any other non-2xx response is not a change and is skipped. An empty token counts as
    /// none.
    fn from(reply: &Multistatus) -> Self {
        let mut changes = Vec::new();
        let mut truncated = false;
        for response in reply {
            match response.status() {
                Some(404) => changes.push(SyncChange::Removed {
                    href: response.href().to_owned(),
                }),
                Some(507) => truncated = true,
                Some(code) if !(200..300).contains(&code) => {}
                _ => changes.push(SyncChange::Changed {
                    href: response.href().to_owned(),
                    etag: response
                        .value(&PropName::GETETAG)
                        .filter(|etag| !etag.is_empty())
                        .map(ETag::from),
                }),
            }
        }
        let end = match reply.sync_token().filter(|token| !token.is_empty()) {
            None => SyncEnd::Missing,
            Some(token) if truncated => SyncEnd::Truncated(token.to_owned()),
            Some(token) => SyncEnd::Complete(token.to_owned()),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(xml: &str) -> SyncReport {
        xml.parse().unwrap()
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
        assert_eq!(r.token(), Some("tok-2"));
    }

    #[test]
    fn a_507_response_is_a_truncation_that_keeps_its_token() {
        let cut = reply(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/b/</d:href>
              <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response>
              <d:sync-token>tok-3</d:sync-token></d:multistatus>"#,
        );
        assert_eq!(cut.end, SyncEnd::Truncated("tok-3".into()));
        assert!(cut.changes.is_empty());
    }

    #[test]
    fn no_token_or_an_empty_one_is_missing() {
        assert_eq!(
            reply(r#"<d:multistatus xmlns:d="DAV:"/>"#).end,
            SyncEnd::Missing
        );
        let empty =
            reply(r#"<d:multistatus xmlns:d="DAV:"><d:sync-token></d:sync-token></d:multistatus>"#);
        assert_eq!(empty.token(), None);
        // A truncation with no token cannot be continued either.
        let cut = reply(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/b/</d:href>
              <d:status>HTTP/1.1 507 Insufficient Storage</d:status></d:response></d:multistatus>"#,
        );
        assert_eq!(cut.end, SyncEnd::Missing);
    }

    #[test]
    fn a_failed_status_is_not_a_change() {
        let r = reply(
            r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/b/x</d:href>
              <d:status>HTTP/1.1 403 Forbidden</d:status></d:response>
              <d:sync-token>t</d:sync-token></d:multistatus>"#,
        );
        assert!(r.changes.is_empty());
        assert_eq!(r.end, SyncEnd::Complete("t".into()));
    }

    #[test]
    fn expired_token_answers() {
        const ERR: &str = r#"<d:error xmlns:d="DAV:"><d:valid-sync-token/></d:error>"#;
        const CASES: &[(u16, &str, bool)] = &[
            (403, ERR, true),
            (409, ERR, true),
            (412, ERR, true),
            (507, "", false),
            (507, ERR, false),
            (403, "<d:error/>", false),
            (207, ERR, false),
            (401, ERR, false),
        ];
        for (code, body, want) in CASES {
            assert_eq!(
                SyncReport::token_expired(*code, body),
                *want,
                "{code} {body}"
            );
        }
    }
}
