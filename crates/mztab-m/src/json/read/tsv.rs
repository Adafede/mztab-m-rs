//! TSV text accumulation and lazy JSON pointer relocation.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::{Location, Path};
use crate::json::schema::Table;

/// Metadata for one transcoded table column, used for lazy row-cell path relocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColKind {
    Stable(&'static str),
    Array(&'static str, u32),
    Opt(usize),
}

/// Origin of one transcoded TSV line.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LineOrigin {
    /// Metadata lines and table headers (every cell shares one JSON pointer).
    Single { path: Path, cells: usize },
    /// A transcoded table row whose cell pointers are reconstructed lazily.
    Row {
        table_index: usize,
        row_index: u32,
        opt_indices: Vec<Option<u32>>,
    },
}

/// The TSV text being built, per-line origins for lazy pointer relocation, and
/// the findings of the transcoding.
#[derive(Default)]
pub(super) struct Tsv {
    pub(super) text: String,
    lines: Vec<LineOrigin>,
    pub(super) findings: Vec<Finding>,
    /// Element name -> ids, in input order (for the abundance arrays).
    pub(super) ids: BTreeMap<&'static str, Vec<u32>>,
    /// Transcoded table schemas + columns, for lazy row-cell relocation.
    tables: Vec<(&'static Table, Vec<ColKind>)>,
}

impl Tsv {
    pub(super) fn report(&mut self, code: Code, at: &Path, detail: Detail) {
        self.findings
            .push(Finding::new(code, Location::Json(at.clone()), detail));
    }

    pub(super) fn push_table(&mut self, table: &'static Table, cols: Vec<ColKind>) -> usize {
        let index = self.tables.len();
        self.tables.push((table, cols));
        index
    }

    /// Checks a TSV line whose cells all share `at` and appends it if valid.
    pub(super) fn push_uniform_line<'s>(
        &mut self,
        cells: impl IntoIterator<Item = &'s str>,
        at: &Path,
    ) {
        let start = self.text.len();
        let mut count = 0_usize;
        let mut last_had_cr = false;
        for cell in cells {
            if cell.contains(['\t', '\n']) {
                self.text.truncate(start);
                self.report(Code::JsonText, at, Detail::None);
                return;
            }
            last_had_cr = cell.ends_with('\r');
            if count > 0 {
                self.text.push('\t');
            }
            self.text.push_str(cell);
            count += 1;
        }
        if last_had_cr {
            self.text.truncate(start);
            self.report(Code::JsonText, at, Detail::None);
            return;
        }
        self.text.push('\n');
        self.lines.push(LineOrigin::Single {
            path: at.clone(),
            cells: count,
        });
    }

    pub(super) fn push_row_line(
        &mut self,
        table_index: usize,
        row_index: u32,
        opt_indices: Vec<Option<u32>>,
        row_text: &str,
    ) {
        self.text.push_str(row_text);
        self.text.push('\n');
        self.lines.push(LineOrigin::Row {
            table_index,
            row_index,
            opt_indices,
        });
    }

    pub(super) fn row_path(
        &self,
        table_index: usize,
        row_index: u32,
        opt_indices: &[Option<u32>],
        cell_idx: usize,
    ) -> Option<Path> {
        let (table, cols) = self.tables.get(table_index)?;
        let row_path = || Path::new().key(table.json).index(row_index);
        let Some(col_idx) = cell_idx.checked_sub(1) else {
            return Some(row_path());
        };
        match cols.get(col_idx)? {
            ColKind::Stable(key) => Some(row_path().key(*key)),
            ColKind::Array(key, pos) => Some(row_path().key(*key).index(*pos)),
            ColKind::Opt(slot) => Some(opt_indices.get(*slot).copied().flatten().map_or_else(
                || row_path().key("opt"),
                |opt_idx| row_path().key("opt").index(opt_idx).key("value"),
            )),
        }
    }

    /// The JSON pointer of a TSV location (the TSV reader locates every
    /// finding by line; anything else is kept).
    pub(super) fn relocate(&self, location: &Location) -> Location {
        let Location::Text { line, cell, .. } = *location else {
            return location.clone();
        };
        let origin = usize::try_from(line)
            .ok()
            .and_then(|l| l.checked_sub(1))
            .and_then(|l| self.lines.get(l));
        // Cell 1 (the prefix) holds the line's own pointer.
        let n = cell.map_or(0, |c| {
            usize::try_from(c).unwrap_or(usize::MAX).saturating_sub(1)
        });
        match origin {
            Some(LineOrigin::Single { path, cells }) if n < *cells => Location::Json(path.clone()),
            Some(LineOrigin::Row {
                table_index,
                row_index,
                opt_indices,
            }) => self
                .row_path(*table_index, *row_index, opt_indices, n)
                .map_or(Location::Document, Location::Json),
            _ => Location::Document,
        }
    }
}

pub(super) fn mtd(tsv: &mut Tsv, key: &str, value: &str, at: &Path) {
    tsv.push_uniform_line(["MTD", key, value], at);
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::{ColKind, Tsv};
    use crate::diag::location::{Location, Path};
    use crate::json::schema::TABLES;

    #[test]
    fn relocation_keeps_what_is_not_a_text_location() {
        let mut tsv = Tsv::default();
        let model = Location::Model(Path::new().key("x"));
        assert_eq!(tsv.relocate(&model), model, "kept");
        assert_eq!(
            tsv.relocate(&Location::text(9, 1)),
            Location::Document,
            "no such line"
        );

        let meta_path = Path::new().key("metadata").key("title");
        tsv.push_uniform_line(["MTD", "title", "ok"], &meta_path);
        assert_eq!(
            tsv.relocate(&Location::Text {
                line: 1,
                column: 1,
                cell: Some(3),
            }),
            Location::Json(meta_path),
            "uniform line within bounds"
        );
        assert_eq!(
            tsv.relocate(&Location::Text {
                line: 1,
                column: 1,
                cell: Some(4),
            }),
            Location::Document,
            "uniform line out of bounds"
        );

        let smf = &TABLES[1];
        let table_idx = tsv.push_table(
            smf,
            vec![
                ColKind::Stable("smf_id"),
                ColKind::Array("abundance_assay", 1),
                ColKind::Opt(0),
                ColKind::Opt(1),
            ],
        );
        tsv.push_row_line(table_idx, 2, vec![Some(3), None], "SMF\t1\t2\ta\tnull");
        let loc = |cell| {
            tsv.relocate(&Location::Text {
                line: 2,
                column: 1,
                cell,
            })
        };
        let row = || Path::new().key("smallMoleculeFeature").index(2);
        assert_eq!(
            loc(None),
            Location::Json(row()),
            "missing cell defaults to row"
        );
        assert_eq!(loc(Some(1)), Location::Json(row()), "prefix cell");
        assert_eq!(loc(Some(2)), Location::Json(row().key("smf_id")), "stable");
        assert_eq!(
            loc(Some(3)),
            Location::Json(row().key("abundance_assay").index(1)),
            "array"
        );
        assert_eq!(
            loc(Some(4)),
            Location::Json(row().key("opt").index(3).key("value")),
            "present opt"
        );
        assert_eq!(
            loc(Some(5)),
            Location::Json(row().key("opt")),
            "absent second opt"
        );
        assert_eq!(loc(Some(6)), Location::Document, "row out of bounds");
    }
}
