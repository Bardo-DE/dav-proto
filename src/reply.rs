use crate::ETag;

/// How a write went, judged by the status of the reply.
///
/// A `PUT` that was refused because of its `If-Match` or `If-None-Match` is
/// [`PreconditionFailed`](Outcome::PreconditionFailed): someone else changed the resource
/// first, and nothing was overwritten.
///
/// ```
/// use dav_proto::Outcome;
///
/// assert_eq!(Outcome::from(201), Outcome::Created);
/// assert_eq!(Outcome::from(412), Outcome::PreconditionFailed);
/// assert_eq!(Outcome::from_delete(204), Outcome::Deleted);
/// assert!(Outcome::from(204).is_success());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Outcome {
    /// 201: the resource or collection is new.
    Created,
    /// 200 or 204: the resource was replaced.
    Updated,
    /// 200 or 204 for a `DELETE`: the resource is gone.
    Deleted,
    /// 412: the `If-Match` or `If-None-Match` condition did not hold. After `If-Match` the
    /// resource changed since you read it: read it again, merge, and send again. After
    /// `If-None-Match` something is already there.
    PreconditionFailed,
    /// 404: the resource, or the collection it goes in, is not there.
    NotFound,
    /// 409: the request cannot be done in the state the server is in, such as a missing
    /// parent collection. The body may say why ([`DavError`](crate::DavError)).
    Conflict,
    /// 403: the server refuses, and will again. A read-only collection, or a body that breaks
    /// a precondition. The body may say which ([`DavError`](crate::DavError)).
    Forbidden,
    /// Any other status, 2xx included: 207 is a `DELETE` that failed for some members.
    Other(u16),
}

impl Outcome {
    /// The outcome of a `DELETE` answered with `status`.
    #[must_use]
    pub fn from_delete(status: u16) -> Self {
        match status {
            200 | 204 => Outcome::Deleted,
            _ => Outcome::failure(status),
        }
    }

    fn failure(status: u16) -> Self {
        match status {
            403 => Outcome::Forbidden,
            404 => Outcome::NotFound,
            409 => Outcome::Conflict,
            412 => Outcome::PreconditionFailed,
            other => Outcome::Other(other),
        }
    }

    /// Whether the write took effect.
    #[must_use]
    pub fn is_success(self) -> bool {
        matches!(self, Outcome::Created | Outcome::Updated | Outcome::Deleted)
    }

    /// Whether the same request will be refused again, so that retrying is no use.
    ///
    /// That is a client error other than a timeout (408) or a rate limit (429). A 412 is not
    /// one: reading the resource again and sending a merged version can succeed.
    #[must_use]
    pub fn is_permanent_failure(self) -> bool {
        match self {
            Outcome::NotFound | Outcome::Conflict | Outcome::Forbidden => true,
            Outcome::Other(status) => (400..500).contains(&status) && !matches!(status, 408 | 429),
            Outcome::Created
            | Outcome::Updated
            | Outcome::Deleted
            | Outcome::PreconditionFailed => false,
        }
    }
}

impl From<u16> for Outcome {
    /// The outcome of a `PUT`, `MKCOL` or `MKCALENDAR` answered with `status`.
    fn from(status: u16) -> Self {
        match status {
            201 => Outcome::Created,
            200 | 204 => Outcome::Updated,
            _ => Outcome::failure(status),
        }
    }
}

/// The reply to a write: how it went, and the etag of the new version.
///
/// ```
/// use dav_proto::{Outcome, Written};
///
/// let written = Written::new(204, [("ETag", "\"e2\"")]);
/// assert_eq!(written.outcome, Outcome::Updated);
/// assert_eq!(written.etag.unwrap(), "\"e2\"");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// How the write went.
    pub outcome: Outcome,
    /// The `ETag` header of the reply. A successful `PUT` that comes back without one may
    /// have changed what it stored (RFC 6352 section 6.3.2.3), so read the resource again
    /// instead of assuming the etag you had still holds.
    pub etag: Option<ETag>,
}

impl Written {
    /// Reads a reply from its status and its headers, as name and value pairs. Names match
    /// whatever their case.
    pub fn new<N, V>(status: u16, headers: impl IntoIterator<Item = (N, V)>) -> Self
    where
        N: AsRef<str>,
        V: AsRef<str>,
    {
        let etag = headers
            .into_iter()
            .find(|(name, _)| name.as_ref().eq_ignore_ascii_case("etag"))
            .map(|(_, value)| value.as_ref().trim().to_owned())
            .filter(|etag| !etag.is_empty())
            .map(ETag::from);
        Written {
            outcome: Outcome::from(status),
            etag,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_become_outcomes() {
        const CASES: &[(u16, Outcome)] = &[
            (201, Outcome::Created),
            (200, Outcome::Updated),
            (204, Outcome::Updated),
            (412, Outcome::PreconditionFailed),
            (404, Outcome::NotFound),
            (409, Outcome::Conflict),
            (403, Outcome::Forbidden),
            (405, Outcome::Other(405)),
            (207, Outcome::Other(207)),
            (500, Outcome::Other(500)),
        ];
        for (status, want) in CASES {
            assert_eq!(Outcome::from(*status), *want, "{status}");
        }
        assert_eq!(Outcome::from_delete(204), Outcome::Deleted);
        assert_eq!(Outcome::from_delete(200), Outcome::Deleted);
        assert_eq!(Outcome::from_delete(201), Outcome::Other(201));
        assert_eq!(Outcome::from_delete(412), Outcome::PreconditionFailed);
    }

    #[test]
    fn which_refusals_are_permanent() {
        assert!(Outcome::Forbidden.is_permanent_failure());
        assert!(Outcome::NotFound.is_permanent_failure());
        assert!(Outcome::Conflict.is_permanent_failure());
        assert!(Outcome::Other(415).is_permanent_failure());
        assert!(!Outcome::Other(408).is_permanent_failure());
        assert!(!Outcome::Other(429).is_permanent_failure());
        assert!(!Outcome::Other(503).is_permanent_failure());
        assert!(!Outcome::PreconditionFailed.is_permanent_failure());
        assert!(!Outcome::Created.is_permanent_failure());
        assert!(Outcome::Created.is_success());
        assert!(Outcome::Deleted.is_success());
        assert!(!Outcome::PreconditionFailed.is_success());
    }

    #[test]
    fn the_new_etag_is_read_from_the_headers_whatever_their_case() {
        let written = Written::new(204, [("Content-Length", "0"), ("eTaG", " \"e9\" ")]);
        assert_eq!(written.outcome, Outcome::Updated);
        assert_eq!(written.etag, Some(ETag::from("\"e9\"")));
        let owned = Written::new(
            201,
            vec![(String::from("ETag"), String::from("W/\"weak\""))],
        );
        assert_eq!(owned.outcome, Outcome::Created);
        assert_eq!(owned.etag, Some(ETag::from("W/\"weak\"")));
        assert_eq!(Written::new(204, [("Date", "now")]).etag, None);
        let empty = Written::new(412, [("ETag", "")]);
        assert_eq!(empty.outcome, Outcome::PreconditionFailed);
        assert_eq!(empty.etag, None);
        let no_headers: [(&str, &str); 0] = [];
        assert_eq!(Written::new(204, no_headers).etag, None);
    }
}
