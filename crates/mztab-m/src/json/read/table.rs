//! Direct decoding of JSON table arrays (`smallMoleculeSummary`,
//! `smallMoleculeFeature`, `smallMoleculeEvidence`) into typed [`Table`]s.

mod infer;
mod rows;

use alloc::vec::Vec;

use super::cells::CellBad;
use super::{LazyPath, ReadCx};
use crate::diag::finding::Finding;
use crate::diag::location::Path;
use crate::json::schema::{ArrayMeta, SME_TABLE, SMF_TABLE, SML_TABLE, Table as TableSchema};
use crate::json::value::Node;
use crate::model::document::MzTab;
use crate::model::table::{Column, Header, Table};
use crate::tsv::table::TableRow;
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{Raw, Text};
use infer::{HeaderToken, prepare_table};
use rows::{RowLayout, RowScratch, fill_table_row, set_sme_stable, set_smf_stable, set_sml_stable};

/// Non-generic table descriptor passed to column inference and row filling.
struct RowSchema {
    header_prefix: &'static str,
    row_prefix: &'static str,
    arrays: Vec<ArrayMeta>,
    stable_keys: Vec<&'static str>,
}

/// What a JSON row key maps to in the table schema.
enum Key {
    Stable(usize, &'static str),
    Array(usize, ArrayMeta),
    Opt,
    Ignored,
}

fn row_key(schema: &RowSchema, key: &str) -> Option<Key> {
    if matches!(key, "prefix" | "header_prefix" | "comment") {
        return Some(Key::Ignored);
    }
    if key == "opt" {
        return Some(Key::Opt);
    }
    if let Some((idx, json_key)) = schema
        .stable_keys
        .iter()
        .enumerate()
        .find(|(_, json)| **json == key)
    {
        return Some(Key::Stable(idx, json_key));
    }
    schema
        .arrays
        .iter()
        .enumerate()
        .find(|(_, arr)| arr.json == key)
        .map(|(idx, &arr)| Key::Array(idx, arr))
}

/// Non-generic column metadata needed during row decoding and error location.
enum ColKind<'a> {
    Stable(&'static str),
    Array {
        array_idx: usize,
        json_key: &'static str,
        pos: usize,
    },
    DupArray {
        array_idx: usize,
        json_key: &'static str,
        pos: usize,
    },
    Opt(&'a str),
    InvalidOpt(&'a str),
}

/// Reads all present JSCH tables into `mztab`.
pub(super) fn read_tables(root: &Node<'_>, mztab: &mut MzTab<'static>, cx: &mut ReadCx) {
    if let Some(node) = root.get(SML_TABLE.json).filter(|n| !n.is_null()) {
        mztab.sml = read_one_table(
            &SML_TABLE,
            node,
            &Path::new().key(SML_TABLE.json),
            cx,
            set_sml_stable,
        );
    }
    if let Some(node) = root.get(SMF_TABLE.json).filter(|n| !n.is_null()) {
        mztab.smf = read_one_table(
            &SMF_TABLE,
            node,
            &Path::new().key(SMF_TABLE.json),
            cx,
            set_smf_stable,
        );
    }
    if let Some(node) = root.get(SME_TABLE.json).filter(|n| !n.is_null()) {
        mztab.sme = read_one_table(
            &SME_TABLE,
            node,
            &Path::new().key(SME_TABLE.json),
            cx,
            set_sme_stable,
        );
    }
}

trait RowBuilder {
    fn set_stable(
        &mut self,
        col_idx: usize,
        node: Option<&Node<'_>>,
        is_last: bool,
        at: LazyPath<'_>,
        findings: &mut Vec<Finding>,
    ) -> Result<(), CellBad>;
    fn push_number(&mut self, cell: Cell<'static, Decimal<'static>>);
    fn push_opt(&mut self, cell: Cell<'static, Text<'static>>);
    fn push_unknown(&mut self, raw: Raw<'static>);
}

struct TypedRowBuilder<'r, S: 'static, R, F> {
    row: R,
    stable_cols: &'r [S],
    set_stable_fn: &'r F,
}

impl<S: Copy + 'static, R: TableRow<'static>, F> RowBuilder for TypedRowBuilder<'_, S, R, F>
where
    F: Fn(
        &mut R,
        S,
        Option<&Node<'_>>,
        bool,
        LazyPath<'_>,
        &mut Vec<Finding>,
    ) -> Result<(), CellBad>,
{
    fn set_stable(
        &mut self,
        col_idx: usize,
        node: Option<&Node<'_>>,
        is_last: bool,
        at: LazyPath<'_>,
        findings: &mut Vec<Finding>,
    ) -> Result<(), CellBad> {
        self.stable_cols
            .get(col_idx)
            .copied()
            .map_or(Ok(()), |col| {
                (self.set_stable_fn)(&mut self.row, col, node, is_last, at, findings)
            })
    }

    fn push_number(&mut self, cell: Cell<'static, Decimal<'static>>) {
        self.row.numbers().push(cell);
    }

    fn push_opt(&mut self, cell: Cell<'static, Text<'static>>) {
        self.row.opt().push(cell);
    }

    fn push_unknown(&mut self, raw: Raw<'static>) {
        self.row.unknown().push(raw);
    }
}

type SetStableFn<S, R> =
    fn(&mut R, S, Option<&Node<'_>>, bool, LazyPath<'_>, &mut Vec<Finding>) -> Result<(), CellBad>;

fn read_one_table<'a, S: Copy + PartialEq + 'static, R: TableRow<'static>>(
    schema: &'static TableSchema<S>,
    node: &'a Node<'a>,
    at: &Path,
    cx: &mut ReadCx,
    set_stable_fn: SetStableFn<S, R>,
) -> Option<Table<'static, S, R>> {
    let row_schema = RowSchema {
        header_prefix: schema.header_prefix,
        row_prefix: schema.row_prefix,
        arrays: schema.arrays.iter().map(|arr| arr.meta).collect(),
        stable_keys: schema.columns.iter().map(|&(_, json)| json).collect(),
    };
    prepare_table(&row_schema, node, at, cx).map(|prep| {
        let header_cols = if prep.rows.is_empty() {
            schema.standard_columns(|element| cx.ids.get(element).cloned().unwrap_or_default())
        } else {
            let mut cols = Vec::with_capacity(prep.header.len());
            for tok in prep.header {
                let col = match tok {
                    HeaderToken::Stable(i) => schema
                        .columns
                        .get(i)
                        .map_or(Column::Unknown(Raw::new("")), |&(c, _)| Column::Stable(c)),
                    HeaderToken::Array(arr_idx, id) => schema
                        .arrays
                        .get(arr_idx)
                        .map_or(Column::Unknown(Raw::new("")), |arr| (arr.make_col)(id)),
                    HeaderToken::Opt(opt) => Column::Opt(opt),
                    HeaderToken::Unknown(raw) => Column::Unknown(raw),
                };
                cols.push(col);
            }
            cols
        };
        let stable_cols: Vec<S> = prep
            .stable_indices
            .iter()
            .filter_map(|&i| schema.columns.get(i).map(|&(c, _)| c))
            .collect();
        let mut out_rows = Vec::with_capacity(prep.rows.len());
        let mut scratch = RowScratch::default();
        let layout = RowLayout {
            schema: &row_schema,
            kinds: &prep.kinds,
            has_opt_field: prep.has_opt_field,
        };
        for (_, row_node, row_at) in &prep.rows {
            let mut builder = TypedRowBuilder {
                row: R::with_capacity(prep.numbers, prep.opt, prep.unknown),
                stable_cols: &stable_cols,
                set_stable_fn: &set_stable_fn,
            };
            if fill_table_row(&layout, row_node, row_at, cx, &mut scratch, &mut builder) {
                out_rows.push(builder.row);
            }
        }
        Table {
            header: Header {
                columns: header_cols,
            },
            rows: out_rows,
        }
    })
}
