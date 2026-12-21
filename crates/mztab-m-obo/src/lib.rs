#![doc = include_str!("../README.md")]
#![no_std]

extern crate alloc;

mod owned;
mod parse;

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use mztab_m::cv::{Term, TermLookup};
pub use owned::OwnedOntology;

pub(crate) const EXTERNAL_PARENT: u32 = u32::MAX;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TermRec<'a> {
    pub(crate) name: &'a str,
    pub(crate) obsolete: bool,
    pub(crate) value_type: Option<&'a str>,
    pub(crate) syn_start: u32,
    pub(crate) syn_len: u32,
    pub(crate) par_start: u32,
    pub(crate) par_len: u32,
}

/// The terms of one OBO 1.4 document, borrowed from its text.
///
/// Parsing is lenient and never fails: what it does not use (other
/// stanzas, other tags, comments, qualifiers) is skipped, a stanza without
/// an `id` is dropped, and a repeated `id` keeps its first stanza.
/// Ancestors are followed through `is_a` and `relationship: part_of`.
/// Borrowed slices (`name` and `synonyms`) keep any OBO backslash escapes
/// verbatim.
///
/// Terms, synonyms, and parent edges are stored in flat sorted arenas so
/// lookups use binary search, `is_descendant` traverses `u32` indices with
/// zero-allocation fast paths for self, missing, leaf, and 1-hop queries,
/// and `PartialEq` is independent of stanza order.
///
/// An ontology *covers* (answers for) its own namespace only: the prefix
/// its header's `ontology:` names (`ms` covers `MS`), or, without that
/// header, every prefix its terms use. Foreign terms that a file carries
/// are still indexed, while [`cover`](Self::cover) widens which prefixes
/// this lookup answers for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ontology<'a> {
    pub(crate) terms: Vec<(&'a str, TermRec<'a>)>,
    pub(crate) synonyms: Vec<&'a str>,
    pub(crate) parents: Vec<(&'a str, u32)>,
    pub(crate) covered: BTreeSet<&'a str>,
    pub(crate) data_version: Option<&'a str>,
}

impl<'a> Ontology<'a> {
    /// Parses an OBO 1.4 document.
    ///
    /// ```
    /// let obo = mztab_m_obo::Ontology::parse("[Term]\nid: UO:0000010\nname: second\n");
    /// assert_eq!(obo.len(), 1);
    /// assert_eq!(obo.data_version(), None);
    /// ```
    #[must_use]
    pub fn parse(text: &'a str) -> Self {
        parse::parse_ontology(text)
    }

    /// Converts this borrowed ontology into a `'static` [`OwnedOntology`].
    #[must_use]
    pub fn to_owned_ontology(&self) -> OwnedOntology {
        OwnedOntology::from_borrowed(self)
    }

    /// Also covers `prefix`: answers for that vocabulary's terms from this
    /// file (for a file that is the whole of more than one namespace).
    ///
    /// ```
    /// use mztab_m::cv::TermLookup;
    ///
    /// let obo = "ontology: ms\n\n[Term]\nid: MS:1\n\n[Term]\nid: PEFF:1\n";
    /// let ms = mztab_m_obo::Ontology::parse(obo);
    /// assert!(ms.covers("MS") && !ms.covers("PEFF"));
    /// assert!(ms.cover("PEFF").covers("PEFF"));
    /// ```
    #[must_use]
    pub fn cover(mut self, prefix: &'a str) -> Self {
        self.covered.insert(prefix);
        self
    }

    /// The number of terms.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.terms.len()
    }

    /// Whether the document has no terms.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// The header's `data-version`, if any.
    #[must_use]
    pub const fn data_version(&self) -> Option<&'a str> {
        self.data_version
    }

    fn find(&self, accession: &str) -> Option<(usize, &TermRec<'a>)> {
        let idx = self
            .terms
            .binary_search_by_key(&accession, |&(id, _)| id)
            .ok()?;
        let (_, rec) = self.terms.get(idx)?;
        Some((idx, rec))
    }

    fn parents_of(&self, rec: &TermRec<'a>) -> &[(&'a str, u32)] {
        let start = usize::try_from(rec.par_start).unwrap_or(0);
        let len = usize::try_from(rec.par_len).unwrap_or(0);
        self.parents.get(start..start + len).unwrap_or_default()
    }
}

pub(crate) fn dfs_descendant<'a, I>(
    start_idx: usize,
    ancestor: &str,
    parents_at: impl Fn(usize) -> I,
) -> bool
where
    I: Iterator<Item = (&'a str, u32)>,
{
    let mut has_any = false;
    let mut has_internal = false;
    for (parent_id, parent_idx) in parents_at(start_idx) {
        has_any = true;
        if parent_id == ancestor {
            return true;
        }
        if parent_idx != EXTERNAL_PARENT {
            has_internal = true;
        }
    }
    if !has_any || !has_internal {
        return false;
    }
    let mut seen = BTreeSet::new();
    seen.insert(u32::try_from(start_idx).unwrap_or(u32::MAX));
    let mut stack: Vec<u32> = Vec::new();
    for (_, idx) in parents_at(start_idx) {
        if idx != EXTERNAL_PARENT && seen.insert(idx) {
            stack.push(idx);
        }
    }
    while let Some(idx) = stack.pop() {
        if let Ok(i) = usize::try_from(idx) {
            for (parent_id, parent_idx) in parents_at(i) {
                if parent_id == ancestor {
                    return true;
                }
                if parent_idx != EXTERNAL_PARENT && seen.insert(parent_idx) {
                    stack.push(parent_idx);
                }
            }
        }
    }
    false
}

impl TermLookup for Ontology<'_> {
    fn covers(&self, prefix: &str) -> bool {
        self.covered.contains(prefix)
    }

    fn term(&self, accession: &str) -> Option<Term<'_>> {
        let (_, rec) = self.find(accession)?;
        let start = usize::try_from(rec.syn_start).unwrap_or(0);
        let len = usize::try_from(rec.syn_len).unwrap_or(0);
        let synonyms = self.synonyms.get(start..start + len).unwrap_or_default();
        Some(Term {
            name: rec.name,
            obsolete: rec.obsolete,
            value_type: rec.value_type,
            synonyms,
        })
    }

    /// Follows `is_a` and `part_of` upwards; each term is visited once, so
    /// cycles end.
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
                .map_or(&[][..], |(_, rec)| self.parents_of(rec));
            parents.iter().copied()
        })
    }

    fn version(&self, prefix: &str) -> Option<&str> {
        self.data_version.filter(|_| self.covers(prefix))
    }
}
