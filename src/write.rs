use crate::ETag;

/// How a write went, judged by the status of the reply.
///
/// A `PUT` that was refused because of its `If-Match` or `If-None-Match` is
/// [`PreconditionFailed`](WriteStatus::PreconditionFailed): someone else changed the resource
/// first, and nothing was overwritten.
///
/// A status means something different after a `DELETE` than after a `PUT`, `MKCOL` or
/// `MKCALENDAR`, so there are two ways in: [`for_put`](WriteStatus::for_put) and
/// [`for_delete`](WriteStatus::for_delete).
///
/// ```
/// use dav_proto::WriteStatus;
///
/// assert_eq!(WriteStatus::for_put(201), WriteStatus::Created);
/// assert_eq!(WriteStatus::for_put(412), WriteStatus::PreconditionFailed);
/// assert_eq!(WriteStatus::for_delete(204), WriteStatus::Deleted);
/// assert!(WriteStatus::for_put(204).is_success());
/// assert!(!WriteStatus::for_put(403).is_retryable());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum WriteStatus {
    /// 201: the resource or collection is new.
    Created,
    /// 200 or 204 after a `PUT`: the resource was replaced.
    Updated,
    /// 200 or 204 after a `DELETE`: the resource is gone.
    Deleted,
    /// 412: the `If-Match` or `If-None-Match` condition did not hold. After `If-Match` the
    /// resource changed since you read it: read it again, merge, and send again. After
    /// `If-None-Match` something is already there.
    PreconditionFailed,
    /// 404: the resource, or the collection it goes in, is not there.
    NotFound,
    /// 409: the request cannot be done in the state the server is in, such as a missing
    /// parent collection. The body may say why ([`ErrorBody`](crate::ErrorBody)).
    Conflict,
    /// 403: the server refuses, and will again. A read-only collection, or a body that breaks
    /// a precondition. The body may say which ([`ErrorBody`](crate::ErrorBody)).
    Forbidden,
    /// Any other status, 2xx included: 207 is a `DELETE` that failed for some members.
    Other(u16),
}

impl WriteStatus {
    /// The status of a `PUT`, `MKCOL` or `MKCALENDAR` answered with `status`.
    #[must_use]
    pub fn for_put(status: u16) -> Self {
        match status {
            201 => WriteStatus::Created,
            200 | 204 => WriteStatus::Updated,
            _ => WriteStatus::failure(status),
        }
    }

    /// The status of a `DELETE` answered with `status`.
    #[must_use]
    pub fn for_delete(status: u16) -> Self {
        match status {
            200 | 204 => WriteStatus::Deleted,
            _ => WriteStatus::failure(status),
        }
    }

    fn failure(status: u16) -> Self {
        match status {
            403 => WriteStatus::Forbidden,
            404 => WriteStatus::NotFound,
            409 => WriteStatus::Conflict,
            412 => WriteStatus::PreconditionFailed,
            other => WriteStatus::Other(other),
        }
    }

    /// Whether the write took effect.
    #[must_use]
    pub fn is_success(self) -> bool {
        matches!(
            self,
            WriteStatus::Created | WriteStatus::Updated | WriteStatus::Deleted
        )
    }

    /// Whether the write failed in a way that may pass later, so that trying again is worth
    /// it: a timeout (408), a rate limit (429), a server error, or a 412 (after reading the
    /// resource again and sending a merged version). A write that took effect is not
    /// retryable, and neither is one that will be refused again: a 403, 404, 409, or another
    /// client error.
    #[must_use]
    pub fn is_retryable(self) -> bool {
        match self {
            WriteStatus::PreconditionFailed => true,
            WriteStatus::Other(status) => {
                !(400..500).contains(&status) || matches!(status, 408 | 429)
            }
            WriteStatus::Created
            | WriteStatus::Updated
            | WriteStatus::Deleted
            | WriteStatus::NotFound
            | WriteStatus::Conflict
            | WriteStatus::Forbidden => false,
        }
    }
}

/// The reply to a `PUT`, `MKCOL` or `MKCALENDAR`: how it went, and the etag of the new
/// version.
///
/// ```
/// use dav_proto::{WriteResponse, WriteStatus};
///
/// let response = WriteResponse::from_parts(204, [("ETag", "\"e2\"")]);
/// assert_eq!(response.status, WriteStatus::Updated);
/// assert_eq!(response.etag.unwrap(), "\"e2\"");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct WriteResponse {
    /// How the write went.
    pub status: WriteStatus,
    /// The `ETag` header of the reply. A successful `PUT` that comes back without one may
    /// have changed what it stored (RFC 6352 section 6.3.2.3), so read the resource again
    /// instead of assuming the etag you had still holds.
    pub etag: Option<ETag>,
}

impl WriteResponse {
    /// Reads a reply from its HTTP status and its headers, as name and value pairs. Names
    /// match whatever their case. The status is read as [`WriteStatus::for_put`].
    pub fn from_parts<N, V>(status: u16, headers: impl IntoIterator<Item = (N, V)>) -> Self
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
        WriteResponse {
            status: WriteStatus::for_put(status),
            etag,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_become_write_statuses() {
        const CASES: &[(u16, WriteStatus)] = &[
            (201, WriteStatus::Created),
            (200, WriteStatus::Updated),
            (204, WriteStatus::Updated),
            (412, WriteStatus::PreconditionFailed),
            (404, WriteStatus::NotFound),
            (409, WriteStatus::Conflict),
            (403, WriteStatus::Forbidden),
            (405, WriteStatus::Other(405)),
            (207, WriteStatus::Other(207)),
            (500, WriteStatus::Other(500)),
        ];
        for (status, want) in CASES {
            assert_eq!(WriteStatus::for_put(*status), *want, "{status}");
        }
        assert_eq!(WriteStatus::for_delete(204), WriteStatus::Deleted);
        assert_eq!(WriteStatus::for_delete(200), WriteStatus::Deleted);
        assert_eq!(WriteStatus::for_delete(201), WriteStatus::Other(201));
        assert_eq!(
            WriteStatus::for_delete(412),
            WriteStatus::PreconditionFailed
        );
    }

    #[test]
    fn which_failures_are_worth_trying_again() {
        assert!(!WriteStatus::Forbidden.is_retryable());
        assert!(!WriteStatus::NotFound.is_retryable());
        assert!(!WriteStatus::Conflict.is_retryable());
        assert!(!WriteStatus::Other(415).is_retryable());
        assert!(WriteStatus::Other(408).is_retryable());
        assert!(WriteStatus::Other(429).is_retryable());
        assert!(WriteStatus::Other(503).is_retryable());
        assert!(WriteStatus::PreconditionFailed.is_retryable());
        assert!(!WriteStatus::Created.is_retryable());
        assert!(!WriteStatus::Deleted.is_retryable());
        assert!(WriteStatus::Created.is_success());
        assert!(WriteStatus::Deleted.is_success());
        assert!(!WriteStatus::PreconditionFailed.is_success());
    }

    #[test]
    fn the_new_etag_is_read_from_the_headers_whatever_their_case() {
        let response =
            WriteResponse::from_parts(204, [("Content-Length", "0"), ("eTaG", " \"e9\" ")]);
        assert_eq!(response.status, WriteStatus::Updated);
        assert_eq!(response.etag, Some(ETag::from("\"e9\"")));
        let owned = WriteResponse::from_parts(
            201,
            vec![(String::from("ETag"), String::from("W/\"weak\""))],
        );
        assert_eq!(owned.status, WriteStatus::Created);
        assert_eq!(owned.etag, Some(ETag::from("W/\"weak\"")));
        assert_eq!(WriteResponse::from_parts(204, [("Date", "now")]).etag, None);
        let empty = WriteResponse::from_parts(412, [("ETag", "")]);
        assert_eq!(empty.status, WriteStatus::PreconditionFailed);
        assert_eq!(empty.etag, None);
        let no_headers: [(&str, &str); 0] = [];
        assert_eq!(WriteResponse::from_parts(204, no_headers).etag, None);
    }
}
