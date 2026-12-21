//! Validation finding collection and lazy source-location resolution.

use alloc::collections::BTreeMap;
use alloc::string::ToString as _;
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::{Location, Path};
use crate::diag::severity::Severity;
use crate::meta::key::MtdKey;
use crate::model::document::MzTab;
use crate::model::layout::LineContent;
use crate::tsv::table::u32_of;
use crate::vocab::section::TableSection;
use crate::vocab::version::RuleSet;
use crate::write::pending::{TableSlots, write_header_to, write_row_to};

/// Where in a model a finding applies.
#[derive(Clone, Copy, Debug)]
pub(in crate::validate) enum Site {
    /// The document as a whole.
    Document,
    /// A metadata line, by key (its first occurrence).
    Key(MtdKey),
    /// The value cell of a metadata line.
    Value(MtdKey),
    /// The `n`-th value of a repeating key (`colunit-*`).
    Nth(MtdKey, usize),
    /// An element, located at its first line: `("assay", 2)`.
    Element(&'static str, u32),
    /// A table's header line.
    Header(TableSection),
    /// A header column (0-based, after the prefix).
    Column(TableSection, usize),
    /// A cell: row and column (0-based, after the prefix).
    Cell(TableSection, usize, usize),
}

/// Collects findings and locates them.
pub(in crate::validate) struct Report<'m, 'a> {
    mztab: &'m MzTab<'a>,
    pub(in crate::validate) rule_set: RuleSet,
    has_source_items: bool,
    suppress_parse_invalid: bool,
    findings: Vec<Finding>,
    /// Lazily built: source line numbers of keys, headers and rows.
    lines: Option<Lines>,
    /// Lazily built table column slots for canonical row rendering.
    slots: Option<TableSlots>,
}

/// Source line numbers (1-based) of the model's items.
#[derive(Default)]
struct Lines {
    unique_keys: BTreeMap<MtdKey, u32>,
    colunits: [Vec<u32>; 3],
    elements: BTreeMap<(&'static str, u32), u32>,
    headers: [Option<u32>; 3],
    rows: [Vec<u32>; 3],
    first: Option<u32>,
}

const fn colunit_slot(key: MtdKey) -> Option<usize> {
    match key {
        MtdKey::ColunitSmallMolecule => Some(0),
        MtdKey::ColunitSmallMoleculeFeature => Some(1),
        MtdKey::ColunitSmallMoleculeEvidence => Some(2),
        _ => None,
    }
}

fn key_line(lines: &Lines, key: MtdKey) -> Option<u32> {
    colunit_slot(key).map_or_else(
        || lines.unique_keys.get(&key).copied(),
        |slot| lines.colunits.get(slot)?.first().copied(),
    )
}

/// Streaming `fmt::Write` sink that computes the 1-based character column of
/// 1-based TSV cell `target` without allocating the line.
struct CellOffset {
    before: usize,
    tabs: usize,
    total_chars: usize,
    chars_before_target: usize,
}

impl CellOffset {
    fn new(cell: u32) -> Self {
        Self {
            before: usize::try_from(cell).unwrap_or(1).saturating_sub(1),
            tabs: 0,
            total_chars: 0,
            chars_before_target: 0,
        }
    }

    fn column(&self) -> u32 {
        let col = if self.before == 0 {
            1
        } else if self.tabs >= self.before {
            self.chars_before_target.saturating_add(1)
        } else if self.tabs.saturating_add(1) == self.before {
            self.total_chars.saturating_add(2)
        } else {
            self.total_chars.saturating_add(1)
        };
        u32_of(col)
    }
}

impl fmt::Write for CellOffset {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for ch in s.chars() {
            self.total_chars = self.total_chars.saturating_add(1);
            if self.tabs < self.before {
                self.chars_before_target = self.chars_before_target.saturating_add(1);
                if ch == '\t' {
                    self.tabs = self.tabs.saturating_add(1);
                }
            }
        }
        Ok(())
    }
}

impl<'m, 'a> Report<'m, 'a> {
    pub(super) fn new(mztab: &'m MzTab<'a>) -> Self {
        Self::with_parse_invalid(mztab, false)
    }

    pub(super) fn new_after_parse(mztab: &'m MzTab<'a>) -> Self {
        Self::with_parse_invalid(mztab, true)
    }

    fn with_parse_invalid(mztab: &'m MzTab<'a>, suppress_parse_invalid: bool) -> Self {
        let rule_set = mztab
            .metadata
            .version
            .as_ref()
            .and_then(|cell| cell.value())
            .map_or(RuleSet::V2_1, |v| v.rule_set());
        let has_source_items = mztab
            .layout
            .lines
            .iter()
            .any(|l| !matches!(l.content, LineContent::Extra(_)));
        Self {
            mztab,
            rule_set,
            has_source_items,
            suppress_parse_invalid,
            findings: Vec::new(),
            lines: None,
            slots: None,
        }
    }

    pub(super) fn into_findings(self) -> Vec<Finding> {
        self.findings
    }

    /// Records a finding at its code's default severity.
    pub(in crate::validate) fn add(&mut self, code: Code, site: Site, detail: Detail) {
        let location = self.locate(site);
        self.findings.push(Finding::new(code, location, detail));
    }

    /// Records `Code::InvalidValue` caused by a cell parse failure, skipped when
    /// running after reader syntax reporting.
    pub(in crate::validate) fn add_parse_invalid(&mut self, site: Site, detail: Detail) {
        if !self.suppress_parse_invalid {
            self.add(Code::InvalidValue, site, detail);
        }
    }

    /// Records a finding at a given severity.
    pub(in crate::validate) fn add_at(
        &mut self,
        code: Code,
        severity: Severity,
        site: Site,
        detail: Detail,
    ) {
        let location = self.locate(site);
        let mut finding = Finding::new(code, location, detail);
        finding.severity = severity;
        self.findings.push(finding);
    }

    fn lines(&mut self) -> &Lines {
        let layout = &self.mztab.layout;
        self.lines.get_or_insert_with(|| {
            let mut lines = Lines::default();
            for (i, line) in layout.lines.iter().enumerate() {
                let number = u32_of(i + 1);
                match &line.content {
                    LineContent::Metadata(key) => {
                        if let Some(slot) = colunit_slot(*key) {
                            if let Some(vec) = lines.colunits.get_mut(slot) {
                                vec.push(number);
                            }
                        } else {
                            lines.unique_keys.entry(*key).or_insert(number);
                        }
                        if let Some(element) = key.element() {
                            lines.elements.entry(element).or_insert(number);
                        }
                        lines.first.get_or_insert(number);
                    }
                    LineContent::UnknownMetadata => {
                        lines.first.get_or_insert(number);
                    }
                    LineContent::Header(s) => {
                        if let Some(ts) = TableSection::from_section(*s) {
                            ts.pick_mut(&mut lines.headers).get_or_insert(number);
                        }
                    }
                    LineContent::Row(s) => {
                        if let Some(ts) = TableSection::from_section(*s) {
                            ts.pick_mut(&mut lines.rows).push(number);
                        }
                    }
                    LineContent::Extra(_) => {}
                }
            }
            lines
        })
    }

    fn stream_line(&mut self, number: u32, item: Item, counter: &mut CellOffset) -> Option<()> {
        let index = usize::try_from(number).ok()?.checked_sub(1)?;
        let line = self.mztab.layout.lines.get(index)?;
        let ok = if let Some(verbatim) = &line.verbatim {
            counter.write_str(verbatim.text.as_str()).is_ok()
        } else {
            match item {
                Item::PrefixOnly => counter.write_str("MTD\t").is_ok(),
                Item::Key(key) => write!(counter, "MTD\t{key}\t").is_ok(),
                Item::Header(ts) => write_header_to(self.mztab, ts, counter),
                Item::Row(ts, r) => {
                    let slots = self.slots.get_or_insert_with(|| TableSlots::of(self.mztab));
                    write_row_to(self.mztab, slots, ts, r, counter)
                }
            }
        };
        ok.then_some(())
    }

    /// A text location: line `number`, at the start of cell `cell` (1-based,
    /// the prefix is cell 1).
    fn text_at(&mut self, number: u32, cell: u32, item: Item) -> Location {
        let mut counter = CellOffset::new(cell);
        if self.stream_line(number, item, &mut counter).is_none() {
            return Location::text(number, 1);
        }
        Location::text(number, counter.column()).with_cell(cell)
    }

    fn locate(&mut self, site: Site) -> Location {
        // No source lines for items (none at all, or only comments, as a
        // JSON-read model has): locate by model path.
        if !self.has_source_items {
            return model_path(site);
        }
        let target = match site {
            Site::Document => return Location::Document,
            Site::Key(key) => key_line(self.lines(), key).map(|n| (n, 2, Item::Key(key))),
            Site::Value(key) => key_line(self.lines(), key).map(|n| (n, 3, Item::Key(key))),
            Site::Nth(key, nth) => {
                let lines = self.lines();
                colunit_slot(key)
                    .and_then(|slot| lines.colunits.get(slot)?.get(nth).copied())
                    .map(|n| (n, 3, Item::Key(key)))
            }
            Site::Element(name, n) => self
                .lines()
                .elements
                .get(&(name, n))
                .copied()
                .map(|n| (n, 2, Item::PrefixOnly)),
            Site::Header(ts) => (*ts.pick(&self.lines().headers)).map(|n| (n, 1, Item::Header(ts))),
            Site::Column(ts, c) => {
                (*ts.pick(&self.lines().headers)).map(|n| (n, cell(c), Item::Header(ts)))
            }
            Site::Cell(ts, r, c) => ts
                .pick(&self.lines().rows)
                .get(r)
                .copied()
                .map(|n| (n, cell(c), Item::Row(ts, r))),
        };
        // An item added after reading has no source line: fall back to the
        // first metadata line, or the document.
        let target = target.or_else(|| self.lines().first.map(|n| (n, 1, Item::PrefixOnly)));
        match target {
            Some((number, cell, item)) => self.text_at(number, cell, item),
            None => Location::Document,
        }
    }
}

/// What a located line holds, to render it when it has no source text.
#[derive(Clone, Copy, Debug)]
enum Item {
    PrefixOnly,
    Key(MtdKey),
    Header(TableSection),
    Row(TableSection, usize),
}

/// The 1-based cell number of a 0-based column after the prefix.
fn cell(column: usize) -> u32 {
    u32::try_from(column + 2).unwrap_or(u32::MAX)
}

/// The model path of a site, for models built in code.
fn model_path(site: Site) -> Location {
    let path = Path::new();
    let index = |n: usize| u32::try_from(n + 1).unwrap_or(u32::MAX);
    Location::Model(match site {
        Site::Document => return Location::Document,
        Site::Key(key) | Site::Value(key) => path.key("metadata").key(key.to_string()),
        Site::Nth(key, n) => path.key("metadata").key(key.to_string()).index(index(n)),
        Site::Element(name, n) => path.key("metadata").key(name).index(n),
        Site::Header(ts) => path.key(ts.name()).key("header"),
        Site::Column(ts, c) => path.key(ts.name()).key("header").index(index(c)),
        Site::Cell(ts, r, c) => path.key(ts.name()).index(index(r)).index(index(c)),
    })
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use core::fmt::Write as _;

    use super::CellOffset;

    #[test]
    fn cell_offset_matches_tsv_column_rules() {
        let col = |line: &str, cell: u32| {
            let mut off = CellOffset::new(cell);
            let _ = off.write_str(line).ok();
            off.column()
        };
        assert_eq!(col("a\tb\tc", 1), 1, "before == 0");
        assert_eq!(col("a\tb\tc", 2), 3, "tabs >= before");
        assert_eq!(col("a\tb\tc", 3), 5, "tabs >= before (third cell)");
        assert_eq!(col("a\tb\tc", 4), 7, "tabs + 1 == before");
        assert_eq!(col("a\tb\tc", 5), 6, "tabs + 1 < before");
    }
}
