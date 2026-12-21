//! High-level read, validate, convert, and vocabulary operations.

use alloc::string::String;
use alloc::vec::Vec;

use mztab_m::cv::{NoTerms, Term, TermLookup};
use mztab_m::validate;
use mztab_m::{Findings, IntoOwned as _, MzTab, Parsed, Stripped, json};
use mztab_m_obo::{Ontology, OwnedOntology};

use super::report::{facts, records};
use super::{Error, Fact, Format, Layer, Record, Settings, findings_json};

/// Pre-parsed OBO 1.4 vocabularies reusable across validations without reparsing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vocabularies(Vec<OwnedOntology>);

impl Vocabularies {
    /// Parses each OBO 1.4 document into a compact owned ontology.
    #[must_use]
    pub fn parse(obo: &[&str]) -> Self {
        Self(obo.iter().map(|text| OwnedOntology::parse(text)).collect())
    }

    /// An empty vocabulary set.
    #[must_use]
    pub const fn empty() -> Self {
        Self(Vec::new())
    }

    /// Number of OBO documents held.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether no OBO documents are held.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Total number of terms across all held vocabularies.
    #[must_use]
    pub fn term_count(&self) -> usize {
        self.0.iter().map(OwnedOntology::len).sum()
    }
}

impl TermLookup for Vocabularies {
    fn covers(&self, prefix: &str) -> bool {
        self.0.as_slice().covers(prefix)
    }

    fn term(&self, accession: &str) -> Option<Term<'_>> {
        self.0.as_slice().term(accession)
    }

    fn is_descendant(&self, accession: &str, ancestor: &str) -> bool {
        self.0.as_slice().is_descendant(accession, ancestor)
    }

    fn has_synonym(&self, accession: &str, name: &str) -> bool {
        self.0.as_slice().has_synonym(accession, name)
    }

    fn version(&self, prefix: &str) -> Option<&str> {
        self.0.as_slice().version(prefix)
    }
}

/// Reads a document. Never fails: problems are findings.
#[must_use]
pub fn read(bytes: &[u8], format: Format) -> Parsed<'static> {
    match format {
        Format::Tsv => mztab_m::parse_bytes(bytes).into_owned(),
        Format::Json => json::parse_bytes(bytes).into_owned(),
    }
}

/// Reads a document, borrowing TSV text and unescaped JSON text from `bytes`
/// where possible. Never fails: problems are findings.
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

/// Like [`validate()`], reusing pre-parsed [`Vocabularies`].
#[must_use]
pub fn validate_with(parsed: &Parsed<'_>, settings: &Settings, vocab: &Vocabularies) -> Findings {
    if settings.layer >= Layer::Semantic {
        validate::parsed(parsed, settings.layer, &settings.config, vocab)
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

/// Like [`validate_json`], reusing pre-parsed [`Vocabularies`].
#[must_use]
pub fn validate_json_with(
    bytes: &[u8],
    format: Format,
    vocab: &Vocabularies,
    settings: &Settings,
) -> String {
    let parsed = read_borrowed(bytes, format);
    findings_json(&validate_with(&parsed, settings, vocab))
}

/// The canonical text of a model in `format`. With `lossy`, what the
/// specification does not define is dropped first (and counted), so that
/// JSON can carry the rest.
///
/// # Errors
///
/// [`Error::Write`] if the model cannot be written in that format.
pub fn write(mztab: &MzTab<'_>, format: Format, lossy: bool) -> Result<(String, Stripped), Error> {
    if lossy {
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

/// Like [`check`], reusing pre-parsed [`Vocabularies`].
#[must_use]
pub fn check_with(
    bytes: &[u8],
    format: Format,
    vocab: &Vocabularies,
    settings: &Settings,
) -> Vec<Record> {
    let parsed = read_borrowed(bytes, format);
    records(&validate_with(&parsed, settings, vocab))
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

/// The canonical text of `bytes` in their own format `format`.
///
/// # Errors
///
/// [`Error::Write`] if the document cannot be written in `format`.
pub fn canonical(bytes: &[u8], format: Format) -> Result<String, Error> {
    convert(bytes, format, format, false)
}

/// Reads `bytes` and returns what `inspect` reports about them (see
/// [`facts`]).
#[must_use]
pub fn inspect(bytes: &[u8], format: Format) -> Vec<(&'static str, Fact)> {
    facts(&read_borrowed(bytes, format))
}

/// Parses an OBO 1.4 text and returns the number of unique terms it defines.
#[must_use]
pub fn vocabulary_size(text: &str) -> usize {
    Ontology::parse(text).len()
}
