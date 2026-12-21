//! Small molecule summary (`SML`) row validation.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use super::row::{Positions, Rows, StableCols, duplicates, refs};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::diag::severity::Severity;
use crate::model::document::MzTab;
use crate::model::rows::SmlRow;
use crate::model::table::{SmfId, SmlColumn};
use crate::validate::label;
use crate::validate::report::Report;
use crate::value::cell::Cell;
use crate::value::text::Text;
use crate::vocab::profile::{Profile, ProhibitedProfile};
use crate::vocab::section::TableSection;
use crate::vocab::version::RuleSet;

type SmlCols = StableCols<13>;

const fn sml_col(c: SmlColumn) -> usize {
    c as usize
}

struct SmlCtx {
    cols: SmlCols,
    positions: Positions,
    smf_ids: BTreeSet<SmfId>,
    check_dangling: bool,
    default_scheme: bool,
    profile: Result<Profile, ProhibitedProfile>,
    rules: RuleSet,
}

pub(super) fn sml_rows(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    let Some(table) = &mztab.sml else { return };
    let cols = SmlCols::of(&table.header, sml_col);
    duplicates(
        report,
        TableSection::Sml,
        cols.at(sml_col(SmlColumn::SmlId)),
        table.rows.iter().map(|r| &r.sml_id),
    );
    let smf_ids = mztab
        .smf
        .iter()
        .flat_map(|t| &t.rows)
        .filter_map(|r| r.smf_id.value().copied())
        .collect();
    let default_scheme = mztab
        .metadata
        .small_molecule_identification_reliability
        .as_ref()
        .is_none_or(Cell::is_null);
    let profile = mztab.inferred_profile();
    let check_dangling = mztab.smf.is_some() || rules == RuleSet::V2_0 || profile.is_err();
    let ctx = SmlCtx {
        cols,
        positions: Positions::of(&table.header),
        smf_ids,
        check_dangling,
        default_scheme,
        profile,
        rules,
    };
    let header_len = table.header.columns.len();
    for (i, row) in table.rows.iter().enumerate() {
        let mut r = Rows {
            report,
            section: TableSection::Sml,
            header_len,
            row: i,
        };
        check_row(row, &ctx, &mut r);
    }
}

fn check_row(row: &SmlRow<'_>, ctx: &SmlCtx, r: &mut Rows<'_, '_, '_>) {
    let c = &ctx.cols;
    let sml_id = c.at(sml_col(SmlColumn::SmlId));
    let smf_id_refs = c.at(sml_col(SmlColumn::SmfIdRefs));
    let best_conf_val = c.at(sml_col(SmlColumn::BestIdConfidenceValue));
    r.not_null(&row.sml_id, sml_id, Severity::Error);
    // DECISIONS D-012: nullable in practice, `recommended` in the schema.
    r.not_null(&row.best_id_confidence_value, best_conf_val, Severity::Info);
    r.valid(&row.sml_id, sml_id);
    r.valid_list(&row.smf_id_refs, smf_id_refs);
    for (cell, col) in [
        (&row.database_identifier, SmlColumn::DatabaseIdentifier),
        (&row.chemical_formula, SmlColumn::ChemicalFormula),
        (&row.smiles, SmlColumn::Smiles),
        (&row.inchi, SmlColumn::Inchi),
        (&row.chemical_name, SmlColumn::ChemicalName),
        (&row.uri, SmlColumn::Uri),
        (&row.adduct_ions, SmlColumn::AdductIons),
    ] {
        r.valid_list(cell, c.at(sml_col(col)));
    }
    check_masses_and_conf(row, ctx, r);
    check_list_lengths(row, c, r);
    check_reliability_and_refs(row, ctx, r);
}

fn check_list_lengths(row: &SmlRow<'_>, c: &SmlCols, r: &mut Rows<'_, '_, '_>) {
    let cols = [
        (
            row.chemical_formula.value().map(Vec::len),
            SmlColumn::ChemicalFormula,
        ),
        (row.smiles.value().map(Vec::len), SmlColumn::Smiles),
        (row.inchi.value().map(Vec::len), SmlColumn::Inchi),
        (
            row.chemical_name.value().map(Vec::len),
            SmlColumn::ChemicalName,
        ),
        (row.uri.value().map(Vec::len), SmlColumn::Uri),
        (
            row.theoretical_neutral_mass.value().map(Vec::len),
            SmlColumn::TheoreticalNeutralMass,
        ),
    ];
    let expected = match &row.database_identifier {
        Cell::Value(items) => items.len(),
        Cell::Null => match cols.iter().find_map(|(len, _)| *len) {
            Some(first) => first,
            None => return,
        },
        Cell::Invalid(_) => return,
    };
    for (len, col) in cols {
        if let Some(found) = len
            && found != expected
        {
            r.add(
                Code::SmlListLength,
                c.at(sml_col(col)),
                label(alloc::format!("{found} items, expected {expected}")),
            );
        }
    }
}

fn check_masses_and_conf(row: &SmlRow<'_>, ctx: &SmlCtx, r: &mut Rows<'_, '_, '_>) {
    let c = &ctx.cols;
    let adducts = c.at(sml_col(SmlColumn::AdductIons));
    r.decimal_list(
        &row.theoretical_neutral_mass,
        c.at(sml_col(SmlColumn::TheoreticalNeutralMass)),
    );
    r.valid(&row.reliability, c.at(sml_col(SmlColumn::Reliability)));
    r.valid(
        &row.best_id_confidence_measure,
        c.at(sml_col(SmlColumn::BestIdConfidenceMeasure)),
    );
    r.number(
        &row.best_id_confidence_value,
        c.at(sml_col(SmlColumn::BestIdConfidenceValue)),
    );
    r.numbers(&row.abundance, &ctx.positions.numbers);
    r.opts(&row.opt, &ctx.positions.opt);
    for item in row.adduct_ions.value().into_iter().flatten() {
        r.adduct(item, adducts);
    }
}

fn check_reliability_and_refs(row: &SmlRow<'_>, ctx: &SmlCtx, r: &mut Rows<'_, '_, '_>) {
    let c = &ctx.cols;
    let rel = c.at(sml_col(SmlColumn::Reliability));
    let smf_refs = c.at(sml_col(SmlColumn::SmfIdRefs));
    // DECISIONS D-015: a null reliability is a warning; a value outside
    // 1-4 is an error only under the default scheme.
    if row.reliability.is_null() && rel < r.header_len {
        r.add(Code::ReliabilityMissing, rel, Detail::None);
    }
    let level = row.reliability.value().map(Text::as_str);
    if ctx.default_scheme && level.is_some_and(|l| !matches!(l, "1" | "2" | "3" | "4")) {
        r.add(Code::ReliabilityValue, rel, Detail::None);
    }
    if ctx.check_dangling {
        for id in refs(&row.smf_id_refs) {
            if !ctx.smf_ids.contains(&id) {
                r.add(Code::DanglingReference, smf_refs, label(id));
            }
        }
    }
    if ctx.rules == RuleSet::V2_1 {
        let has_valid_ref = refs(&row.smf_id_refs).next().is_some();
        let breaks = match ctx.profile {
            Ok(Profile::MS) => !row.smf_id_refs.is_null(),
            Ok(Profile::MSF | Profile::MSFE) => !has_valid_ref,
            _ => false,
        };
        if breaks {
            r.add(Code::CrossReference, smf_refs, Detail::None);
        }
    }
}
