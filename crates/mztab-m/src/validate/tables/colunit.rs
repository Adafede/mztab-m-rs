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
use crate::vocab::version::RuleSet;

/// `colunit-*` entries name non-abundance columns of their table.
pub(super) fn check(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    let m = &mztab.metadata;
    check_table(
        rules,
        MtdKey::ColunitSmallMolecule,
        &m.colunit_small_molecule,
        mztab.sml.as_ref(),
        false,
        report,
    );
    check_table(
        rules,
        MtdKey::ColunitSmallMoleculeFeature,
        &m.colunit_small_molecule_feature,
        mztab.smf.as_ref(),
        false,
        report,
    );
    check_table(
        rules,
        MtdKey::ColunitSmallMoleculeEvidence,
        &m.colunit_small_molecule_evidence,
        mztab.sme.as_ref(),
        true,
        report,
    );
}

fn check_table<S: core::fmt::Display, R>(
    rules: RuleSet,
    key: MtdKey,
    units: &[Cell<'_, ColUnit<'_>>],
    table: Option<&Table<'_, S, R>>,
    allow_abundance: bool,
    report: &mut Report<'_, '_>,
) {
    if !units.iter().any(|c| !c.is_null()) {
        return;
    }
    let Some(table) = table else {
        if rules == RuleSet::V2_1 {
            report.add(Code::ProfileField, Site::Key(key), Detail::Key(key));
        }
        return;
    };
    let columns: BTreeSet<alloc::string::String> = table
        .header
        .columns
        .iter()
        .filter(|col| allow_abundance || !matches!(col, Column::Abundance(_)))
        .map(ToString::to_string)
        .collect();
    for (nth, unit) in units.iter().enumerate() {
        let Some(ColUnit { column, .. }) = unit.value() else {
            continue;
        };
        if !columns.contains(column.as_str()) {
            report.add(Code::ColunitColumn, Site::Nth(key, nth), label(column));
        }
    }
}
