//! Lenient OBO 1.4 stanza and tag parser.

use alloc::vec::Vec;

use mztab_m::cv::prefix;

use super::Ontology;

/// One `[Term]` stanza.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Entry<'a> {
    pub(super) name: &'a str,
    pub(super) obsolete: bool,
    /// The local name of the `xsd:` value type (`relationship:
    /// has_value_type`, or the older `xref: value-type:`).
    pub(super) value_type: Option<&'a str>,
    /// Exact synonyms (`synonym: "CID" EXACT []`).
    pub(super) synonyms: Vec<&'a str>,
    /// `is_a` and `relationship: part_of` targets.
    pub(super) parents: Vec<&'a str>,
}

pub(super) fn parse_ontology(text: &str) -> Ontology<'_> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut ontology = Ontology::default();
    let mut namespace: Option<&str> = None;
    let mut stanza: Option<(Option<&str>, Entry<'_>)> = None;
    let mut in_header = true;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            close(&mut ontology, namespace, stanza.take());
            in_header = false;
            if target(line) == "[Term]" {
                stanza = Some((None, Entry::default()));
            }
            continue;
        }
        let Some((tag, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if in_header {
            parse_header_tag(&mut ontology, &mut namespace, tag, value);
        } else if let Some((id, entry)) = stanza.as_mut() {
            parse_term_tag(id, entry, tag, value);
        }
    }
    close(&mut ontology, namespace, stanza);
    ontology
}

fn parse_header_tag<'a>(
    ontology: &mut Ontology<'a>,
    namespace: &mut Option<&'a str>,
    tag: &str,
    value: &'a str,
) {
    match tag {
        "data-version" => {
            if let Some(version) = non_empty_target(value) {
                ontology.data_version = Some(version);
            }
        }
        "ontology" => {
            if let Some(id) = non_empty_target(value) {
                // OBO Foundry ROBOT builds emit subpaths such as `stato/stato`.
                *namespace = Some(id.split_once('/').map_or(id, |(head, _)| head));
            }
        }
        _ => {}
    }
}

fn parse_term_tag<'a>(id: &mut Option<&'a str>, entry: &mut Entry<'a>, tag: &str, value: &'a str) {
    match tag {
        "id" => {
            if let Some(term_id) = non_empty_target(value) {
                *id = Some(term_id);
            }
        }
        "name" => entry.name = target(value),
        "synonym" => {
            if let Some(synonym) = exact_synonym(value) {
                entry.synonyms.push(synonym);
            }
        }
        "is_obsolete" => entry.obsolete = target(value) == "true",
        "xref" => {
            if let Some(kind) = value_type(value) {
                entry.value_type = Some(kind);
            }
        }
        "is_a" => {
            if let Some(parent) = non_empty_target(value) {
                entry.parents.push(parent);
            }
        }
        "relationship" => {
            if let Some(parent) = strip_rel(value, "part_of").filter(|s| !s.is_empty()) {
                entry.parents.push(parent);
            } else if let Some(kind) = strip_rel(value, "has_value_type")
                .and_then(|t| t.strip_prefix("xsd:"))
                .filter(|s| !s.is_empty())
            {
                // PSI-MS since 4.1: `relationship: has_value_type xsd:int`.
                entry.value_type = Some(kind);
            }
        }
        _ => {}
    }
}

fn close<'a>(
    ontology: &mut Ontology<'a>,
    namespace: Option<&'a str>,
    stanza: Option<(Option<&'a str>, Entry<'a>)>,
) {
    if let Some((Some(id), entry)) = stanza {
        let own = namespace.is_none_or(|ns| ns.eq_ignore_ascii_case(prefix(id)));
        if own {
            ontology.covered.insert(prefix(id));
        }
        ontology.terms.entry(id).or_insert(entry);
    }
}

/// The text of an exact synonym: `"CID" EXACT []` gives `CID`.
fn exact_synonym(value: &str) -> Option<&str> {
    let rest = value.strip_prefix('"')?;
    let mut escaped = false;
    let mut close = None;
    for (i, b) in rest.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            close = Some(i);
            break;
        }
    }
    let close = close?;
    let text = rest.get(..close)?;
    let scope = rest.get(close + 1..)?.trim_start();
    let after = scope.strip_prefix("EXACT")?;
    let boundary =
        after.is_empty() || after.starts_with(|c: char| c.is_ascii_whitespace() || c == '[');
    boundary.then_some(text)
}

/// The local name in `value-type:xsd\:int "…"` (`int`): the older PSI-MS
/// form, as an `xref`.
fn value_type(xref: &str) -> Option<&str> {
    let rest = xref.strip_prefix("value-type:")?;
    let rest = rest
        .strip_prefix("xsd\\:")
        .or_else(|| rest.strip_prefix("xsd:"))?;
    rest.split([' ', '"']).next().filter(|s| !s.is_empty())
}

fn strip_rel<'a>(value: &'a str, rel: &str) -> Option<&'a str> {
    let rest = value.strip_prefix(rel)?;
    rest.starts_with([' ', '\t']).then(|| target(rest))
}

fn non_empty_target(value: &str) -> Option<&str> {
    let s = target(value);
    (!s.is_empty()).then_some(s)
}

/// The value before the first unescaped `!` comment or `{` qualifier block.
fn target(value: &str) -> &str {
    let mut escaped = false;
    for (i, b) in value.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if b == b'\\' {
            escaped = true;
        } else if b == b'!' || b == b'{' {
            return value.get(..i).unwrap_or(value).trim();
        }
    }
    value.trim()
}
