//! Owned, `'static` ontology backed by a single compact string buffer and
//! flat sorted `u32`-indexed arenas (zero `unsafe`).

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use mztab_m::cv::{Term, TermLookup};

use super::{Ontology, dfs_descendant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    start: u32,
    len: u32,
}

impl Span {
    fn of(self, arena: &str) -> &str {
        let start = usize::try_from(self.start).unwrap_or(0);
        let len = usize::try_from(self.len).unwrap_or(0);
        start
            .checked_add(len)
            .and_then(|end| arena.get(start..end))
            .unwrap_or_default()
    }
}

fn push_span(buf: &mut String, s: &str) -> Span {
    let start = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    let len = u32::try_from(s.len()).unwrap_or(u32::MAX);
    buf.push_str(s);
    Span { start, len }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OwnedTermRec {
    name: Span,
    obsolete: bool,
    value_type: Option<Span>,
    syn_start: u32,
    syn_len: u32,
    par_start: u32,
    par_len: u32,
}

/// Owned (`'static`, `Send + Sync`) counterpart to [`Ontology<'a>`].
///
/// Extracted term IDs, names, value types, `EXACT` synonyms, parent IDs,
/// covered prefixes, and `data-version` live in one compact `Box<str>` buffer
/// indexed by `u32` spans, so callers can drop the original OBO text and reuse
/// the ontology across validations.
///
/// Because [`Term::synonyms`] requires a `&[&str]` slice, [`TermLookup::term`]
/// returns `synonyms: &[]` here; synonym matching goes through
/// [`TermLookup::has_synonym`].
#[derive(Clone, Debug, Default, Eq)]
pub struct OwnedOntology {
    arena: Box<str>,
    terms: Vec<(Span, OwnedTermRec)>,
    synonyms: Vec<Span>,
    parents: Vec<(Span, u32)>,
    covered: Vec<Span>,
    data_version: Option<Span>,
}

impl PartialEq for OwnedOntology {
    fn eq(&self, other: &Self) -> bool {
        self.data_version() == other.data_version()
            && self
                .covered
                .iter()
                .map(|s| s.of(&self.arena))
                .eq(other.covered.iter().map(|s| s.of(&other.arena)))
            && self.terms.len() == other.terms.len()
            && self
                .terms
                .iter()
                .zip(&other.terms)
                .all(|((aid, ar), (bid, br))| {
                    aid.of(&self.arena) == bid.of(&other.arena)
                        && ar.name.of(&self.arena) == br.name.of(&other.arena)
                        && ar.obsolete == br.obsolete
                        && ar.value_type.map(|s| s.of(&self.arena))
                            == br.value_type.map(|s| s.of(&other.arena))
                        && self
                            .synonyms_of(*ar)
                            .iter()
                            .map(|s| s.of(&self.arena))
                            .eq(other.synonyms_of(*br).iter().map(|s| s.of(&other.arena)))
                        && self
                            .parents_of(*ar)
                            .iter()
                            .map(|&(s, p)| (s.of(&self.arena), p))
                            .eq(other
                                .parents_of(*br)
                                .iter()
                                .map(|&(s, p)| (s.of(&other.arena), p)))
                })
    }
}

impl OwnedOntology {
    /// Parses an OBO 1.4 document into an owned ontology without keeping `text`.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        Ontology::parse(text).to_owned_ontology()
    }

    /// Converts a borrowed [`Ontology`] into an [`OwnedOntology`].
    #[must_use]
    pub fn from_borrowed(ont: &Ontology<'_>) -> Self {
        let mut buf = String::with_capacity(ont.terms.len().saturating_mul(32));
        let data_version = ont.data_version.map(|v| push_span(&mut buf, v));
        let mut covered = Vec::with_capacity(ont.covered.len());
        for &prefix in &ont.covered {
            covered.push(push_span(&mut buf, prefix));
        }
        let mut synonyms = Vec::with_capacity(ont.synonyms.len());
        let mut parents = Vec::with_capacity(ont.parents.len());
        let mut terms = Vec::with_capacity(ont.terms.len());
        for &(id, ref rec) in &ont.terms {
            let id_span = push_span(&mut buf, id);
            let name_span = push_span(&mut buf, rec.name);
            let value_type = rec.value_type.map(|vt| push_span(&mut buf, vt));
            let syn_start = u32::try_from(synonyms.len()).unwrap_or(u32::MAX);
            let s_start = usize::try_from(rec.syn_start).unwrap_or(0);
            let s_len = usize::try_from(rec.syn_len).unwrap_or(0);
            if let Some(slice) = s_start
                .checked_add(s_len)
                .and_then(|e| ont.synonyms.get(s_start..e))
            {
                for &syn in slice {
                    synonyms.push(push_span(&mut buf, syn));
                }
            }
            let par_start = u32::try_from(parents.len()).unwrap_or(u32::MAX);
            let p_start = usize::try_from(rec.par_start).unwrap_or(0);
            let p_len = usize::try_from(rec.par_len).unwrap_or(0);
            if let Some(slice) = p_start
                .checked_add(p_len)
                .and_then(|e| ont.parents.get(p_start..e))
            {
                for &(parent_id, parent_idx) in slice {
                    let parent_span = push_span(&mut buf, parent_id);
                    parents.push((parent_span, parent_idx));
                }
            }
            terms.push((
                id_span,
                OwnedTermRec {
                    name: name_span,
                    obsolete: rec.obsolete,
                    value_type,
                    syn_start,
                    syn_len: rec.syn_len,
                    par_start,
                    par_len: rec.par_len,
                },
            ));
        }
        Self {
            arena: buf.into_boxed_str(),
            terms,
            synonyms,
            parents,
            covered,
            data_version,
        }
    }

    /// Also covers `prefix`: answers for that vocabulary's terms from this ontology.
    #[must_use]
    pub fn cover(mut self, prefix: &str) -> Self {
        if self
            .covered
            .binary_search_by_key(&prefix, |&span| span.of(&self.arena))
            .is_err()
        {
            let mut buf = self.arena.into_string();
            let span = push_span(&mut buf, prefix);
            self.arena = buf.into_boxed_str();
            let at = self
                .covered
                .binary_search_by_key(&prefix, |&s| s.of(&self.arena))
                .unwrap_or_else(|i| i);
            self.covered.insert(at, span);
        }
        self
    }

    /// The number of terms.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.terms.len()
    }

    /// Whether the ontology has no terms.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// The header's `data-version`, if any.
    #[must_use]
    pub fn data_version(&self) -> Option<&str> {
        self.data_version.map(|span| span.of(&self.arena))
    }

    fn find(&self, accession: &str) -> Option<(usize, OwnedTermRec)> {
        let idx = self
            .terms
            .binary_search_by_key(&accession, |&(id, _)| id.of(&self.arena))
            .ok()?;
        let &(_, rec) = self.terms.get(idx)?;
        Some((idx, rec))
    }

    fn synonyms_of(&self, rec: OwnedTermRec) -> &[Span] {
        let start = usize::try_from(rec.syn_start).unwrap_or(0);
        let len = usize::try_from(rec.syn_len).unwrap_or(0);
        start
            .checked_add(len)
            .and_then(|end| self.synonyms.get(start..end))
            .unwrap_or_default()
    }

    fn parents_of(&self, rec: OwnedTermRec) -> &[(Span, u32)] {
        let start = usize::try_from(rec.par_start).unwrap_or(0);
        let len = usize::try_from(rec.par_len).unwrap_or(0);
        start
            .checked_add(len)
            .and_then(|end| self.parents.get(start..end))
            .unwrap_or_default()
    }
}

impl TermLookup for OwnedOntology {
    fn covers(&self, prefix: &str) -> bool {
        self.covered
            .binary_search_by_key(&prefix, |&span| span.of(&self.arena))
            .is_ok()
    }

    fn term(&self, accession: &str) -> Option<Term<'_>> {
        let (_, rec) = self.find(accession)?;
        Some(Term {
            name: rec.name.of(&self.arena),
            obsolete: rec.obsolete,
            value_type: rec.value_type.map(|span| span.of(&self.arena)),
            synonyms: &[],
        })
    }

    fn has_synonym(&self, accession: &str, name: &str) -> bool {
        let Some((_, rec)) = self.find(accession) else {
            return false;
        };
        self.synonyms_of(rec)
            .iter()
            .any(|span| name.eq_ignore_ascii_case(span.of(&self.arena)))
    }

    fn is_descendant(&self, accession: &str, ancestor: &str) -> bool {
        if accession == ancestor {
            return false;
        }
        let Some((start_idx, _)) = self.find(accession) else {
            return false;
        };
        dfs_descendant(start_idx, ancestor, |idx| {
            let parents = self
                .terms
                .get(idx)
                .map_or(&[][..], |&(_, rec)| self.parents_of(rec));
            parents.iter().map(|&(span, p)| (span.of(&self.arena), p))
        })
    }

    fn version(&self, prefix: &str) -> Option<&str> {
        self.data_version().filter(|_| self.covers(prefix))
    }
}
