//! Small XML helpers for the request builders.

use crate::{PropName, ns};

pub(crate) const HEAD: &str = r#"<?xml version="1.0" encoding="utf-8"?>"#;
pub(crate) const XML_TYPE: &str = "application/xml; charset=utf-8";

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
pub(crate) fn asked(props: &[PropName]) -> String {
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
pub(crate) fn push_unique(list: &mut Vec<PropName>, name: PropName) {
    if !list.contains(&name) {
        list.push(name);
    }
}
