//! High-level read, validate, convert, and vocabulary operations.

use alloc::string::String;
use alloc::vec::Vec;

use mztab_m::cv::NoTerms;
use mztab_m::{Column, ExtraLine, LineContent, Table, validate};
use mztab_m::{Findings, IntoOwned as _, MzTab, Parsed, Stripped, json};
use mztab_m_obo::Ontology;

use super::report::records;
use super::{Error, Format, Layer, Record, Settings, findings_json};

/// Reads a document. Never fails: problems are findings.
#[must_use]
pub fn read(bytes: &[u8], format: Format) -> Parsed<'static> {
    match format {
        Format::Tsv => mztab_m::parse_bytes(bytes).into_owned(),
        Format::Json => json::parse_bytes(bytes),
    }
}

/// Reads a document, borrowing TSV text from `bytes` where possible. Never
/// fails: problems are findings.
#[must_use]
pub fn read_borrowed(bytes: &[u8], format: Format) -> Parsed<'_> {
    match format {
        Format::Tsv => mztab_m::parse_bytes(bytes),
        Format::Json => json::parse_bytes(bytes),
    }
}

/// The reader's findings and those of each layer up to the settings'
/// layer, with the settings' severities and raw OBO 1.4 vocabulary texts.
/// A value that failed to type is reported once, by the reader.
#[must_use]
pub fn validate(parsed: &Parsed<'_>, settings: &Settings, obo: &[&str]) -> Findings {
    if settings.layer >= Layer::Semantic {
        let vocabularies: Vec<Ontology<'_>> = obo.iter().map(|t| Ontology::parse(t)).collect();
        let terms = vocabularies.as_slice();
        validate::parsed(parsed, settings.layer, &settings.config, &terms)
    } else {
        validate::parsed(parsed, settings.layer, &settings.config, &NoTerms)
    }
}

/// Reads and validates `bytes`, formatting findings as a JSON array.
#[must_use]
pub fn validate_json(bytes: &[u8], format: Format, obo: &[&str], settings: &Settings) -> String {
    let parsed = read_borrowed(bytes, format);
    findings_json(&validate(&parsed, settings, obo))
}

fn table_has_unknown<S, R>(table: &Table<'_, S, R>, row_has_unknown: impl Fn(&R) -> bool) -> bool {
    table
        .header
        .columns
        .iter()
        .any(|c| matches!(c, Column::Unknown(_)))
        || table.rows.iter().any(row_has_unknown)
}

fn has_unknown(mztab: &MzTab<'_>) -> bool {
    !mztab.metadata.unknown.is_empty()
        || mztab
            .layout
            .lines
            .iter()
            .any(|l| matches!(l.content, LineContent::Extra(ExtraLine::Unrecognized(_))))
        || mztab
            .sml
            .as_ref()
            .is_some_and(|t| table_has_unknown(t, |r| !r.unknown.is_empty() || !r.extra.is_empty()))
        || mztab
            .smf
            .as_ref()
            .is_some_and(|t| table_has_unknown(t, |r| !r.unknown.is_empty() || !r.extra.is_empty()))
        || mztab
            .sme
            .as_ref()
            .is_some_and(|t| table_has_unknown(t, |r| !r.unknown.is_empty() || !r.extra.is_empty()))
}

/// The canonical text of a model in `format`. With `lossy`, what the
/// specification does not define is dropped first (and counted), so that
/// JSON can carry the rest.
///
/// # Errors
///
/// [`Error::Write`] if the model cannot be written in that format.
pub fn write(mztab: &MzTab<'_>, format: Format, lossy: bool) -> Result<(String, Stripped), Error> {
    if lossy && has_unknown(mztab) {
        let mut model = mztab.clone();
        let stripped = model.strip_unknown();
        write_canonical(&model, format).map(|t| (t, stripped))
    } else {
        write_canonical(mztab, format).map(|t| (t, Stripped::default()))
    }
}

fn write_canonical(mztab: &MzTab<'_>, format: Format) -> Result<String, Error> {
    let text = match format {
        // Comments are layout: canonical TSV keeps COM lines, JSON encodes them (D-075).
        Format::Tsv => mztab_m::to_canonical_string(mztab, true),
        Format::Json => json::to_string(mztab),
    };
    text.map_err(Error::Write)
}

/// Reads `bytes`, validates with `settings` and the OBO vocabularies in
/// `obo`, and returns the records: the one call a binding needs.
#[must_use]
pub fn check(bytes: &[u8], format: Format, obo: &[&str], settings: &Settings) -> Vec<Record> {
    let parsed = read_borrowed(bytes, format);
    records(&validate(&parsed, settings, obo))
}

/// Converts `bytes` (in `from`) to the canonical text in `to`; with
/// `lossy`, drops what the specification does not define first.
///
/// # Errors
///
/// [`Error::Write`] if the document cannot be written in `to`.
pub fn convert(bytes: &[u8], from: Format, to: Format, lossy: bool) -> Result<String, Error> {
    let mut parsed = read_borrowed(bytes, from);
    if lossy {
        parsed.mztab.strip_unknown();
    }
    write_canonical(&parsed.mztab, to)
}

/// Parses an OBO 1.4 text and returns the number of unique terms it defines.
#[must_use]
pub fn vocabulary_size(text: &str) -> usize {
    Ontology::parse(text).len()
}
