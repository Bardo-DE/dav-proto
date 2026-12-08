//! The crate's integration tests: one executable, one module per topic.

mod api;
#[cfg(feature = "discovery")]
mod discovery;
mod fixtures;
mod rfc;
mod send_sync;
mod writes;

/// The text of a file in `tests/fixtures`.
fn fixture_text(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A file in `tests/fixtures`, read as a multistatus.
fn fixture(name: &str) -> dav_proto::Multistatus {
    fixture_text(name)
        .parse()
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}
