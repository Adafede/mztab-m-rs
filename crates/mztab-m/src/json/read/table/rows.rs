//! Per-row validation and typed cell filling for JSON table arrays.

use alloc::borrow::Cow;
use alloc::string::ToString as _;
use alloc::vec::Vec;

use super::{ColKind, Key, RowBuilder, RowSchema, row_key};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Path;
use crate::json::read::cells::{
    CellBad, cell_ambiguity, cell_decimal, cell_int, cell_list_decimal, cell_list_ids,
    cell_list_text, cell_param, cell_raw_text, cell_spectra_refs, cell_text,
};
use crate::json::read::{LazyPath, ReadCx, unknown_keys};
use crate::json::value::Value;
use crate::model::rows::{SmeRow, SmfRow, SmlRow};
use crate::model::table::{SmeColumn, SmeId, SmfColumn, SmfId, SmlColumn, SmlId};
use crate::tsv::table::u32_of;
use crate::value::cell::Cell;
use crate::value::text::Raw;

const MAX_STABLE: usize = 17;
const MAX_ARRAYS: usize = 3;
const BIT_ARRAY_BASE: u32 = 17;
const BIT_PREFIX: u32 = 1 << 20;
const BIT_HEADER_PREFIX: u32 = 1 << 21;
const BIT_COMMENT: u32 = 1 << 22;
const BIT_OPT: u32 = 1 << 23;

/// Schema and inferred column layout shared across all rows in one table.
pub(super) struct RowLayout<'r> {
    pub(super) schema: &'r RowSchema,
    pub(super) kinds: &'r [ColKind<'r>],
    pub(super) has_opt_field: bool,
}

/// Reusable per-row scratch buffers hoisted across all rows in a table.
/// Stores indices into each row's `members`/`opts` slices so it carries no lifetime.
#[derive(Default)]
pub(super) struct RowScratch {
    stable: [Option<usize>; MAX_STABLE],
    arrays: [Option<usize>; MAX_ARRAYS],
    opt_entries: Vec<usize>,
    opt_idents: Vec<usize>,
    seen_unknown: Vec<usize>,
    row_findings: Vec<Finding>,
}

impl RowScratch {
    fn reset(&mut self) {
        self.stable = [None; MAX_STABLE];
        self.arrays = [None; MAX_ARRAYS];
        self.opt_entries.clear();
        self.opt_idents.clear();
        self.seen_unknown.clear();
        self.row_findings.clear();
    }
}

pub(super) fn fill_table_row<'a>(
    layout: &RowLayout<'_>,
    row_node: Value<'a>,
    table_at: &Path,
    row_idx: u32,
    cx: &mut ReadCx,
    scratch: &mut RowScratch,
    builder: &mut dyn RowBuilder<'a>,
) -> bool {
    let Value::Object(members) = row_node else {
        cx.report_lazy(
            Code::JsonShape,
            LazyPath::Row(table_at, row_idx),
            Detail::Expected("an object"),
        );
        return false;
    };
    scratch.reset();
    let opt_member = scan_row_members(layout.schema, &members, table_at, row_idx, cx, scratch);
    let opts: &[Value<'a>] = if layout.has_opt_field {
        opt_member
            .and_then(|idx| members.get(idx))
            .and_then(|(_, v)| match v {
                Value::Array(arr) => Some(arr.as_slice()),
                _ => None,
            })
            .unwrap_or(&[])
    } else {
        &[]
    };
    if !opts.is_empty() {
        index_row_opts(opts, &mut scratch.opt_entries);
    }
    if let Some(bad_at) = fill_row_cells(
        layout.kinds,
        &members,
        opts,
        table_at,
        row_idx,
        scratch,
        builder,
    ) {
        cx.report_lazy(Code::JsonText, bad_at, Detail::None);
        return false;
    }
    cx.findings.append(&mut scratch.row_findings);
    true
}

fn check_row_prefix(
    value: &Value<'_>,
    expected: &'static str,
    table_at: &Path,
    row_idx: u32,
    key: &'static str,
    cx: &mut ReadCx,
) {
    if !value.is_null() && !matches!(value, Value::String(s) if s == expected) {
        let at = LazyPath::Row(table_at, row_idx).to_path().key(key);
        cx.report(Code::JsonShape, &at, Detail::Expected(expected));
    }
}

fn scan_row_members(
    schema: &RowSchema,
    members: &[(Cow<'_, str>, Value<'_>)],
    table_at: &Path,
    row_idx: u32,
    cx: &mut ReadCx,
    scratch: &mut RowScratch,
) -> Option<usize> {
    let mut seen_known = 0_u32;
    let mut opt_member = None;
    for (member_idx, (key, value)) in members.iter().enumerate() {
        let k = key.as_ref();
        match row_key(schema, k) {
            Some(Key::Stable(idx)) => {
                let bit = 1_u32 << u32_of(idx);
                if seen_known & bit != 0 {
                    report_dup_row_key(table_at, row_idx, k, cx);
                    continue;
                }
                seen_known |= bit;
                if let Some(slot) = scratch.stable.get_mut(idx) {
                    *slot = Some(member_idx);
                }
            }
            Some(Key::Array(idx, arr)) => {
                let bit = 1_u32 << (BIT_ARRAY_BASE + u32_of(idx));
                if seen_known & bit != 0 {
                    report_dup_row_key(table_at, row_idx, k, cx);
                    continue;
                }
                seen_known |= bit;
                validate_array_field(value, k, arr.element, table_at, row_idx, cx);
                if matches!(value, Value::Array(_))
                    && let Some(slot) = scratch.arrays.get_mut(idx)
                {
                    *slot = Some(member_idx);
                }
            }
            Some(Key::Opt) => {
                if seen_known & BIT_OPT != 0 {
                    report_dup_row_key(table_at, row_idx, k, cx);
                    continue;
                }
                seen_known |= BIT_OPT;
                opt_member = Some(member_idx);
                validate_opt_field(value, table_at, row_idx, &mut scratch.opt_idents, cx);
            }
            Some(Key::Ignored) => {
                let bit = match k {
                    "prefix" => BIT_PREFIX,
                    "header_prefix" => BIT_HEADER_PREFIX,
                    _ => BIT_COMMENT,
                };
                if seen_known & bit != 0 {
                    report_dup_row_key(table_at, row_idx, k, cx);
                    continue;
                }
                seen_known |= bit;
                if k == "prefix" {
                    check_row_prefix(value, schema.row_prefix, table_at, row_idx, "prefix", cx);
                } else if k == "header_prefix" {
                    check_row_prefix(
                        value,
                        schema.header_prefix,
                        table_at,
                        row_idx,
                        "header_prefix",
                        cx,
                    );
                }
            }
            None => {
                let seen = scratch
                    .seen_unknown
                    .iter()
                    .any(|&i| members.get(i).is_some_and(|(ek, _)| ek.as_ref() == k));
                if seen {
                    report_dup_row_key(table_at, row_idx, k, cx);
                } else {
                    scratch.seen_unknown.push(member_idx);
                    let at = LazyPath::Row(table_at, row_idx)
                        .to_path()
                        .key(k.to_string());
                    cx.report(Code::JsonUnknownKey, &at, Detail::None);
                }
            }
        }
    }
    opt_member
}

fn report_dup_row_key(table_at: &Path, row_idx: u32, key: &str, cx: &mut ReadCx) {
    let at = LazyPath::Row(table_at, row_idx)
        .to_path()
        .key(key.to_string());
    cx.report(Code::JsonShape, &at, Detail::Expected("a member only once"));
}

fn index_row_opts(opts: &[Value<'_>], out: &mut Vec<usize>) {
    for (n, opt) in opts.iter().enumerate() {
        if let Some(name) = opt_name_cow(opt)
            && !out.iter().any(|&i| {
                opts.get(i)
                    .and_then(opt_name_cow)
                    .is_some_and(|existing| existing.as_ref() == name.as_ref())
            })
        {
            out.push(n);
        }
    }
}

fn find_opt<'n, 'a>(
    opts: &'n [Value<'a>],
    entries: &[usize],
    ident: &str,
) -> Option<(u32, &'n Value<'a>)> {
    for &idx in entries {
        if let Some(opt) = opts.get(idx)
            && opt_name_cow(opt).is_some_and(|name| name.as_ref() == ident)
        {
            return Some((u32_of(idx), opt));
        }
    }
    None
}

fn fill_row_cells<'r, 'a>(
    kinds: &[ColKind<'_>],
    members: &'r [(Cow<'a, str>, Value<'a>)],
    opts: &'r [Value<'a>],
    table_at: &'r Path,
    row_idx: u32,
    scratch: &'r mut RowScratch,
    builder: &'r mut dyn RowBuilder<'a>,
) -> Option<LazyPath<'r>> {
    let last_col = kinds.len().saturating_sub(1);
    let mut fill = RowFillCtx {
        table_at,
        row_idx,
        members,
        opts,
        stable: &scratch.stable,
        arrays: &scratch.arrays,
        opt_entries: &scratch.opt_entries,
        findings: &mut scratch.row_findings,
        builder,
    };
    for (col_idx, col) in kinds.iter().enumerate() {
        if let Some(bad_at) = fill_one_cell(col, col_idx == last_col, &mut fill) {
            return Some(bad_at);
        }
    }
    None
}

struct RowFillCtx<'r, 'a> {
    table_at: &'r Path,
    row_idx: u32,
    members: &'r [(Cow<'a, str>, Value<'a>)],
    opts: &'r [Value<'a>],
    stable: &'r [Option<usize>; MAX_STABLE],
    arrays: &'r [Option<usize>; MAX_ARRAYS],
    opt_entries: &'r [usize],
    findings: &'r mut Vec<Finding>,
    builder: &'r mut dyn RowBuilder<'a>,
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
    is_last: bool,
    ctx: &mut RowFillCtx<'r, '_>,
) -> Option<LazyPath<'r>> {
    match col {
        ColKind::Stable(stable_idx, json_key) => {
            let val = ctx
                .stable
                .get(*stable_idx)
                .copied()
                .flatten()
                .and_then(|idx| ctx.members.get(idx))
                .map(|(_, v)| v);
            let cell_at = LazyPath::RowKey(ctx.table_at, ctx.row_idx, json_key);
            ctx.builder
                .set_stable(*stable_idx, val, is_last, cell_at, ctx.findings)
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
                .copied()
                .flatten()
                .and_then(|idx| ctx.members.get(idx))
                .and_then(|(_, v)| match v {
                    Value::Array(slice) => slice.get(*pos),
                    _ => None,
                });
            let cell_at = LazyPath::RowIndex(ctx.table_at, ctx.row_idx, json_key, u32_of(*pos));
            fail_at(
                cell_decimal(item, is_last, cell_at, ctx.findings),
                cell_at,
                |c| ctx.builder.push_number(c),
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
                .copied()
                .flatten()
                .and_then(|idx| ctx.members.get(idx))
                .and_then(|(_, v)| match v {
                    Value::Array(slice) => slice.get(*pos),
                    _ => None,
                });
            let cell_at = LazyPath::RowIndex(ctx.table_at, ctx.row_idx, json_key, u32_of(*pos));
            fail_at(
                cell_raw_text(item, is_last, cell_at, ctx.findings),
                cell_at,
                |r| ctx.builder.push_unknown(r),
            )
        }
        ColKind::Opt(ident) => {
            if let Some((opt_idx, opt)) = find_opt(ctx.opts, ctx.opt_entries, ident.as_ref()) {
                let cell_at = LazyPath::RowOptField(ctx.table_at, ctx.row_idx, opt_idx, "value");
                fail_at(
                    cell_text(opt.get("value"), is_last, cell_at, ctx.findings),
                    cell_at,
                    |c| ctx.builder.push_opt(c),
                )
            } else {
                ctx.builder.push_opt(Cell::Null);
                None
            }
        }
        ColKind::InvalidOpt(ident) => {
            if let Some((opt_idx, opt)) = find_opt(ctx.opts, ctx.opt_entries, ident.as_ref()) {
                let cell_at = LazyPath::RowOptField(ctx.table_at, ctx.row_idx, opt_idx, "value");
                fail_at(
                    cell_raw_text(opt.get("value"), is_last, cell_at, ctx.findings),
                    cell_at,
                    |r| ctx.builder.push_unknown(r),
                )
            } else {
                ctx.builder.push_unknown(Raw::new(crate::value::NULL));
                None
            }
        }
    }
}

fn validate_array_field(
    value: &Value<'_>,
    key: &str,
    element: &'static str,
    table_at: &Path,
    row_idx: u32,
    cx: &mut ReadCx,
) {
    match value {
        Value::Null => {}
        Value::Array(items) => {
            let expected = cx.ids.get(element).map_or(0, Vec::len);
            if items.len() != expected {
                let at = LazyPath::Row(table_at, row_idx)
                    .to_path()
                    .key(key.to_string());
                cx.report(
                    Code::JsonShape,
                    &at,
                    Detail::Expected("one value per metadata element"),
                );
            }
        }
        _ => {
            let at = LazyPath::Row(table_at, row_idx)
                .to_path()
                .key(key.to_string());
            cx.report(Code::JsonShape, &at, Detail::Expected("an array"));
        }
    }
}

fn validate_opt_field(
    value: &Value<'_>,
    table_at: &Path,
    row_idx: u32,
    seen_idents: &mut Vec<usize>,
    cx: &mut ReadCx,
) {
    match value {
        Value::Null => {}
        Value::Array(opts) => {
            for (n, opt) in opts.iter().enumerate() {
                let opt_idx = u32_of(n);
                let opt_at = LazyPath::RowOpt(table_at, row_idx, opt_idx);
                let Value::Object(members) = opt else {
                    cx.report_lazy(Code::JsonShape, opt_at, Detail::Expected("an opt entry"));
                    continue;
                };
                unknown_keys(
                    members,
                    &["identifier", "param", "value"],
                    opt_at,
                    &mut cx.findings,
                );
                let ident_at = LazyPath::RowOptField(table_at, row_idx, opt_idx, "identifier");
                match opt.get("identifier") {
                    Some(Value::String(s)) => {
                        if s.contains(['\t', '\n', '\r']) {
                            cx.report_lazy(Code::JsonText, ident_at, Detail::None);
                        } else if seen_idents.iter().any(|&i| {
                            opts.get(i)
                                .and_then(opt_name_cow)
                                .is_some_and(|existing| existing.as_ref() == s.as_ref())
                        }) {
                            cx.report_lazy(
                                Code::JsonShape,
                                ident_at,
                                Detail::Expected("an identifier only once"),
                            );
                        } else {
                            seen_idents.push(n);
                        }
                    }
                    _ => cx.report_lazy(Code::JsonShape, ident_at, Detail::Expected("a string")),
                }
            }
        }
        _ => cx.report_lazy(
            Code::JsonShape,
            LazyPath::RowKey(table_at, row_idx, "opt"),
            Detail::Expected("an array"),
        ),
    }
}

pub(super) fn opt_name_cow<'n, 'a>(opt: &'n Value<'a>) -> Option<&'n Cow<'a, str>> {
    match opt.get("identifier") {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

pub(super) fn set_sml_stable<'a>(
    row: &mut SmlRow<'a>,
    c: SmlColumn,
    node: Option<&Value<'a>>,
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

pub(super) fn set_smf_stable<'a>(
    row: &mut SmfRow<'a>,
    c: SmfColumn,
    node: Option<&Value<'a>>,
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

pub(super) fn set_sme_stable<'a>(
    row: &mut SmeRow<'a>,
    c: SmeColumn,
    node: Option<&Value<'a>>,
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
