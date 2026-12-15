//! The browser demo's functions: what the page in `www/` calls.
//!
//! Each takes raw bytes and returns text, so the page needs no glue beyond
//! `wasm-bindgen`'s. Natively they are plain functions, tested as such.

use mztab_m_api::{Format, Settings};
use wasm_bindgen::prelude::wasm_bindgen;

/// JSON if `name` ends in `.json` or the bytes start with `{` (after a
/// UTF-8 BOM and white space), TSV otherwise.
fn format(name: Option<&str>, input: &[u8]) -> Format {
    Format::sniff(name.unwrap_or_default(), input)
}

/// Validates an mzTab-M document and returns findings as a JSON array.
///
/// Sniffs TSV vs JSON from optional `name` and content, and checks terms
/// against the OBO vocabularies in `obos` (one file text per entry); see
/// `mztab_m_api::validate_json` / `findings_json` for the JSON shape.
#[wasm_bindgen]
#[must_use]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen passes JS string arrays and options by value"
)]
pub fn validate(input: &[u8], obos: Vec<String>, name: Option<String>) -> String {
    let obo: Vec<&str> = obos.iter().map(String::as_str).collect();
    mztab_m_api::validate_json(
        input,
        format(name.as_deref(), input),
        &obo,
        &Settings::default(),
    )
}

/// Converts a document to `"json"` or `"tsv"`.
///
/// # Errors
///
/// Why the document cannot be written in that format.
#[wasm_bindgen]
#[expect(
    clippy::needless_pass_by_value,
    reason = "wasm-bindgen passes Option<String> by value"
)]
pub fn convert(
    input: &[u8],
    to: &str,
    name: Option<String>,
    lossy: bool,
) -> Result<String, String> {
    to.parse::<Format>()
        .and_then(|to| mztab_m_api::convert(input, format(name.as_deref(), input), to, lossy))
        .map_err(|e| e.to_string())
}
