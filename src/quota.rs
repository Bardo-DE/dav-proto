use crate::{Error, Multistatus, PropertyName};
use std::str::FromStr;

/// A collection's quota (RFC 4331).
///
/// Ask for [`PropertyName::QUOTA_USED_BYTES`] and [`PropertyName::QUOTA_AVAILABLE_BYTES`] with a
/// [`Propfind`](crate::Propfind), then read the reply. A field is `None` when the server did
/// not give it.
///
/// ```
/// use dav_proto::Quota;
///
/// let body = r#"<d:multistatus xmlns:d="DAV:"><d:response><d:href>/</d:href>
///   <d:propstat><d:prop>
///     <d:quota-used-bytes>5368709</d:quota-used-bytes>
///     <d:quota-available-bytes>10737418240</d:quota-available-bytes>
///   </d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
/// </d:response></d:multistatus>"#;
/// let quota: Quota = body.parse()?;
/// assert_eq!(quota.used, Some(5_368_709));
/// # Ok::<(), dav_proto::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub struct Quota {
    /// `quota-used-bytes`.
    pub used: Option<u64>,
    /// `quota-available-bytes`. `None` also for a server with no limit.
    pub available: Option<u64>,
}

impl From<&Multistatus> for Quota {
    /// Reads the quota the first response reports.
    fn from(reply: &Multistatus) -> Self {
        let number = |name: &PropertyName| reply.first_value(name).and_then(|v| v.parse().ok());
        Quota {
            used: number(&PropertyName::QUOTA_USED_BYTES),
            available: number(&PropertyName::QUOTA_AVAILABLE_BYTES),
        }
    }
}

impl FromStr for Quota {
    type Err = Error;

    fn from_str(body: &str) -> Result<Self, Error> {
        Ok(Quota::from(&body.parse::<Multistatus>()?))
    }
}

crate::xml::reads_bytes!(Quota);
