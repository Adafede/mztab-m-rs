//! Direct decoding of JSON table arrays (`smallMoleculeSummary`,
//! `smallMoleculeFeature`, `smallMoleculeEvidence`) into typed [`Table`]s.

mod infer;
mod rows;

use alloc::borrow::Cow;
use alloc::vec::Vec;

use super::cells::CellBad;
use super::{LazyPath, ReadCx, take_first_member};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Path;
use crate::json::lexer::{ArrayScanner, RawTableScan, TopValue};
use crate::json::schema::{ArrayMeta, SME_TABLE, SMF_TABLE, SML_TABLE, Table as TableSchema};
use crate::json::value::{ParsePool, Value};
use crate::model::document::MzTab;
use crate::model::table::{Column, Header, Table};
use crate::tsv::table::{TableRow, u32_of};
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
    Stable(usize),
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
    if let Some(idx) = schema.stable_keys.iter().position(|json| *json == key) {
        return Some(Key::Stable(idx));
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
    Stable(usize, &'static str),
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
    Opt(Cow<'a, str>),
    InvalidOpt(Cow<'a, str>),
}

/// Reads all present JSCH tables into `mztab`, streaming each table array one row at a time.
pub(super) fn read_tables<'a>(
    members: &mut [(Cow<'a, str>, TopValue<'a>)],
    mztab: &mut MzTab<'a>,
    cx: &mut ReadCx,
) {
    if let Some(node) = take_first_member(members, SML_TABLE.json) {
        mztab.sml = read_table_value(
            &SML_TABLE,
            node,
            &Path::new().key(SML_TABLE.json),
            cx,
            set_sml_stable,
        );
    }
    if let Some(node) = take_first_member(members, SMF_TABLE.json) {
        mztab.smf = read_table_value(
            &SMF_TABLE,
            node,
            &Path::new().key(SMF_TABLE.json),
            cx,
            set_smf_stable,
        );
    }
    if let Some(node) = take_first_member(members, SME_TABLE.json) {
        mztab.sme = read_table_value(
            &SME_TABLE,
            node,
            &Path::new().key(SME_TABLE.json),
            cx,
            set_sme_stable,
        );
    }
}

fn read_table_value<'a, S: Copy + PartialEq + 'static, R: TableRow<'a>>(
    schema: &'static TableSchema<S>,
    node: TopValue<'a>,
    at: &Path,
    cx: &mut ReadCx,
    set_stable_fn: SetStableFn<'a, S, R>,
) -> Option<Table<'a, S, R>> {
    match node {
        TopValue::TableArray(scan) => read_one_table(schema, scan, at, cx, set_stable_fn),
        TopValue::NotArray => {
            cx.report(Code::JsonShape, at, Detail::Expected("an array"));
            None
        }
        _ => None,
    }
}

trait RowBuilder<'a> {
    fn set_stable(
        &mut self,
        col_idx: usize,
        node: Option<&Value<'a>>,
        is_last: bool,
        at: LazyPath<'_>,
        findings: &mut Vec<Finding>,
    ) -> Result<(), CellBad>;
    fn push_number(&mut self, cell: Cell<'a, Decimal<'a>>);
    fn push_opt(&mut self, cell: Cell<'a, Text<'a>>);
    fn push_unknown(&mut self, raw: Raw<'a>);
}

struct TypedRowBuilder<'r, S: 'static, R, F> {
    row: R,
    columns: &'r [(S, &'static str)],
    set_stable_fn: &'r F,
}

impl<'a, S: Copy + 'static, R: TableRow<'a>, F> RowBuilder<'a> for TypedRowBuilder<'_, S, R, F>
where
    F: Fn(
        &mut R,
        S,
        Option<&Value<'a>>,
        bool,
        LazyPath<'_>,
        &mut Vec<Finding>,
    ) -> Result<(), CellBad>,
{
    fn set_stable(
        &mut self,
        col_idx: usize,
        node: Option<&Value<'a>>,
        is_last: bool,
        at: LazyPath<'_>,
        findings: &mut Vec<Finding>,
    ) -> Result<(), CellBad> {
        self.columns.get(col_idx).map_or(Ok(()), |&(col, _)| {
            (self.set_stable_fn)(&mut self.row, col, node, is_last, at, findings)
        })
    }

    fn push_number(&mut self, cell: Cell<'a, Decimal<'a>>) {
        self.row.numbers().push(cell);
    }

    fn push_opt(&mut self, cell: Cell<'a, Text<'a>>) {
        self.row.opt().push(cell);
    }

    fn push_unknown(&mut self, raw: Raw<'a>) {
        self.row.unknown().push(raw);
    }
}

type SetStableFn<'a, S, R> =
    fn(&mut R, S, Option<&Value<'a>>, bool, LazyPath<'_>, &mut Vec<Finding>) -> Result<(), CellBad>;

fn read_one_table<'a, S: Copy + PartialEq + 'static, R: TableRow<'a>>(
    schema: &'static TableSchema<S>,
    scan: RawTableScan<'a>,
    at: &Path,
    cx: &mut ReadCx,
    set_stable_fn: SetStableFn<'a, S, R>,
) -> Option<Table<'a, S, R>> {
    let row_schema = RowSchema {
        header_prefix: schema.header_prefix,
        row_prefix: schema.row_prefix,
        arrays: schema.arrays.iter().map(|arr| arr.meta).collect(),
        stable_keys: schema.columns.iter().map(|&(_, json)| json).collect(),
    };
    prepare_table(&row_schema, scan, at, cx).map(|prep| {
        let header_cols = if prep.row_count == 0 {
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
        let mut out_rows = Vec::with_capacity(prep.row_count);
        if prep.row_count > 0 {
            let mut scratch = RowScratch::default();
            let mut pool = ParsePool::default();
            let layout = RowLayout {
                schema: &row_schema,
                kinds: &prep.kinds,
                has_opt_field: prep.has_opt_field,
            };
            let mut scanner = ArrayScanner::new(prep.slice);
            let mut idx = 0_usize;
            while scanner.next_elem() {
                let row_node = scanner.parse_value(&mut pool);
                let mut builder = TypedRowBuilder {
                    row: R::with_capacity(prep.numbers, prep.opt, prep.unknown),
                    columns: schema.columns,
                    set_stable_fn: &set_stable_fn,
                };
                if fill_table_row(
                    &layout,
                    &row_node,
                    at,
                    u32_of(idx),
                    cx,
                    &mut scratch,
                    &mut builder,
                ) {
                    out_rows.push(builder.row);
                }
                pool.recycle(row_node);
                idx += 1;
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
