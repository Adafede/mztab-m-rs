//! Lenient OBO 1.4 stanza and tag parser.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use mztab_m::cv::prefix;

use super::{EXTERNAL_PARENT, Ontology, TermRec};

/// Temporary stanza accumulator before flattening into arena pools.
#[derive(Default)]
struct Entry<'a> {
    name: &'a str,
    obsolete: bool,
    value_type: Option<&'a str>,
    typed: bool,
    synonyms: Vec<&'a str>,
    parents: Vec<&'a str>,
}

pub(super) fn parse_ontology(text: &str) -> Ontology<'_> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut data_version: Option<&str> = None;
    let mut namespace: Option<&str> = None;
    let mut covered: BTreeSet<&str> = BTreeSet::new();
    let mut raw_terms: BTreeMap<&str, Entry<'_>> = BTreeMap::new();
    let mut stanza: Option<(Option<&str>, Entry<'_>)> = None;
    let mut in_header = true;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            close(&mut raw_terms, &mut covered, namespace, stanza.take());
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
            parse_header_tag(&mut data_version, &mut namespace, tag, value);
        } else if let Some((id, entry)) = stanza.as_mut() {
            parse_term_tag(id, entry, tag, value);
        }
    }
    close(&mut raw_terms, &mut covered, namespace, stanza);
    finalize(raw_terms, covered, data_version)
}

fn finalize<'a>(
    raw_terms: BTreeMap<&'a str, Entry<'a>>,
    covered: BTreeSet<&'a str>,
    data_version: Option<&'a str>,
) -> Ontology<'a> {
    let ids: Vec<&'a str> = raw_terms.keys().copied().collect();
    let mut terms = Vec::with_capacity(raw_terms.len());
    let mut synonyms = Vec::new();
    let mut parents = Vec::new();
    for (id, entry) in raw_terms {
        let syn_start = u32::try_from(synonyms.len()).unwrap_or(u32::MAX);
        let syn_len = u32::try_from(entry.synonyms.len()).unwrap_or(u32::MAX);
        synonyms.extend(entry.synonyms);
        let par_start = u32::try_from(parents.len()).unwrap_or(u32::MAX);
        let par_len = u32::try_from(entry.parents.len()).unwrap_or(u32::MAX);
        for parent in entry.parents {
            let parent_idx = ids
                .binary_search(&parent)
                .ok()
                .and_then(|i| u32::try_from(i).ok())
                .unwrap_or(EXTERNAL_PARENT);
            parents.push((parent, parent_idx));
        }
        terms.push((
            id,
            TermRec {
                name: entry.name,
                obsolete: entry.obsolete,
                value_type: entry.value_type,
                syn_start,
                syn_len,
                par_start,
                par_len,
            },
        ));
    }
    Ontology {
        terms,
        synonyms,
        parents,
        covered,
        data_version,
    }
}

fn parse_header_tag<'a>(
    data_version: &mut Option<&'a str>,
    namespace: &mut Option<&'a str>,
    tag: &str,
    value: &'a str,
) {
    match tag {
        "data-version" => {
            if let Some(version) = non_empty_target(value) {
                *data_version = Some(version);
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
                declare_value_type(entry, kind);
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
                declare_value_type(entry, kind);
            }
        }
        _ => {}
    }
}

/// Records a value type of a term. Repeating the same type (for instance via
/// both legacy `xref` and `has_value_type`) keeps it; distinct types leave no
/// single type to check against.
fn declare_value_type<'a>(entry: &mut Entry<'a>, kind: &'a str) {
    if !entry.typed {
        entry.value_type = Some(kind);
        entry.typed = true;
    } else if entry.value_type != Some(kind) {
        entry.value_type = None;
    }
}

fn close<'a>(
    raw_terms: &mut BTreeMap<&'a str, Entry<'a>>,
    covered: &mut BTreeSet<&'a str>,
    namespace: Option<&'a str>,
    stanza: Option<(Option<&'a str>, Entry<'a>)>,
) {
    if let Some((Some(id), entry)) = stanza {
        let own = namespace.is_none_or(|ns| ns.eq_ignore_ascii_case(prefix(id)));
        if own {
            covered.insert(prefix(id));
        }
        raw_terms.entry(id).or_insert(entry);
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
    if text.is_empty() {
        return None;
    }
    let scope = rest.get(close + 1..)?.trim_start();
    let after = scope.strip_prefix("EXACT")?;
    let boundary =
        after.is_empty() || after.starts_with(|c: char| c.is_ascii_whitespace() || c == '[');
    boundary.then_some(text)
}

/// The local name in `value-type:xsd\:int "…"` (`int`): the older PSI-MS
/// form, as an `xref`.
fn value_type(xref: &str) -> Option<&str> {
    let rest = target(xref).strip_prefix("value-type:")?;
    let rest = rest
        .strip_prefix("xsd\\:")
        .or_else(|| rest.strip_prefix("xsd:"))?;
    rest.split([' ', '\t', '"'])
        .next()
        .filter(|s| !s.is_empty())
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
