//! Small molecule evidence (`SME`) row validation.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::row::{Positions, Rows, StableCols, duplicates, refs};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::diag::severity::Severity;
use crate::id::MsRunId;
use crate::model::document::MzTab;
use crate::model::rows::SmeRow;
use crate::model::table::{SmeColumn, SmeId};
use crate::param::Param;
use crate::validate::label;
use crate::validate::patterns::{is_uri, native_id_ok};
use crate::validate::report::{Report, Site};
use crate::value::cell::Cell;
use crate::vocab::section::TableSection;
use crate::vocab::version::RuleSet;

type SmeCols = StableCols<17>;

const fn sme_col(c: SmeColumn) -> usize {
    c as usize
}

struct SmeCtx<'a> {
    run_formats: BTreeMap<MsRunId, (Option<&'a str>, Option<&'a str>)>,
    cols: SmeCols,
    positions: Positions,
    referenced: BTreeSet<SmeId>,
    must_be_referenced: bool,
}

fn cv_accession<'a>(field: &'a crate::model::Field<'a, Param<'a>>) -> Option<&'a str> {
    match field.as_ref().and_then(Cell::value) {
        Some(Param::Cv { accession, .. }) => Some(accession.as_str()),
        _ => None,
    }
}

pub(super) fn sme_rows(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    let Some(table) = &mztab.sme else { return };
    let cols = SmeCols::of(&table.header, sme_col);
    duplicates(
        report,
        TableSection::Sme,
        cols.at(sme_col(SmeColumn::SmeId)),
        table.rows.iter().map(|r| &r.sme_id),
    );
    let must_be_referenced = rules == RuleSet::V2_1 && mztab.smf.is_some();
    let referenced = if must_be_referenced {
        mztab
            .smf
            .iter()
            .flat_map(|t| &t.rows)
            .flat_map(|row| refs(&row.sme_id_refs))
            .collect()
    } else {
        BTreeSet::new()
    };
    let run_formats = mztab
        .metadata
        .ms_run
        .iter()
        .map(|(id, run)| {
            (
                id,
                (cv_accession(&run.id_format), cv_accession(&run.format)),
            )
        })
        .collect();
    let ctx = SmeCtx {
        run_formats,
        cols,
        positions: Positions::of(&table.header),
        referenced,
        must_be_referenced,
    };
    let header_len = table.header.columns.len();
    for (i, row) in table.rows.iter().enumerate() {
        let mut r = Rows {
            report,
            section: TableSection::Sme,
            header_len,
            row: i,
        };
        check_row(row, &ctx, &mut r);
    }
}

fn check_row(row: &SmeRow<'_>, ctx: &SmeCtx<'_>, r: &mut Rows<'_, '_, '_>) {
    let c = &ctx.cols;
    let sme_id = c.at(sme_col(SmeColumn::SmeId));
    let spectra_ref = c.at(sme_col(SmeColumn::SpectraRef));
    check_nulls_and_valid(row, c, r);
    let mut dangling = Vec::new();
    for spectrum in row
        .spectra_ref
        .value()
        .into_iter()
        .flatten()
        .filter_map(Cell::value)
    {
        match ctx.run_formats.get(&spectrum.ms_run) {
            None => dangling.push(spectrum.ms_run),
            Some(&(Some(accession), file_format)) => {
                if let Some(ref_text) = &spectrum.reference
                    && native_id_ok(accession, file_format, ref_text.as_str()) == Some(false)
                {
                    // A MUST since 2.1; table 1 of 2.0 says "should".
                    let severity = match r.report.rule_set {
                        RuleSet::V2_0 => Severity::Warning,
                        RuleSet::V2_1 => Severity::Error,
                    };
                    r.report.add_at(
                        Code::SpectraRefFormat,
                        severity,
                        Site::Cell(r.section, r.row, spectra_ref),
                        label(alloc::format!("{} ({accession})", ref_text.as_str())),
                    );
                }
            }
            Some(&(None, _)) => {}
        }
    }
    if row.uri.value().is_some_and(|u| !is_uri(u.as_str())) {
        r.add(Code::Uri, c.at(sme_col(SmeColumn::Uri)), Detail::None);
    }
    r.charge(&row.charge, c.at(sme_col(SmeColumn::Charge)));
    let rank = c.at(sme_col(SmeColumn::Rank));
    r.valid(&row.rank, rank);
    if row.rank.value() == Some(&0) {
        r.add(Code::RankZero, rank, Detail::None);
    }
    r.positive_mz(
        &row.exp_mass_to_charge,
        c.at(sme_col(SmeColumn::ExpMassToCharge)),
    );
    r.positive_mz(
        &row.theoretical_mass_to_charge,
        c.at(sme_col(SmeColumn::TheoreticalMassToCharge)),
    );
    r.valid_list(&row.spectra_ref, spectra_ref);
    r.numbers(&row.id_confidence, &ctx.positions.numbers);
    r.opts(&row.opt, &ctx.positions.opt);
    r.adduct(&row.adduct_ion, c.at(sme_col(SmeColumn::AdductIon)));
    for run in dangling {
        r.add(Code::DanglingReference, spectra_ref, label(run));
    }
    // Every SME row MUST be referenced by an SMF row (profiles with
    // features and evidence).
    if ctx.must_be_referenced
        && row
            .sme_id
            .value()
            .is_some_and(|id| !ctx.referenced.contains(id))
    {
        r.add(Code::CrossReference, sme_id, Detail::None);
    }
}

fn check_nulls_and_valid(row: &SmeRow<'_>, c: &SmeCols, r: &mut Rows<'_, '_, '_>) {
    let sme_id = c.at(sme_col(SmeColumn::SmeId));
    let error = Severity::Error;
    r.not_null(&row.sme_id, sme_id, error);
    r.not_null(
        &row.evidence_input_id,
        c.at(sme_col(SmeColumn::EvidenceInputId)),
        error,
    );
    r.not_null(
        &row.exp_mass_to_charge,
        c.at(sme_col(SmeColumn::ExpMassToCharge)),
        error,
    );
    r.not_null(&row.charge, c.at(sme_col(SmeColumn::Charge)), error);
    r.not_null(
        &row.theoretical_mass_to_charge,
        c.at(sme_col(SmeColumn::TheoreticalMassToCharge)),
        error,
    );
    r.not_null(
        &row.spectra_ref,
        c.at(sme_col(SmeColumn::SpectraRef)),
        error,
    );
    r.not_null(
        &row.identification_method,
        c.at(sme_col(SmeColumn::IdentificationMethod)),
        error,
    );
    r.not_null(&row.ms_level, c.at(sme_col(SmeColumn::MsLevel)), error);
    r.not_null(&row.rank, c.at(sme_col(SmeColumn::Rank)), error);
    r.valid(&row.sme_id, sme_id);
    for (cell, col) in [
        (&row.evidence_input_id, SmeColumn::EvidenceInputId),
        (&row.database_identifier, SmeColumn::DatabaseIdentifier),
        (&row.chemical_formula, SmeColumn::ChemicalFormula),
        (&row.smiles, SmeColumn::Smiles),
        (&row.inchi, SmeColumn::Inchi),
        (&row.chemical_name, SmeColumn::ChemicalName),
        (&row.uri, SmeColumn::Uri),
        (&row.adduct_ion, SmeColumn::AdductIon),
    ] {
        r.valid(cell, c.at(sme_col(col)));
    }
    for (cell, col) in [
        (&row.derivatized_form, SmeColumn::DerivatizedForm),
        (&row.identification_method, SmeColumn::IdentificationMethod),
        (&row.ms_level, SmeColumn::MsLevel),
    ] {
        r.valid(cell, c.at(sme_col(col)));
    }
}
