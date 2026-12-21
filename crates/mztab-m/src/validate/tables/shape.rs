//! Table header shape checks: emptiness, mandatory columns, canonical order,
//! `opt_` placement, and metadata cross-references.

use alloc::collections::BTreeSet;
use alloc::vec::Vec;

use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::diag::severity::Severity;
use crate::id::IdConfidenceMeasureId;
use crate::model::document::MzTab;
use crate::model::table::{AbundanceColumn, Column, OptTarget, SmeColumn, Table};
use crate::validate::label;
use crate::validate::report::{Report, Site};
use crate::vocab::profile::Profile;
use crate::vocab::section::TableSection;
use crate::vocab::version::RuleSet;

// SME: id_confidence_measure[*] goes after `ms_level`, before `rank`.
const ID_CONFIDENCE_RANK: usize = (SmeColumn::MsLevel as usize) * 10 + 5;

/// A header column without its table's stable-column type.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// A stable column, by canonical rank.
    Stable(usize),
    Abundance(AbundanceColumn),
    IdConfidence(IdConfidenceMeasureId),
    Opt(OptTarget),
    Unknown,
}

impl Kind {
    /// The canonical rank, for order checks; `None` for columns whose place
    /// is not specified (`opt_`, unknown).
    const fn rank(self) -> Option<usize> {
        match self {
            Self::Stable(rank) => Some(rank),
            Self::Abundance(AbundanceColumn::Assay(_)) => Some(1000),
            Self::Abundance(AbundanceColumn::StudyVariable(_)) => Some(1001),
            Self::Abundance(AbundanceColumn::VariationStudyVariable(_)) => Some(1002),
            // SME: after `ms_level`, before `rank` (field reference order).
            Self::IdConfidence(_) => Some(ID_CONFIDENCE_RANK),
            Self::Opt(_) | Self::Unknown => None,
        }
    }
}

struct ShapeCtx<'r, 'a> {
    mztab: &'r MzTab<'a>,
    declared: Option<Profile>,
    section: TableSection,
    empty: bool,
}

/// Columns: emptiness, mandatory columns, order, `opt_` position, and
/// references from column names to metadata.
pub(super) fn table_shape<S: Copy + Ord + core::fmt::Display, R>(
    mztab: &MzTab<'_>,
    declared: Option<Profile>,
    section: TableSection,
    table: &Table<'_, S, R>,
    stable: &[S],
    report: &mut Report<'_, '_>,
) {
    let mut seen_stable = 0_u32;
    let mut header_kinds = Vec::with_capacity(table.header.columns.len());
    for column in &table.header.columns {
        let kind = match column {
            Column::Stable(s) => {
                let pos = stable.iter().position(|x| x == s).unwrap_or(stable.len());
                seen_stable |= u32::try_from(pos)
                    .ok()
                    .and_then(|p| 1_u32.checked_shl(p))
                    .unwrap_or(0);
                Kind::Stable(pos * 10)
            }
            Column::Abundance(a) => Kind::Abundance(*a),
            Column::IdConfidence(i) => Kind::IdConfidence(*i),
            Column::Opt(o) => Kind::Opt(o.target),
            Column::Unknown(_) => Kind::Unknown,
        };
        header_kinds.push(kind);
    }
    for (pos, s) in stable.iter().enumerate() {
        let bit = u32::try_from(pos)
            .ok()
            .and_then(|p| 1_u32.checked_shl(p))
            .unwrap_or(0);
        if seen_stable & bit == 0 {
            report.add(Code::MissingColumn, Site::Header(section), label(s));
        }
    }
    let ctx = ShapeCtx {
        mztab,
        declared,
        section,
        empty: table.rows.is_empty(),
    };
    check_shape(&ctx, &header_kinds, report);
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ExpectedKind {
    Abundance(AbundanceColumn),
    IdConfidence(IdConfidenceMeasureId),
}

fn check_shape(ctx: &ShapeCtx<'_, '_>, header_kinds: &[Kind], report: &mut Report<'_, '_>) {
    if report.rule_set == RuleSet::V2_1 && ctx.empty {
        // DECISIONS D-019: an error when the profile is declared, a
        // warning when it is inferred.
        let severity = if ctx.declared.is_some() {
            Severity::Error
        } else {
            Severity::Warning
        };
        report.add_at(
            Code::EmptyTable,
            severity,
            Site::Header(ctx.section),
            Detail::None,
        );
    }
    let present: BTreeSet<ExpectedKind> = header_kinds
        .iter()
        .filter_map(|k| match *k {
            Kind::Abundance(a) => Some(ExpectedKind::Abundance(a)),
            Kind::IdConfidence(i) => Some(ExpectedKind::IdConfidence(i)),
            _ => None,
        })
        .collect();
    report_missing_expected(ctx.mztab, ctx.section, &present, report);
    check_order_and_refs(ctx, header_kinds, report);
}

fn report_missing_expected(
    mztab: &MzTab<'_>,
    section: TableSection,
    present: &BTreeSet<ExpectedKind>,
    report: &mut Report<'_, '_>,
) {
    let m = &mztab.metadata;
    let mut check = |kind: ExpectedKind, make_label: &dyn Fn() -> Detail| {
        if !present.contains(&kind) {
            report.add(Code::MissingColumn, Site::Header(section), make_label());
        }
    };
    if matches!(section, TableSection::Sml | TableSection::Smf) {
        for id in m.assay.keys() {
            let col = AbundanceColumn::Assay(id);
            check(ExpectedKind::Abundance(col), &|| label(col));
        }
    }
    if section == TableSection::Sml {
        for id in m.study_variable.keys() {
            let col = AbundanceColumn::StudyVariable(id);
            check(ExpectedKind::Abundance(col), &|| label(col));
        }
        for id in m.study_variable.keys() {
            let col = AbundanceColumn::VariationStudyVariable(id);
            check(ExpectedKind::Abundance(col), &|| label(col));
        }
    }
    if section == TableSection::Sme {
        for id in m.id_confidence_measure.keys() {
            check(ExpectedKind::IdConfidence(id), &|| label(id));
        }
    }
}

const fn is_wrong_section(kind: Kind, section: TableSection) -> bool {
    match kind {
        Kind::Abundance(AbundanceColumn::Assay(_)) => {
            !matches!(section, TableSection::Sml | TableSection::Smf)
        }
        Kind::Abundance(
            AbundanceColumn::StudyVariable(_) | AbundanceColumn::VariationStudyVariable(_),
        ) => !matches!(section, TableSection::Sml),
        Kind::IdConfidence(_) => !matches!(section, TableSection::Sme),
        _ => false,
    }
}

fn is_dangling_ref(kind: Kind, m: &crate::model::metadata::Metadata<'_>) -> bool {
    match kind {
        Kind::Abundance(AbundanceColumn::Assay(id)) | Kind::Opt(OptTarget::Assay(id)) => {
            !m.assay.contains_key(id)
        }
        Kind::Abundance(
            AbundanceColumn::StudyVariable(id) | AbundanceColumn::VariationStudyVariable(id),
        )
        | Kind::Opt(OptTarget::StudyVariable(id)) => !m.study_variable.contains_key(id),
        Kind::IdConfidence(id) => !m.id_confidence_measure.contains_key(id),
        Kind::Opt(OptTarget::MsRun(id)) => !m.ms_run.contains_key(id),
        Kind::Opt(OptTarget::Global) | Kind::Stable(_) | Kind::Unknown => false,
    }
}

fn check_order_and_refs(
    ctx: &ShapeCtx<'_, '_>,
    header_kinds: &[Kind],
    report: &mut Report<'_, '_>,
) {
    let m = &ctx.mztab.metadata;
    let mut highest = None;
    let mut out_of_order = false;
    let mut first_opt: Option<usize> = None;
    let mut opt_misplaced = false;
    for (i, &kind) in header_kinds.iter().enumerate() {
        if is_wrong_section(kind, ctx.section) {
            report.add(
                Code::UnknownColumn,
                Site::Column(ctx.section, i),
                Detail::None,
            );
        }
        if let Some(r) = kind.rank() {
            if highest.is_some_and(|h| r < h) && !out_of_order {
                out_of_order = true;
                report.add(
                    Code::ColumnOrder,
                    Site::Column(ctx.section, i),
                    Detail::None,
                );
            }
            highest = highest.max(Some(r));
            if let Some(opt_at) = first_opt
                && !opt_misplaced
            {
                opt_misplaced = true;
                report.add(
                    Code::OptColumnPosition,
                    Site::Column(ctx.section, opt_at),
                    Detail::None,
                );
            }
        }
        if matches!(kind, Kind::Opt(_)) {
            first_opt.get_or_insert(i);
        }
        if is_dangling_ref(kind, m) {
            report.add(
                Code::DanglingReference,
                Site::Column(ctx.section, i),
                Detail::None,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use crate::model::table::SmeColumn;

    #[test]
    fn id_confidence_rank_matches_ms_level_position() {
        assert_eq!(
            SmeColumn::ALL.get(SmeColumn::MsLevel as usize),
            Some(&SmeColumn::MsLevel)
        );
    }
}
