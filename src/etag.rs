use std::fmt;

/// An entity tag, quotes and `W/` prefix included, as the server wrote it.
///
/// Servers use etags to say whether a resource has changed. Send one back in `If-Match` to
/// replace a resource only if nobody else changed it first. Tags have no order: they can be
/// compared for equality and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ETag(String);

impl ETag {
    /// Wraps `tag` as written, for example `"\"abc\""`.
    #[must_use]
    pub fn new(tag: impl Into<String>) -> Self {
        ETag(tag.into())
    }

    /// The tag as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the tag is weak (`W/"..."`). A weak tag never matches in `If-Match`.
    #[must_use]
    pub fn is_weak(&self) -> bool {
        self.0.starts_with("W/")
    }
}

impl fmt::Display for ETag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ETag {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for ETag {
    fn from(tag: String) -> Self {
        ETag(tag)
    }
}

impl From<&str> for ETag {
    fn from(tag: &str) -> Self {
        ETag(tag.to_owned())
    }
}

impl From<ETag> for String {
    fn from(tag: ETag) -> Self {
        tag.0
    }
}

impl PartialEq<str> for ETag {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for ETag {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_etag_reads_as_the_text_it_wraps() {
        let tag = ETag::from("\"e1\"");
        assert_eq!(tag, "\"e1\"");
        assert_eq!(tag.to_string(), "\"e1\"");
        assert_eq!(tag.as_ref(), "\"e1\"");
        assert!(!tag.is_weak());
        assert!(ETag::new("W/\"e1\"").is_weak());
        assert_eq!(String::from(tag), "\"e1\"");
    }
}
