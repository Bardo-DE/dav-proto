//! Small XML helpers: building request bodies and reading reply bodies.

use crate::{Error, PropertyName, error::XmlError, ns};
use roxmltree::{Document, ParsingOptions};

pub(crate) const HEAD: &str = r#"<?xml version="1.0" encoding="utf-8"?>"#;
pub(crate) const XML_TYPE: &str = "application/xml; charset=utf-8";

/// The deepest element nesting a reply may have. Real replies nest about six deep.
pub(crate) const MAX_DEPTH: usize = 64;

/// Reads `bytes` as UTF-8 text.
pub(crate) fn utf8(bytes: &[u8]) -> Result<&str, Error> {
    std::str::from_utf8(bytes).map_err(|e| Error::Xml(XmlError::new(format!("not UTF-8: {e}"))))
}

/// Parses a reply body. A document type declaration is refused, so no entity is ever
/// expanded, and so is nesting deeper than [`MAX_DEPTH`].
pub(crate) fn parse(xml: &str) -> Result<Document<'_>, Error> {
    let options = ParsingOptions {
        allow_dtd: false,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(xml, options)
        .map_err(|e| Error::Xml(XmlError::new(e.to_string())))?;
    // Each element's ancestors are counted only up to the cap, so the check is linear.
    let too_deep = doc
        .descendants()
        .filter(roxmltree::Node::is_element)
        .any(|n| {
            n.ancestors()
                .filter(roxmltree::Node::is_element)
                .take(MAX_DEPTH + 1)
                .count()
                > MAX_DEPTH
        });
    if too_deep {
        return Err(Error::Xml(XmlError::new(format!(
            "elements nest more than {MAX_DEPTH} deep"
        ))));
    }
    Ok(doc)
}

/// Adds `from_bytes` and `TryFrom<&[u8]>` and `TryFrom<&str>` to a type that is `FromStr<Err =
/// Error>`.
macro_rules! reads_bytes {
    ($ty:ty) => {
        impl $ty {
            /// Reads a reply from the bytes an HTTP client hands over, which must be UTF-8.
            /// Otherwise the same as parsing text with `str::parse`.
            ///
            /// # Errors
            ///
            /// Fails when the bytes are not UTF-8 or not a reply of this kind.
            pub fn from_bytes(bytes: &[u8]) -> Result<Self, $crate::Error> {
                $crate::xml::utf8(bytes)?.parse()
            }
        }

        impl TryFrom<&[u8]> for $ty {
            type Error = $crate::Error;

            fn try_from(bytes: &[u8]) -> Result<Self, $crate::Error> {
                <$ty>::from_bytes(bytes)
            }
        }

        impl TryFrom<&str> for $ty {
            type Error = $crate::Error;

            fn try_from(text: &str) -> Result<Self, $crate::Error> {
                text.parse()
            }
        }
    };
}
pub(crate) use reads_bytes;

/// Escapes text for use in element content or an attribute value.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c => out.push(c),
        }
    }
    out
}

/// The empty elements of a `prop` that asks for `props`. `DAV:` names use the root's `d`
/// prefix; any other namespace is declared on the element itself.
pub(crate) fn asked(props: &[PropertyName]) -> String {
    props
        .iter()
        .map(|name| {
            let local = escape(name.local());
            match name.namespace() {
                "" => format!("<{local}/>"),
                ns::DAV => format!("<d:{local}/>"),
                other => format!(r#"<p:{local} xmlns:p="{}"/>"#, escape(other)),
            }
        })
        .collect()
}

/// Adds `name` to `list` unless it is there already.
pub(crate) fn push_unique(list: &mut Vec<PropertyName>, name: PropertyName) {
    if !list.contains(&name) {
        list.push(name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_type_declaration_is_refused() {
        let xml =
            r#"<!DOCTYPE x [<!ENTITY a "aaaa">]><d:multistatus xmlns:d="DAV:">&a;</d:multistatus>"#;
        assert!(matches!(parse(xml), Err(Error::Xml(_))));
    }

    #[test]
    fn nesting_is_capped() {
        let nest = |depth: usize| format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
        assert!(parse(&nest(MAX_DEPTH)).is_ok());
        let error = parse(&nest(MAX_DEPTH + 1)).unwrap_err();
        assert!(matches!(error, Error::Xml(_)));
        // The cap is on depth, not on width.
        let wide = format!("<a>{}</a>", "<b/>".repeat(10 * MAX_DEPTH));
        assert!(parse(&wide).is_ok());
    }

    #[test]
    fn bytes_must_be_utf8() {
        assert!(matches!(utf8(&[0xff, 0xfe]), Err(Error::Xml(_))));
        assert_eq!(utf8(b"ok"), Ok("ok"));
    }
}
