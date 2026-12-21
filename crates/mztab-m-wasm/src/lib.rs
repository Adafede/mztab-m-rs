//! The browser demo's functions: what the page in `www/` calls.
//!
//! Each takes raw bytes and returns text, so the page needs no glue beyond
//! `wasm-bindgen`'s. Natively they are plain functions, tested as such.

use mztab_m_api::{Format, Settings};
use wasm_bindgen::prelude::wasm_bindgen;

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
    let format = Format::sniff(name.as_deref().unwrap_or_default(), input);
    mztab_m_api::validate_json(input, format, &obo, &Settings::default())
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
    let from = Format::sniff(name.as_deref().unwrap_or_default(), input);
    to.parse::<Format>()
        .and_then(|to| mztab_m_api::convert(input, from, to, lossy))
        .map_err(|e| e.to_string())
}

/// Pre-parsed OBO 1.4 vocabularies reusable across multiple `validate` calls.
#[wasm_bindgen]
#[derive(Debug)]
pub struct Vocabularies(mztab_m_api::Vocabularies);

#[wasm_bindgen]
impl Vocabularies {
    /// Parses OBO 1.4 vocabulary texts once for repeated validation.
    #[wasm_bindgen(constructor)]
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen passes JS string arrays by value"
    )]
    pub fn new(obos: Vec<String>) -> Self {
        let refs: Vec<&str> = obos.iter().map(String::as_str).collect();
        Self(mztab_m_api::Vocabularies::parse(&refs))
    }

    /// Number of vocabularies held.
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "`#[wasm_bindgen]` rejects `const fn`"
    )]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no vocabularies are held.
    #[must_use]
    #[expect(
        clippy::missing_const_for_fn,
        reason = "`#[wasm_bindgen]` rejects `const fn`"
    )]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Total number of unique terms across all held vocabularies.
    #[must_use]
    pub fn term_count(&self) -> usize {
        self.0.term_count()
    }

    /// Validates `input` against these pre-parsed vocabularies, returning JSON findings.
    #[must_use]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "wasm-bindgen passes Option<String> by value"
    )]
    pub fn validate(&self, input: &[u8], name: Option<String>) -> String {
        let format = Format::sniff(name.as_deref().unwrap_or_default(), input);
        mztab_m_api::validate_json_with(input, format, &self.0, &Settings::default())
    }
}
