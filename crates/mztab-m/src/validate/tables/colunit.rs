//! `colunit-*` validation against table headers.

use alloc::collections::BTreeSet;
use alloc::string::ToString;

use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::meta::key::MtdKey;
use crate::model::colunit::ColUnit;
use crate::model::document::MzTab;
use crate::model::table::{Column, Table};
use crate::validate::label;
use crate::validate::report::{Report, Site};
use crate::value::cell::Cell;
use crate::vocab::section::TableSection;
use crate::vocab::version::RuleSet;

/// `colunit-*` entries name non-abundance columns of their table.
pub(super) fn check(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    let m = &mztab.metadata;
    check_table(
        mztab,
        TableSection::Sml,
        rules,
        MtdKey::ColunitSmallMolecule,
        &m.colunit_small_molecule,
        report,
    );
    check_table(
        mztab,
        TableSection::Smf,
        rules,
        MtdKey::ColunitSmallMoleculeFeature,
        &m.colunit_small_molecule_feature,
        report,
    );
    check_table(
        mztab,
        TableSection::Sme,
        rules,
        MtdKey::ColunitSmallMoleculeEvidence,
        &m.colunit_small_molecule_evidence,
        report,
    );
}

fn non_abundance_columns<S: core::fmt::Display, R>(
    table: &Table<'_, S, R>,
) -> BTreeSet<alloc::string::String> {
    table
        .header
        .columns
        .iter()
        .filter(|col| !matches!(col, Column::Abundance(_)))
        .map(ToString::to_string)
        .collect()
}

fn table_columns(
    mztab: &MzTab<'_>,
    section: TableSection,
) -> Option<BTreeSet<alloc::string::String>> {
    match section {
        TableSection::Sml => mztab.sml.as_ref().map(non_abundance_columns),
        TableSection::Smf => mztab.smf.as_ref().map(non_abundance_columns),
        TableSection::Sme => mztab
            .sme
            .as_ref()
            .map(|t| t.header.columns.iter().map(ToString::to_string).collect()),
    }
}

fn check_table(
    mztab: &MzTab<'_>,
    section: TableSection,
    rules: RuleSet,
    key: MtdKey,
    units: &[Cell<'_, ColUnit<'_>>],
    report: &mut Report<'_, '_>,
) {
    if !units.iter().any(|c| !c.is_null()) {
        return;
    }
    let Some(columns) = table_columns(mztab, section) else {
        if rules == RuleSet::V2_1 {
            report.add(Code::ProfileField, Site::Key(key), Detail::Key(key));
        }
        return;
    };
    for (nth, unit) in units.iter().enumerate() {
        let Some(ColUnit { column, .. }) = unit.value() else {
            continue;
        };
        if !columns.contains(column.as_str()) {
            report.add(Code::ColunitColumn, Site::Nth(key, nth), label(column));
        }
    }
}
