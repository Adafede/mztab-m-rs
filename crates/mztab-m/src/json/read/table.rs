//! Direct decoding of JSON table arrays (`smallMoleculeSummary`,
//! `smallMoleculeFeature`, `smallMoleculeEvidence`) into typed [`Table`]s.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::ToString as _;
use alloc::vec::Vec;
use core::num::NonZeroU32;

use super::emit::{
    CellBad, cell_ambiguity, cell_decimal, cell_int, cell_list_decimal, cell_list_ids,
    cell_list_text, cell_param, cell_raw_text, cell_spectra_refs, cell_text,
};
use super::{LazyPath, ReadCx, items, unknown_keys};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Path;
use crate::json::schema::{SME_TABLE, SMF_TABLE, SML_TABLE, Table as TableSchema};
use crate::json::value::{Node, Value};
use crate::model::document::MzTab;
use crate::model::rows::{SmeRow, SmfRow, SmlRow};
use crate::model::table::{
    Column, Header, OptColumn, SmeColumn, SmeId, SmfColumn, SmfId, SmlColumn, SmlId, Table,
};
use crate::owned::IntoOwned as _;
use crate::tsv::table::parse_opt_rest;
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{Raw, Text};

/// What a JSON row key maps to in the table schema.
enum Key {
    Stable(usize, &'static str),
    /// Array index, JSON key, element name, column prefix.
    Array(usize, &'static str, &'static str, &'static str),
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
        .array_keys
        .iter()
        .enumerate()
        .find(|(_, json)| **json == key)
        .and_then(|(idx, json_key)| {
            let element = schema.array_elements.get(idx).copied()?;
            let prefix = schema.array_prefixes.get(idx).copied()?;
            Some(Key::Array(idx, json_key, element, prefix))
        })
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

trait TypedRow: Sized {
    fn new_empty(numbers: usize, opt: usize, unknown: usize) -> Self;
    fn numbers_mut(&mut self) -> &mut Vec<Cell<'static, Decimal<'static>>>;
    fn opt_mut(&mut self) -> &mut Vec<Cell<'static, Text<'static>>>;
    fn unknown_mut(&mut self) -> &mut Vec<Raw<'static>>;
}

impl TypedRow for SmlRow<'static> {
    fn new_empty(numbers: usize, opt: usize, unknown: usize) -> Self {
        Self {
            sml_id: Cell::Null,
            smf_id_refs: Cell::Null,
            database_identifier: Cell::Null,
            chemical_formula: Cell::Null,
            smiles: Cell::Null,
            inchi: Cell::Null,
            chemical_name: Cell::Null,
            uri: Cell::Null,
            theoretical_neutral_mass: Cell::Null,
            adduct_ions: Cell::Null,
            reliability: Cell::Null,
            best_id_confidence_measure: Cell::Null,
            best_id_confidence_value: Cell::Null,
            abundance: Vec::with_capacity(numbers),
            opt: Vec::with_capacity(opt),
            unknown: Vec::with_capacity(unknown),
            extra: Vec::new(),
        }
    }
    fn numbers_mut(&mut self) -> &mut Vec<Cell<'static, Decimal<'static>>> {
        &mut self.abundance
    }
    fn opt_mut(&mut self) -> &mut Vec<Cell<'static, Text<'static>>> {
        &mut self.opt
    }
    fn unknown_mut(&mut self) -> &mut Vec<Raw<'static>> {
        &mut self.unknown
    }
}

impl TypedRow for SmfRow<'static> {
    fn new_empty(numbers: usize, opt: usize, unknown: usize) -> Self {
        Self {
            smf_id: Cell::Null,
            sme_id_refs: Cell::Null,
            sme_id_ref_ambiguity_code: Cell::Null,
            adduct_ion: Cell::Null,
            isotopomer: Cell::Null,
            exp_mass_to_charge: Cell::Null,
            charge: Cell::Null,
            retention_time_in_seconds: Cell::Null,
            retention_time_in_seconds_start: Cell::Null,
            retention_time_in_seconds_end: Cell::Null,
            abundance: Vec::with_capacity(numbers),
            opt: Vec::with_capacity(opt),
            unknown: Vec::with_capacity(unknown),
            extra: Vec::new(),
        }
    }
    fn numbers_mut(&mut self) -> &mut Vec<Cell<'static, Decimal<'static>>> {
        &mut self.abundance
    }
    fn opt_mut(&mut self) -> &mut Vec<Cell<'static, Text<'static>>> {
        &mut self.opt
    }
    fn unknown_mut(&mut self) -> &mut Vec<Raw<'static>> {
        &mut self.unknown
    }
}

impl TypedRow for SmeRow<'static> {
    fn new_empty(numbers: usize, opt: usize, unknown: usize) -> Self {
        Self {
            sme_id: Cell::Null,
            evidence_input_id: Cell::Null,
            database_identifier: Cell::Null,
            chemical_formula: Cell::Null,
            smiles: Cell::Null,
            inchi: Cell::Null,
            chemical_name: Cell::Null,
            uri: Cell::Null,
            derivatized_form: Cell::Null,
            adduct_ion: Cell::Null,
            exp_mass_to_charge: Cell::Null,
            charge: Cell::Null,
            theoretical_mass_to_charge: Cell::Null,
            spectra_ref: Cell::Null,
            identification_method: Cell::Null,
            ms_level: Cell::Null,
            rank: Cell::Null,
            id_confidence: Vec::with_capacity(numbers),
            opt: Vec::with_capacity(opt),
            unknown: Vec::with_capacity(unknown),
            extra: Vec::new(),
        }
    }
    fn numbers_mut(&mut self) -> &mut Vec<Cell<'static, Decimal<'static>>> {
        &mut self.id_confidence
    }
    fn opt_mut(&mut self) -> &mut Vec<Cell<'static, Text<'static>>> {
        &mut self.opt
    }
    fn unknown_mut(&mut self) -> &mut Vec<Raw<'static>> {
        &mut self.unknown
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

impl<S: Copy + 'static, R: TypedRow, F> RowBuilder for TypedRowBuilder<'_, S, R, F>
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
        self.row.numbers_mut().push(cell);
    }

    fn push_opt(&mut self, cell: Cell<'static, Text<'static>>) {
        self.row.opt_mut().push(cell);
    }

    fn push_unknown(&mut self, raw: Raw<'static>) {
        self.row.unknown_mut().push(raw);
    }
}

struct RowSchema {
    header_prefix: &'static str,
    row_prefix: &'static str,
    array_keys: Vec<&'static str>,
    array_elements: Vec<&'static str>,
    array_prefixes: Vec<&'static str>,
    stable_keys: Vec<&'static str>,
}

enum HeaderToken {
    Stable(usize),
    Array(usize, NonZeroU32),
    Opt(OptColumn<'static>),
    Unknown(Raw<'static>),
}

struct PreparedTable<'a> {
    header: Vec<HeaderToken>,
    rows: Vec<(u32, &'a Node<'a>, Path)>,
    kinds: Vec<ColKind<'a>>,
    stable_indices: Vec<usize>,
    numbers: usize,
    opt: usize,
    unknown: usize,
    has_opt_field: bool,
}

fn prepare_table<'a>(
    row_schema: &RowSchema,
    node: &'a Node<'a>,
    at: &Path,
    cx: &mut ReadCx,
) -> Option<PreparedTable<'a>> {
    if !matches!(node.value, Value::Array(_)) {
        cx.report(Code::JsonShape, at, Detail::Expected("an array"));
        return None;
    }
    let rows = items(node, at, cx);
    if rows.is_empty() {
        return Some(PreparedTable {
            header: standard_columns(row_schema, cx),
            rows: Vec::new(),
            kinds: Vec::new(),
            stable_indices: Vec::new(),
            numbers: 0,
            opt: 0,
            unknown: 0,
            has_opt_field: false,
        });
    }
    if !rows
        .iter()
        .any(|(_, row, _)| matches!(row.value, Value::Object(_)))
    {
        for (_, _, here) in &rows {
            cx.report(Code::JsonShape, here, Detail::Expected("an object"));
        }
        return None;
    }

    let mut header = Vec::new();
    let mut kinds = Vec::new();
    let mut stable_indices = Vec::new();
    infer_columns(
        row_schema,
        &rows,
        at,
        cx,
        &mut header,
        &mut kinds,
        &mut stable_indices,
    );
    let (numbers, opt, unknown, has_opt_field) = count_slots(&kinds);
    Some(PreparedTable {
        header,
        rows,
        kinds,
        stable_indices,
        numbers,
        opt,
        unknown,
        has_opt_field,
    })
}

type SetStableFn<S, R> =
    fn(&mut R, S, Option<&Node<'_>>, bool, LazyPath<'_>, &mut Vec<Finding>) -> Result<(), CellBad>;

fn read_one_table<S: Copy + PartialEq + 'static, R: TypedRow>(
    schema: &'static TableSchema<S>,
    node: &Node<'_>,
    at: &Path,
    cx: &mut ReadCx,
    set_stable_fn: SetStableFn<S, R>,
) -> Option<Table<'static, S, R>> {
    let (header_prefix, row_prefix) = match schema.json {
        "smallMoleculeSummary" => ("SMH", "SML"),
        "smallMoleculeFeature" => ("SFH", "SMF"),
        "smallMoleculeEvidence" => ("SEH", "SME"),
        _ => ("", ""),
    };
    let row_schema = RowSchema {
        header_prefix,
        row_prefix,
        array_keys: schema.arrays.iter().map(|(json, ..)| *json).collect(),
        array_elements: schema.arrays.iter().map(|(_, el, ..)| *el).collect(),
        array_prefixes: schema.arrays.iter().map(|(_, _, p, _)| *p).collect(),
        stable_keys: schema.columns.iter().map(|(_, json, _)| *json).collect(),
    };
    prepare_table(&row_schema, node, at, cx).map(|prep| {
        let mut header_cols = Vec::with_capacity(prep.header.len());
        for tok in prep.header {
            let col = match tok {
                HeaderToken::Stable(i) => schema
                    .columns
                    .get(i)
                    .map_or(Column::Unknown(Raw::new("")), |(c, ..)| Column::Stable(*c)),
                HeaderToken::Array(arr_idx, id) => schema
                    .arrays
                    .get(arr_idx)
                    .map_or(Column::Unknown(Raw::new("")), |(.., make_col)| make_col(id)),
                HeaderToken::Opt(opt) => Column::Opt(opt),
                HeaderToken::Unknown(raw) => Column::Unknown(raw),
            };
            header_cols.push(col);
        }
        let stable_cols: Vec<S> = prep
            .stable_indices
            .iter()
            .filter_map(|&i| schema.columns.get(i).map(|(c, ..)| *c))
            .collect();
        let mut out_rows = Vec::with_capacity(prep.rows.len());
        for (_, row_node, row_at) in &prep.rows {
            let mut builder = TypedRowBuilder {
                row: R::new_empty(prep.numbers, prep.opt, prep.unknown),
                stable_cols: &stable_cols,
                set_stable_fn: &set_stable_fn,
            };
            if fill_table_row(
                &row_schema,
                row_node,
                row_at,
                &prep.kinds,
                prep.has_opt_field,
                cx,
                &mut builder,
            ) {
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

fn count_slots(kinds: &[ColKind<'_>]) -> (usize, usize, usize, bool) {
    let (mut numbers, mut opt, mut unknown, mut has_opt_field) = (0_usize, 0_usize, 0_usize, false);
    for c in kinds {
        match c {
            ColKind::Stable(..) => {}
            ColKind::Array { .. } => numbers += 1,
            ColKind::Opt(_) => {
                opt += 1;
                has_opt_field = true;
            }
            ColKind::InvalidOpt(_) => {
                unknown += 1;
                has_opt_field = true;
            }
            ColKind::DupArray { .. } => unknown += 1,
        }
    }
    (numbers, opt, unknown, has_opt_field)
}

fn fill_table_row(
    row_schema: &RowSchema,
    row_node: &Node<'_>,
    here: &Path,
    kinds: &[ColKind<'_>],
    has_opt_field: bool,
    cx: &mut ReadCx,
    builder: &mut dyn RowBuilder,
) -> bool {
    let Value::Object(members) = &row_node.value else {
        cx.report(Code::JsonShape, here, Detail::Expected("an object"));
        return false;
    };
    let mut by_key: BTreeMap<&str, &Node<'_>> = BTreeMap::new();
    for (key, value) in members {
        let k = key.as_ref();
        if by_key.contains_key(k) {
            let at = here.clone().key(key.to_string());
            cx.report(Code::JsonShape, &at, Detail::Expected("a member only once"));
            continue;
        }
        by_key.insert(k, value);
        if k == "prefix" {
            if !value.is_null()
                && !matches!(&value.value, Value::String(s) if s == row_schema.row_prefix)
            {
                let at = here.clone().key("prefix");
                cx.report(
                    Code::JsonShape,
                    &at,
                    Detail::Expected(row_schema.row_prefix),
                );
            }
            continue;
        }
        if k == "header_prefix" {
            if !value.is_null()
                && !matches!(&value.value, Value::String(s) if s == row_schema.header_prefix)
            {
                let at = here.clone().key("header_prefix");
                cx.report(
                    Code::JsonShape,
                    &at,
                    Detail::Expected(row_schema.header_prefix),
                );
            }
            continue;
        }
        if k == "comment" || row_schema.stable_keys.contains(&k) {
            continue;
        }
        if k == "opt" {
            validate_opt_field(value, here, cx);
        } else if let Some(idx) = row_schema.array_keys.iter().position(|json| *json == k) {
            let element = row_schema.array_elements.get(idx).copied().unwrap_or("");
            validate_array_field(value, k, element, here, cx);
        } else {
            let at = here.clone().key(key.to_string());
            cx.report(Code::JsonUnknownKey, &at, Detail::None);
        }
    }
    let mut by_opt: BTreeMap<&str, (u32, &Node<'_>)> = BTreeMap::new();
    if has_opt_field && let Some(Value::Array(opts)) = by_key.get("opt").map(|n| &n.value) {
        for (n, opt) in opts.iter().enumerate() {
            if let Some(name) = opt_name(opt) {
                by_opt.entry(name).or_insert_with(|| (u32_of(n), opt));
            }
        }
    }

    let mut arrays: [Option<&[Node<'_>]>; 3] = [None; 3];
    for (slot, key) in arrays.iter_mut().zip(&row_schema.array_keys) {
        *slot = match by_key.get(key).map(|n| &n.value) {
            Some(Value::Array(arr)) => Some(arr.as_slice()),
            _ => None,
        };
    }

    let mut row_findings = Vec::new();
    let mut fill = RowFillCtx {
        here,
        by_key: &by_key,
        arrays,
        by_opt: &by_opt,
        findings: &mut row_findings,
        builder,
    };
    let last_col = kinds.len().saturating_sub(1);
    let mut stable_idx = 0_usize;
    for (col_idx, col) in kinds.iter().enumerate() {
        let is_last = col_idx == last_col;
        let idx = stable_idx;
        if matches!(col, ColKind::Stable(_)) {
            stable_idx += 1;
        }
        if let Some(bad_at) = fill_one_cell(col, idx, is_last, &mut fill) {
            cx.report(Code::JsonText, &bad_at.to_path(), Detail::None);
            return false;
        }
    }
    cx.findings.extend(row_findings);
    true
}

struct RowFillCtx<'r, 'a> {
    here: &'r Path,
    by_key: &'r BTreeMap<&'a str, &'a Node<'a>>,
    arrays: [Option<&'r [Node<'a>]>; 3],
    by_opt: &'r BTreeMap<&'a str, (u32, &'a Node<'a>)>,
    findings: &'r mut Vec<Finding>,
    builder: &'r mut dyn RowBuilder,
}

fn fail_at<T>(
    res: Result<T, CellBad>,
    cell_at: LazyPath<'_>,
    mut push: impl FnMut(T),
) -> Option<LazyPath<'_>> {
    match res {
        Ok(v) => {
            push(v);
            None
        }
        Err(CellBad) => Some(cell_at),
    }
}

fn fill_one_cell<'r>(
    col: &ColKind<'_>,
    stable_idx: usize,
    is_last: bool,
    ctx: &mut RowFillCtx<'r, '_>,
) -> Option<LazyPath<'r>> {
    match col {
        ColKind::Stable(json_key) => {
            let val = ctx.by_key.get(json_key).copied();
            let cell_at = LazyPath::Key(ctx.here, json_key);
            ctx.builder
                .set_stable(stable_idx, val, is_last, cell_at, ctx.findings)
                .err()
                .map(|_| cell_at)
        }
        ColKind::Array {
            array_idx,
            json_key,
            pos,
        } => {
            let item = ctx
                .arrays
                .get(*array_idx)
                .and_then(|arr| arr.and_then(|slice| slice.get(*pos)));
            let cell_at = LazyPath::Index(ctx.here, json_key, u32_of(*pos));
            fail_at(
                cell_decimal(item, is_last, cell_at, ctx.findings),
                cell_at,
                |c| {
                    ctx.builder.push_number(c);
                },
            )
        }
        ColKind::DupArray {
            array_idx,
            json_key,
            pos,
        } => {
            let item = ctx
                .arrays
                .get(*array_idx)
                .and_then(|arr| arr.and_then(|slice| slice.get(*pos)));
            let cell_at = LazyPath::Index(ctx.here, json_key, u32_of(*pos));
            fail_at(
                cell_raw_text(item, is_last, cell_at, ctx.findings),
                cell_at,
                |r| {
                    ctx.builder.push_unknown(r);
                },
            )
        }
        ColKind::Opt(ident) => {
            if let Some((opt_idx, opt)) = ctx.by_opt.get(ident).copied() {
                let cell_at = LazyPath::OptValue(ctx.here, opt_idx);
                fail_at(
                    cell_text(opt.get("value"), is_last, cell_at, ctx.findings),
                    cell_at,
                    |c| {
                        ctx.builder.push_opt(c);
                    },
                )
            } else {
                ctx.builder.push_opt(Cell::Null);
                None
            }
        }
        ColKind::InvalidOpt(ident) => {
            if let Some((opt_idx, opt)) = ctx.by_opt.get(ident).copied() {
                let cell_at = LazyPath::OptValue(ctx.here, opt_idx);
                fail_at(
                    cell_raw_text(opt.get("value"), is_last, cell_at, ctx.findings),
                    cell_at,
                    |r| {
                        ctx.builder.push_unknown(r);
                    },
                )
            } else {
                ctx.builder.push_unknown(Raw::new(crate::value::NULL));
                None
            }
        }
    }
}

fn standard_columns(schema: &RowSchema, cx: &ReadCx) -> Vec<HeaderToken> {
    let split = schema
        .stable_keys
        .iter()
        .position(|k| *k == "rank")
        .unwrap_or(schema.stable_keys.len());
    let mut out = Vec::with_capacity(schema.stable_keys.len());
    for i in 0..split {
        out.push(HeaderToken::Stable(i));
    }
    for (arr_idx, element) in schema.array_elements.iter().enumerate() {
        if let Some(ids) = cx.ids.get(element) {
            for &id in ids {
                out.push(HeaderToken::Array(
                    arr_idx,
                    NonZeroU32::new(id).unwrap_or(NonZeroU32::MIN),
                ));
            }
        }
    }
    for i in split..schema.stable_keys.len() {
        out.push(HeaderToken::Stable(i));
    }
    out
}

fn infer_columns<'a>(
    schema: &RowSchema,
    rows: &[(u32, &'a Node<'a>, Path)],
    at: &Path,
    cx: &mut ReadCx,
    header_cols: &mut Vec<HeaderToken>,
    kinds: &mut Vec<ColKind<'a>>,
    stable_indices: &mut Vec<usize>,
) {
    let mut max_len = alloc::vec![0_usize; schema.array_keys.len()];
    for (_, row, _) in rows {
        let Value::Object(members) = &row.value else {
            continue;
        };
        for (key, value) in members {
            if let Some(Key::Array(index, ..)) = row_key(schema, key)
                && let Value::Array(arr) = &value.value
                && let Some(slot) = max_len.get_mut(index)
            {
                *slot = (*slot).max(arr.len());
            }
        }
    }

    let mut seen = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    let mut seen_opts = BTreeSet::new();
    for (_, row, _) in rows {
        let Value::Object(members) = &row.value else {
            continue;
        };
        for (key, value) in members {
            match row_key(schema, key) {
                Some(Key::Stable(idx, json_key)) => {
                    if seen.insert(key.as_ref()) {
                        header_cols.push(HeaderToken::Stable(idx));
                        kinds.push(ColKind::Stable(json_key));
                        stable_indices.push(idx);
                    }
                }
                Some(Key::Array(arr_idx, json_key, element, prefix)) => {
                    if matches!(value.value, Value::Array(_)) && seen.insert(key.as_ref()) {
                        let len = max_len.get(arr_idx).copied().unwrap_or(0);
                        let ids: Vec<u32> = cx.ids.get(element).cloned().unwrap_or_default();
                        for pos in 0..len {
                            let fallback = u32_of(pos + 1);
                            let id = ids.get(pos).copied().unwrap_or(fallback);
                            if seen_ids.insert((arr_idx, id)) {
                                header_cols.push(HeaderToken::Array(
                                    arr_idx,
                                    NonZeroU32::new(id).unwrap_or(NonZeroU32::MIN),
                                ));
                                kinds.push(ColKind::Array {
                                    array_idx: arr_idx,
                                    json_key,
                                    pos,
                                });
                            } else {
                                cx.report(Code::DuplicateColumn, at, Detail::None);
                                header_cols.push(HeaderToken::Unknown(Raw::owned(format!(
                                    "{prefix}[{id}]"
                                ))));
                                kinds.push(ColKind::DupArray {
                                    array_idx: arr_idx,
                                    json_key,
                                    pos,
                                });
                            }
                        }
                    }
                }
                Some(Key::Opt) => {
                    let Value::Array(opts) = &value.value else {
                        continue;
                    };
                    for opt_node in opts {
                        if let Some(ident) = opt_name(opt_node)
                            && !ident.contains(['\t', '\n', '\r'])
                            && seen_opts.insert(ident)
                        {
                            if let Some(opt) = parse_opt_rest(ident) {
                                header_cols.push(HeaderToken::Opt(opt.into_owned()));
                                kinds.push(ColKind::Opt(ident));
                            } else {
                                cx.report(Code::UnknownColumn, at, Detail::None);
                                header_cols
                                    .push(HeaderToken::Unknown(Raw::owned(format!("opt_{ident}"))));
                                kinds.push(ColKind::InvalidOpt(ident));
                            }
                        }
                    }
                }
                Some(Key::Ignored) | None => {}
            }
        }
    }
}

fn validate_array_field(
    value: &Node<'_>,
    key: &str,
    element: &'static str,
    row_at: &Path,
    cx: &mut ReadCx,
) {
    match &value.value {
        Value::Null => {}
        Value::Array(items) => {
            let expected = cx.ids.get(element).map_or(0, Vec::len);
            if items.len() != expected {
                let at = row_at.clone().key(key.to_string());
                cx.report(
                    Code::JsonShape,
                    &at,
                    Detail::Expected("one value per metadata element"),
                );
            }
        }
        _ => {
            let at = row_at.clone().key(key.to_string());
            cx.report(Code::JsonShape, &at, Detail::Expected("an array"));
        }
    }
}

fn validate_opt_field(value: &Node<'_>, row_at: &Path, cx: &mut ReadCx) {
    match &value.value {
        Value::Null => {}
        Value::Array(opts) => {
            let opt_root = row_at.clone().key("opt");
            let mut seen_idents = BTreeSet::new();
            for (n, opt) in opts.iter().enumerate() {
                let opt_at = opt_root.clone().index(u32_of(n));
                let Value::Object(members) = &opt.value else {
                    cx.report(Code::JsonShape, &opt_at, Detail::Expected("an opt entry"));
                    continue;
                };
                unknown_keys(
                    members,
                    &["identifier", "param", "value"],
                    &opt_at,
                    &mut cx.findings,
                );
                match opt.get("identifier").map(|v| &v.value) {
                    Some(Value::String(s)) => {
                        if s.contains(['\t', '\n', '\r']) {
                            cx.report(
                                Code::JsonText,
                                &opt_at.clone().key("identifier"),
                                Detail::None,
                            );
                        } else if !seen_idents.insert(s.as_ref()) {
                            cx.report(
                                Code::JsonShape,
                                &opt_at.clone().key("identifier"),
                                Detail::Expected("an identifier only once"),
                            );
                        }
                    }
                    _ => cx.report(
                        Code::JsonShape,
                        &opt_at.clone().key("identifier"),
                        Detail::Expected("a string"),
                    ),
                }
            }
        }
        _ => {
            let at = row_at.clone().key("opt");
            cx.report(Code::JsonShape, &at, Detail::Expected("an array"));
        }
    }
}

fn opt_name<'n>(opt: &'n Node<'_>) -> Option<&'n str> {
    match opt.get("identifier").map(|n| &n.value) {
        Some(Value::String(s)) => Some(s.as_ref()),
        _ => None,
    }
}

fn u32_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn set_sml_stable(
    row: &mut SmlRow<'static>,
    c: SmlColumn,
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<(), CellBad> {
    match c {
        SmlColumn::SmlId => row.sml_id = cell_int::<u32>(node, is_last, at, findings)?.map(SmlId),
        SmlColumn::SmfIdRefs => {
            row.smf_id_refs = cell_list_ids(node, is_last, at, findings, SmfId)?;
        }
        SmlColumn::DatabaseIdentifier => {
            row.database_identifier = cell_list_text(node, is_last, at, findings)?;
        }
        SmlColumn::ChemicalFormula => {
            row.chemical_formula = cell_list_text(node, is_last, at, findings)?;
        }
        SmlColumn::Smiles => row.smiles = cell_list_text(node, is_last, at, findings)?,
        SmlColumn::Inchi => row.inchi = cell_list_text(node, is_last, at, findings)?,
        SmlColumn::ChemicalName => {
            row.chemical_name = cell_list_text(node, is_last, at, findings)?;
        }
        SmlColumn::Uri => row.uri = cell_list_text(node, is_last, at, findings)?,
        SmlColumn::TheoreticalNeutralMass => {
            row.theoretical_neutral_mass = cell_list_decimal(node, is_last, at, findings)?;
        }
        SmlColumn::AdductIons => {
            row.adduct_ions = cell_list_text(node, is_last, at, findings)?;
        }
        SmlColumn::Reliability => row.reliability = cell_text(node, is_last, at, findings)?,
        SmlColumn::BestIdConfidenceMeasure => {
            row.best_id_confidence_measure = cell_param(node, is_last, at, findings)?;
        }
        SmlColumn::BestIdConfidenceValue => {
            row.best_id_confidence_value = cell_decimal(node, is_last, at, findings)?;
        }
    }
    Ok(())
}

fn set_smf_stable(
    row: &mut SmfRow<'static>,
    c: SmfColumn,
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<(), CellBad> {
    match c {
        SmfColumn::SmfId => row.smf_id = cell_int::<u32>(node, is_last, at, findings)?.map(SmfId),
        SmfColumn::SmeIdRefs => {
            row.sme_id_refs = cell_list_ids(node, is_last, at, findings, SmeId)?;
        }
        SmfColumn::SmeIdRefAmbiguityCode => {
            row.sme_id_ref_ambiguity_code = cell_ambiguity(node, is_last, at, findings)?;
        }
        SmfColumn::AdductIon => row.adduct_ion = cell_text(node, is_last, at, findings)?,
        SmfColumn::Isotopomer => row.isotopomer = cell_param(node, is_last, at, findings)?,
        SmfColumn::ExpMassToCharge => {
            row.exp_mass_to_charge = cell_decimal(node, is_last, at, findings)?;
        }
        SmfColumn::Charge => row.charge = cell_int::<i32>(node, is_last, at, findings)?,
        SmfColumn::RetentionTimeInSeconds => {
            row.retention_time_in_seconds = cell_decimal(node, is_last, at, findings)?;
        }
        SmfColumn::RetentionTimeInSecondsStart => {
            row.retention_time_in_seconds_start = cell_decimal(node, is_last, at, findings)?;
        }
        SmfColumn::RetentionTimeInSecondsEnd => {
            row.retention_time_in_seconds_end = cell_decimal(node, is_last, at, findings)?;
        }
    }
    Ok(())
}

fn set_sme_stable(
    row: &mut SmeRow<'static>,
    c: SmeColumn,
    node: Option<&Node<'_>>,
    is_last: bool,
    at: LazyPath<'_>,
    findings: &mut Vec<Finding>,
) -> Result<(), CellBad> {
    match c {
        SmeColumn::SmeId => row.sme_id = cell_int::<u32>(node, is_last, at, findings)?.map(SmeId),
        SmeColumn::EvidenceInputId => {
            row.evidence_input_id = cell_text(node, is_last, at, findings)?;
        }
        SmeColumn::DatabaseIdentifier => {
            row.database_identifier = cell_text(node, is_last, at, findings)?;
        }
        SmeColumn::ChemicalFormula => {
            row.chemical_formula = cell_text(node, is_last, at, findings)?;
        }
        SmeColumn::Smiles => row.smiles = cell_text(node, is_last, at, findings)?,
        SmeColumn::Inchi => row.inchi = cell_text(node, is_last, at, findings)?,
        SmeColumn::ChemicalName => row.chemical_name = cell_text(node, is_last, at, findings)?,
        SmeColumn::Uri => row.uri = cell_text(node, is_last, at, findings)?,
        SmeColumn::DerivatizedForm => {
            row.derivatized_form = cell_param(node, is_last, at, findings)?;
        }
        SmeColumn::AdductIon => row.adduct_ion = cell_text(node, is_last, at, findings)?,
        SmeColumn::ExpMassToCharge => {
            row.exp_mass_to_charge = cell_decimal(node, is_last, at, findings)?;
        }
        SmeColumn::Charge => row.charge = cell_int::<i32>(node, is_last, at, findings)?,
        SmeColumn::TheoreticalMassToCharge => {
            row.theoretical_mass_to_charge = cell_decimal(node, is_last, at, findings)?;
        }
        SmeColumn::SpectraRef => {
            row.spectra_ref = cell_spectra_refs(node, is_last, at, findings)?;
        }
        SmeColumn::IdentificationMethod => {
            row.identification_method = cell_param(node, is_last, at, findings)?;
        }
        SmeColumn::MsLevel => row.ms_level = cell_param(node, is_last, at, findings)?,
        SmeColumn::Rank => row.rank = cell_int::<u32>(node, is_last, at, findings)?,
    }
    Ok(())
}
