//! Small molecule feature (`SMF`) row validation.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::row::{Positions, Rows, StableCols, duplicates, refs};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::diag::severity::Severity;
use crate::model::document::MzTab;
use crate::model::rows::SmfRow;
use crate::model::table::{SmeId, SmfColumn};
use crate::validate::label;
use crate::validate::report::Report;
use crate::vocab::section::TableSection;
use crate::vocab::version::RuleSet;

type SmfCols = StableCols<10>;

const fn smf_col(c: SmfColumn) -> usize {
    c as usize
}

struct SmfCtx {
    cols: SmfCols,
    positions: Positions,
    sme_ids: BTreeSet<SmeId>,
    has_sme: bool,
    check_dangling: bool,
    rules: RuleSet,
}

pub(super) fn smf_rows(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    let Some(table) = &mztab.smf else { return };
    let cols = SmfCols::of(&table.header, smf_col);
    duplicates(
        report,
        TableSection::Smf,
        cols.at(smf_col(SmfColumn::SmfId)),
        table.rows.iter().map(|r| &r.smf_id),
    );
    let sme_ids = mztab
        .sme
        .iter()
        .flat_map(|t| &t.rows)
        .filter_map(|r| r.sme_id.value().copied())
        .collect();
    let has_sme = mztab.sme.is_some();
    let ctx = SmfCtx {
        cols,
        positions: Positions::of(&table.header),
        sme_ids,
        has_sme,
        check_dangling: has_sme || rules == RuleSet::V2_0,
        rules,
    };
    let header_len = table.header.columns.len();
    for (i, row) in table.rows.iter().enumerate() {
        let mut r = Rows {
            report,
            section: TableSection::Smf,
            header_len,
            row: i,
        };
        check_row(row, &ctx, &mut r);
    }
}

fn check_row(row: &SmfRow<'_>, ctx: &SmfCtx, r: &mut Rows<'_, '_, '_>) {
    let c = &ctx.cols;
    let smf_id = c.at(smf_col(SmfColumn::SmfId));
    let sme_id_refs = c.at(smf_col(SmfColumn::SmeIdRefs));
    let amb = c.at(smf_col(SmfColumn::SmeIdRefAmbiguityCode));
    let adduct = c.at(smf_col(SmfColumn::AdductIon));
    let exp_mz = c.at(smf_col(SmfColumn::ExpMassToCharge));
    let charge = c.at(smf_col(SmfColumn::Charge));
    r.not_null(&row.smf_id, smf_id, Severity::Error);
    r.not_null(&row.exp_mass_to_charge, exp_mz, Severity::Error);
    r.valid(&row.smf_id, smf_id);
    r.valid_list(&row.sme_id_refs, sme_id_refs);
    r.valid(&row.sme_id_ref_ambiguity_code, amb);
    r.valid(&row.adduct_ion, adduct);
    r.valid(&row.isotopomer, c.at(smf_col(SmfColumn::Isotopomer)));
    r.charge(&row.charge, charge);
    r.positive_mz(&row.exp_mass_to_charge, exp_mz);
    let rt_start_col = c.at(smf_col(SmfColumn::RetentionTimeInSecondsStart));
    let rt_end_col = c.at(smf_col(SmfColumn::RetentionTimeInSecondsEnd));
    for (cell, col) in [
        (
            &row.retention_time_in_seconds,
            c.at(smf_col(SmfColumn::RetentionTimeInSeconds)),
        ),
        (&row.retention_time_in_seconds_start, rt_start_col),
        (&row.retention_time_in_seconds_end, rt_end_col),
    ] {
        r.number(cell, col);
    }
    if let (Some(start), Some(end)) = (
        row.retention_time_in_seconds_start.value(),
        row.retention_time_in_seconds_end.value(),
    ) && start.cmp_decimal(end) == Some(core::cmp::Ordering::Greater)
    {
        r.add(Code::RetentionTimeRange, rt_start_col, Detail::None);
    }
    r.numbers(&row.abundance, &ctx.positions.numbers);
    r.opts(&row.opt, &ctx.positions.opt);
    r.adduct(&row.adduct_ion, adduct);
    if ctx.check_dangling {
        for id in refs(&row.sme_id_refs) {
            if !ctx.sme_ids.contains(&id) {
                r.add(Code::DanglingReference, sme_id_refs, label(id));
            }
        }
    }
    let ref_count = row.sme_id_refs.value().map_or(0, Vec::len);
    let several = ref_count > 1;
    if amb < r.header_len
        && row.sme_id_refs.invalid().is_none()
        && row.sme_id_ref_ambiguity_code.invalid().is_none()
        && several == row.sme_id_ref_ambiguity_code.is_null()
    {
        r.add(Code::AmbiguityCode, amb, Detail::None);
    }
    if ctx.rules == RuleSet::V2_1 && !ctx.has_sme && !row.sme_id_refs.is_null() {
        r.add(Code::CrossReference, sme_id_refs, Detail::None);
    }
}
