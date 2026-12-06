//! Per-row validation and typed cell filling for JSON table arrays.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::ToString as _;
use alloc::vec::Vec;

use super::{ColKind, RowBuilder, RowSchema};
use crate::diag::code::Code;
use crate::diag::finding::{Detail, Finding};
use crate::diag::location::Path;
use crate::json::read::cells::{
    CellBad, cell_ambiguity, cell_decimal, cell_int, cell_list_decimal, cell_list_ids,
    cell_list_text, cell_param, cell_raw_text, cell_spectra_refs, cell_text,
};
use crate::json::read::{LazyPath, ReadCx, unknown_keys};
use crate::json::value::{Node, Value};
use crate::model::rows::{SmeRow, SmfRow, SmlRow};
use crate::model::table::{SmeColumn, SmeId, SmfColumn, SmfId, SmlColumn, SmlId};
use crate::tsv::table::u32_of;
use crate::value::cell::Cell;
use crate::value::text::Raw;

/// Schema and inferred column layout shared across all rows in one table.
pub(super) struct RowLayout<'r> {
    pub(super) schema: &'r RowSchema,
    pub(super) kinds: &'r [ColKind<'r>],
    pub(super) has_opt_field: bool,
}

/// Reusable per-row scratch buffers hoisted across all rows in a table.
#[derive(Default)]
pub(super) struct RowScratch<'a> {
    by_key: BTreeMap<&'a str, &'a Node<'a>>,
    by_opt: BTreeMap<&'a str, (u32, &'a Node<'a>)>,
    row_findings: Vec<Finding>,
}

pub(super) fn fill_table_row<'a>(
    layout: &RowLayout<'_>,
    row_node: &'a Node<'a>,
    here: &Path,
    cx: &mut ReadCx,
    scratch: &mut RowScratch<'a>,
    builder: &mut dyn RowBuilder,
) -> bool {
    let RowLayout {
        schema: row_schema,
        kinds,
        has_opt_field,
    } = *layout;
    let Value::Object(members) = &row_node.value else {
        cx.report(Code::JsonShape, here, Detail::Expected("an object"));
        return false;
    };
    scratch.by_key.clear();
    scratch.by_opt.clear();
    scratch.row_findings.clear();
    let by_key = &mut scratch.by_key;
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
        } else if let Some(arr) = row_schema.arrays.iter().find(|arr| arr.json == k) {
            validate_array_field(value, k, arr.element, here, cx);
        } else {
            let at = here.clone().key(key.to_string());
            cx.report(Code::JsonUnknownKey, &at, Detail::None);
        }
    }
    let by_opt = &mut scratch.by_opt;
    if has_opt_field && let Some(Value::Array(opts)) = by_key.get("opt").map(|n| &n.value) {
        for (n, opt) in opts.iter().enumerate() {
            if let Some(name) = opt_name(opt) {
                by_opt.entry(name).or_insert_with(|| (u32_of(n), opt));
            }
        }
    }

    let mut arrays: [Option<&[Node<'_>]>; 3] = [None; 3];
    for (slot, arr) in arrays.iter_mut().zip(&row_schema.arrays) {
        *slot = match by_key.get(arr.json).map(|n| &n.value) {
            Some(Value::Array(items)) => Some(items.as_slice()),
            _ => None,
        };
    }

    let mut fill = RowFillCtx {
        here,
        by_key,
        arrays,
        by_opt,
        findings: &mut scratch.row_findings,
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
    cx.findings.append(&mut scratch.row_findings);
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
                .and_then(|arr| arr.and_then(|slice| slice.get(*pos)));
            let cell_at = LazyPath::Index(ctx.here, json_key, u32_of(*pos));
            fail_at(
                cell_raw_text(item, is_last, cell_at, ctx.findings),
                cell_at,
                |r| ctx.builder.push_unknown(r),
            )
        }
        ColKind::Opt(ident) => {
            if let Some((opt_idx, opt)) = ctx.by_opt.get(ident).copied() {
                let cell_at = LazyPath::OptValue(ctx.here, opt_idx);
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
            if let Some((opt_idx, opt)) = ctx.by_opt.get(ident).copied() {
                let cell_at = LazyPath::OptValue(ctx.here, opt_idx);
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

pub(super) fn opt_name<'n>(opt: &'n Node<'_>) -> Option<&'n str> {
    match opt.get("identifier").map(|n| &n.value) {
        Some(Value::String(s)) => Some(s.as_ref()),
        _ => None,
    }
}

pub(super) fn set_sml_stable(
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

pub(super) fn set_smf_stable(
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

pub(super) fn set_sme_stable(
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
