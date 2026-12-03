//! Pre-flight table validation and direct streaming JSON row serialization.

use alloc::collections::BTreeSet;
use alloc::string::ToString as _;
use alloc::vec::Vec;
use core::fmt;

use super::emit::{JsonWriter, ListItemCheck, check_opt_invalid, check_raw};
use super::meta::{assay_is_active, check_list_cell, sv_is_active};
use super::unwritable;
use crate::id::{AssayId, IdConfidenceMeasureId, StudyVariableId};
use crate::model::document::MzTab;
use crate::model::metadata::Metadata;
use crate::model::rows::{SmeRow, SmfRow, SmlRow};
use crate::model::table::{
    AbundanceColumn, Column, OptColumn, SmeColumn, SmfColumn, SmlColumn, Table,
};
use crate::value::cell::Cell;
use crate::value::decimal::Decimal;
use crate::value::text::{Raw, Text};
use crate::write::error::WriteError;

/// A row that can validate and stream its typed cells directly to JSON.
pub(super) trait JsonRow<'a> {
    type Column: Copy + Ord + fmt::Display;
    const HEADER_PREFIX: &'static str;
    const ROW_PREFIX: &'static str;

    fn stable_json_key(col: Self::Column) -> &'static str;
    fn standard_columns(meta: &Metadata<'_>) -> Vec<Column<'static, Self::Column>>;
    fn expected_array_ids(meta: &Metadata<'_>) -> Vec<(&'static str, Vec<u32>)>;
    fn classify_special(col: &Column<'_, Self::Column>) -> Option<(usize, u32)>;

    fn check_stable(&self, col: Self::Column, line: u32, ends_line: bool)
    -> Result<(), WriteError>;
    fn write_stable(&self, col: Self::Column, w: &mut JsonWriter<'_>);

    fn numbers(&self) -> &[Cell<'a, Decimal<'a>>];
    fn opt(&self) -> &[Cell<'a, Text<'a>>];
    fn extra(&self) -> &[Raw<'a>];
}

impl<'a> JsonRow<'a> for SmlRow<'a> {
    type Column = SmlColumn;
    const HEADER_PREFIX: &'static str = "SMH";
    const ROW_PREFIX: &'static str = "SML";

    fn stable_json_key(col: SmlColumn) -> &'static str {
        match col {
            SmlColumn::SmlId => "sml_id",
            SmlColumn::SmfIdRefs => "smf_id_refs",
            SmlColumn::DatabaseIdentifier => "database_identifier",
            SmlColumn::ChemicalFormula => "chemical_formula",
            SmlColumn::Smiles => "smiles",
            SmlColumn::Inchi => "inchi",
            SmlColumn::ChemicalName => "chemical_name",
            SmlColumn::Uri => "uri",
            SmlColumn::TheoreticalNeutralMass => "theoretical_neutral_mass",
            SmlColumn::AdductIons => "adduct_ions",
            SmlColumn::Reliability => "reliability",
            SmlColumn::BestIdConfidenceMeasure => "best_id_confidence_measure",
            SmlColumn::BestIdConfidenceValue => "best_id_confidence_value",
        }
    }

    fn standard_columns(meta: &Metadata<'_>) -> Vec<Column<'static, SmlColumn>> {
        let mut out: Vec<_> = SmlColumn::ALL.iter().copied().map(Column::Stable).collect();
        out.extend(
            active_assay_ids(meta)
                .into_iter()
                .map(|id| Column::Abundance(AbundanceColumn::Assay(id))),
        );
        let svs = active_sv_ids(meta);
        out.extend(
            svs.iter()
                .copied()
                .map(|id| Column::Abundance(AbundanceColumn::StudyVariable(id))),
        );
        out.extend(
            svs.into_iter()
                .map(|id| Column::Abundance(AbundanceColumn::VariationStudyVariable(id))),
        );
        out
    }

    fn expected_array_ids(meta: &Metadata<'_>) -> Vec<(&'static str, Vec<u32>)> {
        let svs: Vec<u32> = active_sv_ids(meta)
            .into_iter()
            .map(StudyVariableId::get)
            .collect();
        alloc::vec![
            (
                "abundance_assay",
                active_assay_ids(meta)
                    .into_iter()
                    .map(AssayId::get)
                    .collect(),
            ),
            ("abundance_study_variable", svs.clone()),
            ("abundance_variation_study_variable", svs),
        ]
    }

    fn classify_special(col: &Column<'_, SmlColumn>) -> Option<(usize, u32)> {
        match col {
            Column::Abundance(AbundanceColumn::Assay(id)) => Some((0, id.get())),
            Column::Abundance(AbundanceColumn::StudyVariable(id)) => Some((1, id.get())),
            Column::Abundance(AbundanceColumn::VariationStudyVariable(id)) => Some((2, id.get())),
            _ => None,
        }
    }

    fn check_stable(&self, col: SmlColumn, line: u32, ends: bool) -> Result<(), WriteError> {
        match col {
            SmlColumn::SmlId => check_opt_invalid(line, self.sml_id.invalid(), ends),
            SmlColumn::SmfIdRefs => check_list_cell(line, &self.smf_id_refs, false, ends, |_| {
                ListItemCheck::Clean
            }),
            SmlColumn::DatabaseIdentifier => check_text_list(line, &self.database_identifier, ends),
            SmlColumn::ChemicalFormula => check_text_list(line, &self.chemical_formula, ends),
            SmlColumn::Smiles => check_text_list(line, &self.smiles, ends),
            SmlColumn::Inchi => check_text_list(line, &self.inchi, ends),
            SmlColumn::ChemicalName => check_text_list(line, &self.chemical_name, ends),
            SmlColumn::Uri => check_text_list(line, &self.uri, ends),
            SmlColumn::TheoreticalNeutralMass => {
                check_list_cell(line, &self.theoretical_neutral_mass, false, ends, |_| {
                    ListItemCheck::Clean
                })
            }
            SmlColumn::AdductIons => check_text_list(line, &self.adduct_ions, ends),
            SmlColumn::Reliability => check_opt_invalid(line, self.reliability.invalid(), ends),
            SmlColumn::BestIdConfidenceMeasure => {
                check_opt_invalid(line, self.best_id_confidence_measure.invalid(), ends)
            }
            SmlColumn::BestIdConfidenceValue => {
                check_opt_invalid(line, self.best_id_confidence_value.invalid(), ends)
            }
        }
    }

    fn write_stable(&self, col: SmlColumn, w: &mut JsonWriter<'_>) {
        match col {
            SmlColumn::SmlId => w.cell_int(
                self.sml_id.value().map(|v| v as &dyn fmt::Display),
                self.sml_id.invalid(),
            ),
            SmlColumn::SmfIdRefs => write_row_id_refs(w, &self.smf_id_refs, |id| id.0),
            SmlColumn::DatabaseIdentifier => w.cell_list_text(&self.database_identifier),
            SmlColumn::ChemicalFormula => w.cell_list_text(&self.chemical_formula),
            SmlColumn::Smiles => w.cell_list_text(&self.smiles),
            SmlColumn::Inchi => w.cell_list_text(&self.inchi),
            SmlColumn::ChemicalName => w.cell_list_text(&self.chemical_name),
            SmlColumn::Uri => w.cell_list_text(&self.uri),
            SmlColumn::TheoreticalNeutralMass => {
                w.cell_list_decimal(&self.theoretical_neutral_mass);
            }
            SmlColumn::AdductIons => w.cell_list_text(&self.adduct_ions),
            SmlColumn::Reliability => w.cell_text(&self.reliability),
            SmlColumn::BestIdConfidenceMeasure => w.cell_param(&self.best_id_confidence_measure),
            SmlColumn::BestIdConfidenceValue => w.cell_decimal(&self.best_id_confidence_value),
        }
    }

    fn numbers(&self) -> &[Cell<'a, Decimal<'a>>] {
        &self.abundance
    }

    fn opt(&self) -> &[Cell<'a, Text<'a>>] {
        &self.opt
    }

    fn extra(&self) -> &[Raw<'a>] {
        &self.extra
    }
}

impl<'a> JsonRow<'a> for SmfRow<'a> {
    type Column = SmfColumn;
    const HEADER_PREFIX: &'static str = "SFH";
    const ROW_PREFIX: &'static str = "SMF";

    fn stable_json_key(col: SmfColumn) -> &'static str {
        match col {
            SmfColumn::SmfId => "smf_id",
            SmfColumn::SmeIdRefs => "sme_id_refs",
            SmfColumn::SmeIdRefAmbiguityCode => "sme_id_ref_ambiguity_code",
            SmfColumn::AdductIon => "adduct_ion",
            SmfColumn::Isotopomer => "isotopomer",
            SmfColumn::ExpMassToCharge => "exp_mass_to_charge",
            SmfColumn::Charge => "charge",
            SmfColumn::RetentionTimeInSeconds => "retention_time_in_seconds",
            SmfColumn::RetentionTimeInSecondsStart => "retention_time_in_seconds_start",
            SmfColumn::RetentionTimeInSecondsEnd => "retention_time_in_seconds_end",
        }
    }

    fn standard_columns(meta: &Metadata<'_>) -> Vec<Column<'static, SmfColumn>> {
        let mut out: Vec<_> = SmfColumn::ALL.iter().copied().map(Column::Stable).collect();
        out.extend(
            active_assay_ids(meta)
                .into_iter()
                .map(|id| Column::Abundance(AbundanceColumn::Assay(id))),
        );
        out
    }

    fn expected_array_ids(meta: &Metadata<'_>) -> Vec<(&'static str, Vec<u32>)> {
        alloc::vec![(
            "abundance_assay",
            active_assay_ids(meta)
                .into_iter()
                .map(AssayId::get)
                .collect(),
        )]
    }

    fn classify_special(col: &Column<'_, SmfColumn>) -> Option<(usize, u32)> {
        match col {
            Column::Abundance(AbundanceColumn::Assay(id)) => Some((0, id.get())),
            _ => None,
        }
    }

    fn check_stable(&self, col: SmfColumn, line: u32, ends: bool) -> Result<(), WriteError> {
        match col {
            SmfColumn::SmfId => check_opt_invalid(line, self.smf_id.invalid(), ends),
            SmfColumn::SmeIdRefs => check_list_cell(line, &self.sme_id_refs, false, ends, |_| {
                ListItemCheck::Clean
            }),
            SmfColumn::SmeIdRefAmbiguityCode => {
                check_opt_invalid(line, self.sme_id_ref_ambiguity_code.invalid(), ends)
            }
            SmfColumn::AdductIon => check_opt_invalid(line, self.adduct_ion.invalid(), ends),
            SmfColumn::Isotopomer => check_opt_invalid(line, self.isotopomer.invalid(), ends),
            SmfColumn::ExpMassToCharge => {
                check_opt_invalid(line, self.exp_mass_to_charge.invalid(), ends)
            }
            SmfColumn::Charge => check_opt_invalid(line, self.charge.invalid(), ends),
            SmfColumn::RetentionTimeInSeconds => {
                check_opt_invalid(line, self.retention_time_in_seconds.invalid(), ends)
            }
            SmfColumn::RetentionTimeInSecondsStart => {
                check_opt_invalid(line, self.retention_time_in_seconds_start.invalid(), ends)
            }
            SmfColumn::RetentionTimeInSecondsEnd => {
                check_opt_invalid(line, self.retention_time_in_seconds_end.invalid(), ends)
            }
        }
    }

    fn write_stable(&self, col: SmfColumn, w: &mut JsonWriter<'_>) {
        match col {
            SmfColumn::SmfId => w.cell_int(
                self.smf_id.value().map(|v| v as &dyn fmt::Display),
                self.smf_id.invalid(),
            ),
            SmfColumn::SmeIdRefs => write_row_id_refs(w, &self.sme_id_refs, |id| id.0),
            SmfColumn::SmeIdRefAmbiguityCode => w.cell_int(
                self.sme_id_ref_ambiguity_code
                    .value()
                    .map(|v| v as &dyn fmt::Display),
                self.sme_id_ref_ambiguity_code.invalid(),
            ),
            SmfColumn::AdductIon => w.cell_text(&self.adduct_ion),
            SmfColumn::Isotopomer => w.cell_param(&self.isotopomer),
            SmfColumn::ExpMassToCharge => w.cell_decimal(&self.exp_mass_to_charge),
            SmfColumn::Charge => w.cell_int(
                self.charge.value().map(|v| v as &dyn fmt::Display),
                self.charge.invalid(),
            ),
            SmfColumn::RetentionTimeInSeconds => w.cell_decimal(&self.retention_time_in_seconds),
            SmfColumn::RetentionTimeInSecondsStart => {
                w.cell_decimal(&self.retention_time_in_seconds_start);
            }
            SmfColumn::RetentionTimeInSecondsEnd => {
                w.cell_decimal(&self.retention_time_in_seconds_end);
            }
        }
    }

    fn numbers(&self) -> &[Cell<'a, Decimal<'a>>] {
        &self.abundance
    }

    fn opt(&self) -> &[Cell<'a, Text<'a>>] {
        &self.opt
    }

    fn extra(&self) -> &[Raw<'a>] {
        &self.extra
    }
}

impl<'a> JsonRow<'a> for SmeRow<'a> {
    type Column = SmeColumn;
    const HEADER_PREFIX: &'static str = "SEH";
    const ROW_PREFIX: &'static str = "SME";

    fn stable_json_key(col: SmeColumn) -> &'static str {
        match col {
            SmeColumn::SmeId => "sme_id",
            SmeColumn::EvidenceInputId => "evidence_input_id",
            SmeColumn::DatabaseIdentifier => "database_identifier",
            SmeColumn::ChemicalFormula => "chemical_formula",
            SmeColumn::Smiles => "smiles",
            SmeColumn::Inchi => "inchi",
            SmeColumn::ChemicalName => "chemical_name",
            SmeColumn::Uri => "uri",
            SmeColumn::DerivatizedForm => "derivatized_form",
            SmeColumn::AdductIon => "adduct_ion",
            SmeColumn::ExpMassToCharge => "exp_mass_to_charge",
            SmeColumn::Charge => "charge",
            SmeColumn::TheoreticalMassToCharge => "theoretical_mass_to_charge",
            SmeColumn::SpectraRef => "spectra_ref",
            SmeColumn::IdentificationMethod => "identification_method",
            SmeColumn::MsLevel => "ms_level",
            SmeColumn::Rank => "rank",
        }
    }

    fn standard_columns(meta: &Metadata<'_>) -> Vec<Column<'static, SmeColumn>> {
        let mut out: Vec<_> = SmeColumn::ALL
            .iter()
            .take(SmeColumn::ALL.len() - 1)
            .copied()
            .map(Column::Stable)
            .collect();
        out.extend(meta.id_confidence_measure.keys().map(Column::IdConfidence));
        out.push(Column::Stable(SmeColumn::Rank));
        out
    }

    fn expected_array_ids(meta: &Metadata<'_>) -> Vec<(&'static str, Vec<u32>)> {
        alloc::vec![(
            "id_confidence_measure",
            meta.id_confidence_measure
                .keys()
                .map(IdConfidenceMeasureId::get)
                .collect(),
        )]
    }

    fn classify_special(col: &Column<'_, SmeColumn>) -> Option<(usize, u32)> {
        match col {
            Column::IdConfidence(id) => Some((0, id.get())),
            _ => None,
        }
    }

    fn check_stable(&self, col: SmeColumn, line: u32, ends: bool) -> Result<(), WriteError> {
        match col {
            SmeColumn::SmeId => check_opt_invalid(line, self.sme_id.invalid(), ends),
            SmeColumn::EvidenceInputId => {
                check_opt_invalid(line, self.evidence_input_id.invalid(), ends)
            }
            SmeColumn::DatabaseIdentifier => {
                check_opt_invalid(line, self.database_identifier.invalid(), ends)
            }
            SmeColumn::ChemicalFormula => {
                check_opt_invalid(line, self.chemical_formula.invalid(), ends)
            }
            SmeColumn::Smiles => check_opt_invalid(line, self.smiles.invalid(), ends),
            SmeColumn::Inchi => check_opt_invalid(line, self.inchi.invalid(), ends),
            SmeColumn::ChemicalName => check_opt_invalid(line, self.chemical_name.invalid(), ends),
            SmeColumn::Uri => check_opt_invalid(line, self.uri.invalid(), ends),
            SmeColumn::DerivatizedForm => {
                check_opt_invalid(line, self.derivatized_form.invalid(), ends)
            }
            SmeColumn::AdductIon => check_opt_invalid(line, self.adduct_ion.invalid(), ends),
            SmeColumn::ExpMassToCharge => {
                check_opt_invalid(line, self.exp_mass_to_charge.invalid(), ends)
            }
            SmeColumn::Charge => check_opt_invalid(line, self.charge.invalid(), ends),
            SmeColumn::TheoreticalMassToCharge => {
                check_opt_invalid(line, self.theoretical_mass_to_charge.invalid(), ends)
            }
            SmeColumn::SpectraRef => check_list_cell(line, &self.spectra_ref, false, ends, |sr| {
                sr.reference
                    .as_ref()
                    .map_or(ListItemCheck::Clean, |t| ListItemCheck::Text(t.as_str()))
            }),
            SmeColumn::IdentificationMethod => {
                check_opt_invalid(line, self.identification_method.invalid(), ends)
            }
            SmeColumn::MsLevel => check_opt_invalid(line, self.ms_level.invalid(), ends),
            SmeColumn::Rank => check_opt_invalid(line, self.rank.invalid(), ends),
        }
    }

    fn write_stable(&self, col: SmeColumn, w: &mut JsonWriter<'_>) {
        match col {
            SmeColumn::SmeId => w.cell_int(
                self.sme_id.value().map(|v| v as &dyn fmt::Display),
                self.sme_id.invalid(),
            ),
            SmeColumn::EvidenceInputId => w.cell_text(&self.evidence_input_id),
            SmeColumn::DatabaseIdentifier => w.cell_text(&self.database_identifier),
            SmeColumn::ChemicalFormula => w.cell_text(&self.chemical_formula),
            SmeColumn::Smiles => w.cell_text(&self.smiles),
            SmeColumn::Inchi => w.cell_text(&self.inchi),
            SmeColumn::ChemicalName => w.cell_text(&self.chemical_name),
            SmeColumn::Uri => w.cell_text(&self.uri),
            SmeColumn::DerivatizedForm => w.cell_param(&self.derivatized_form),
            SmeColumn::AdductIon => w.cell_text(&self.adduct_ion),
            SmeColumn::ExpMassToCharge => w.cell_decimal(&self.exp_mass_to_charge),
            SmeColumn::Charge => w.cell_int(
                self.charge.value().map(|v| v as &dyn fmt::Display),
                self.charge.invalid(),
            ),
            SmeColumn::TheoreticalMassToCharge => w.cell_decimal(&self.theoretical_mass_to_charge),
            SmeColumn::SpectraRef => w.cell_spectra_refs(&self.spectra_ref),
            SmeColumn::IdentificationMethod => w.cell_param(&self.identification_method),
            SmeColumn::MsLevel => w.cell_param(&self.ms_level),
            SmeColumn::Rank => w.cell_int(
                self.rank.value().map(|v| v as &dyn fmt::Display),
                self.rank.invalid(),
            ),
        }
    }

    fn numbers(&self) -> &[Cell<'a, Decimal<'a>>] {
        &self.id_confidence
    }

    fn opt(&self) -> &[Cell<'a, Text<'a>>] {
        &self.opt
    }

    fn extra(&self) -> &[Raw<'a>] {
        &self.extra
    }
}

fn write_row_id_refs<T>(
    w: &mut JsonWriter<'_>,
    cell: &Cell<'_, crate::model::List<'_, T>>,
    id: fn(&T) -> u32,
) {
    let ids: Option<Vec<_>> = cell.value().map(|list| {
        list.iter()
            .map(|c| match c {
                Cell::Null => None,
                Cell::Value(v) => Some(Ok(id(v))),
                Cell::Invalid(r) => Some(Err(r)),
            })
            .collect()
    });
    w.cell_list_int(cell.invalid(), ids.as_deref());
}

fn check_text_list<'a>(
    line: u32,
    cell: &'a Cell<'a, crate::model::List<'a, Text<'a>>>,
    ends_line: bool,
) -> Result<(), WriteError> {
    check_list_cell(line, cell, false, ends_line, |t| {
        ListItemCheck::Text(t.as_str())
    })
}

fn active_assay_ids(meta: &Metadata<'_>) -> Vec<AssayId> {
    meta.assay
        .iter()
        .filter(|(_, a)| assay_is_active(a))
        .map(|(id, _)| id)
        .collect()
}

fn active_sv_ids(meta: &Metadata<'_>) -> Vec<StudyVariableId> {
    meta.study_variable
        .iter()
        .filter(|(_, sv)| sv_is_active(sv))
        .map(|(id, _)| id)
        .collect()
}

enum SlotKind<S> {
    Stable(S),
    Number(usize),
    Opt(usize),
}

enum RowMember<'a, S> {
    Stable(&'static str, S),
    Array(&'static str, Vec<usize>),
    Opt(Vec<(&'a OptColumn<'a>, usize)>),
}

pub(super) struct TablePlan<'a, R: JsonRow<'a>> {
    members: Vec<RowMember<'a, R::Column>>,
    rows: &'a [R],
}

pub(super) struct TablesPlan<'a> {
    pub(super) sml: Option<TablePlan<'a, SmlRow<'a>>>,
    pub(super) smf: Option<TablePlan<'a, SmfRow<'a>>>,
    pub(super) sme: Option<TablePlan<'a, SmeRow<'a>>>,
}

pub(super) fn plan_tables<'a>(
    mztab: &'a MzTab<'a>,
    meta_lines: u32,
) -> Result<TablesPlan<'a>, WriteError> {
    let mut line = meta_lines;
    let mut anything = meta_lines > 0;
    let sml = mztab
        .sml
        .as_ref()
        .map(|t| plan_one(&mztab.metadata, t, &mut line, &mut anything))
        .transpose()?;
    let smf = mztab
        .smf
        .as_ref()
        .map(|t| plan_one(&mztab.metadata, t, &mut line, &mut anything))
        .transpose()?;
    let sme = mztab
        .sme
        .as_ref()
        .map(|t| plan_one(&mztab.metadata, t, &mut line, &mut anything))
        .transpose()?;
    Ok(TablesPlan { sml, smf, sme })
}

fn plan_one<'a, R: JsonRow<'a>>(
    meta: &Metadata<'_>,
    table: &'a Table<'a, R::Column, R>,
    line: &mut u32,
    anything: &mut bool,
) -> Result<TablePlan<'a, R>, WriteError> {
    if *anything {
        *line = line.saturating_add(1);
    }
    let header_line = line.saturating_add(1);
    let cols = &table.header.columns;
    let last_col = cols.len().saturating_sub(1);
    for (i, col) in cols.iter().enumerate() {
        if let Column::Unknown(raw) = col {
            check_raw(header_line, raw.as_str(), i == last_col)?;
        }
    }
    let mut seen = BTreeSet::new();
    for col in cols {
        if !seen.insert(col.to_string()) {
            return Err(unwritable(header_line, "header repeats a column"));
        }
    }
    let expected_arrays = R::expected_array_ids(meta);
    let mut found_arrays: Vec<Vec<u32>> = alloc::vec![Vec::new(); expected_arrays.len()];
    let mut slot_kinds = Vec::with_capacity(cols.len());
    let mut members: Vec<RowMember<'a, R::Column>> = Vec::new();
    let (mut number_slot, mut opt_slot) = (0_usize, 0_usize);
    for col in cols {
        match col {
            Column::Stable(s) => {
                slot_kinds.push(SlotKind::Stable(*s));
                members.push(RowMember::Stable(R::stable_json_key(*s), *s));
            }
            Column::Opt(opt) => {
                slot_kinds.push(SlotKind::Opt(opt_slot));
                if let Some(RowMember::Opt(items)) =
                    members.iter_mut().find(|m| matches!(m, RowMember::Opt(_)))
                {
                    items.push((opt, opt_slot));
                } else {
                    members.push(RowMember::Opt(Vec::from([(opt, opt_slot)])));
                }
                opt_slot += 1;
            }
            other => {
                let Some((array_idx, id)) = R::classify_special(other) else {
                    return Err(unwritable(header_line, "column has no JSON form"));
                };
                for (idx, slot) in found_arrays.iter_mut().enumerate() {
                    if idx == array_idx {
                        slot.push(id);
                    }
                }
                let json_key = expected_arrays.get(array_idx).map_or("", |(key, _)| *key);
                slot_kinds.push(SlotKind::Number(number_slot));
                if let Some(RowMember::Array(_, indices)) = members
                    .iter_mut()
                    .find(|m| matches!(m, RowMember::Array(k, _) if *k == json_key))
                {
                    indices.push(number_slot);
                } else {
                    members.push(RowMember::Array(json_key, Vec::from([number_slot])));
                }
                number_slot += 1;
            }
        }
    }
    for (found, (_, expected)) in found_arrays.iter().zip(&expected_arrays) {
        if !found.is_empty() && found.as_slice() != expected.as_slice() {
            return Err(unwritable(
                header_line,
                "abundance columns do not match the metadata ids one to one, in order",
            ));
        }
    }
    if table.rows.is_empty() && cols != &R::standard_columns(meta) {
        return Err(unwritable(
            header_line,
            "table without rows has a header other than the standard one",
        ));
    }
    check_rows(header_line, last_col, &slot_kinds, &table.rows)?;
    *line = header_line.saturating_add(u32::try_from(table.rows.len()).unwrap_or(u32::MAX));
    *anything = true;
    Ok(TablePlan {
        members,
        rows: &table.rows,
    })
}

fn check_indexed_cell<T>(
    row_line: u32,
    cells: &[Cell<'_, T>],
    idx: usize,
    ends: bool,
) -> Result<(), WriteError> {
    if let Some(cell) = cells.get(idx) {
        check_opt_invalid(row_line, cell.invalid(), ends)?;
    }
    Ok(())
}

fn check_rows<'a, R: JsonRow<'a>>(
    header_line: u32,
    last_col: usize,
    slot_kinds: &[SlotKind<R::Column>],
    rows: &'a [R],
) -> Result<(), WriteError> {
    for (r, row) in rows.iter().enumerate() {
        let row_line = header_line.saturating_add(u32::try_from(r + 1).unwrap_or(u32::MAX));
        let has_extra = !row.extra().is_empty();
        for (i, kind) in slot_kinds.iter().enumerate() {
            let ends = !has_extra && i == last_col;
            match kind {
                SlotKind::Stable(col) => row.check_stable(*col, row_line, ends)?,
                SlotKind::Number(idx) => check_indexed_cell(row_line, row.numbers(), *idx, ends)?,
                SlotKind::Opt(idx) => check_indexed_cell(row_line, row.opt(), *idx, ends)?,
            }
        }
        let last_extra = row.extra().len().saturating_sub(1);
        for (i, raw) in row.extra().iter().enumerate() {
            check_raw(row_line, raw.as_str(), i == last_extra)?;
        }
        if has_extra {
            return Err(unwritable(
                row_line,
                "row has another number of cells than its header",
            ));
        }
    }
    Ok(())
}

pub(super) fn write_table<'a, R: JsonRow<'a>>(w: &mut JsonWriter<'_>, plan: &TablePlan<'a, R>) {
    w.char('[');
    for (i, row) in plan.rows.iter().enumerate() {
        if i > 0 {
            w.char(',');
        }
        write_row(w, &plan.members, row);
    }
    w.char(']');
}

fn write_indexed_number(w: &mut JsonWriter<'_>, cells: &[Cell<'_, Decimal<'_>>], idx: usize) {
    match cells.get(idx) {
        Some(cell) => w.cell_decimal(cell),
        None => w.raw("null"),
    }
}

fn write_indexed_opt(w: &mut JsonWriter<'_>, cells: &[Cell<'_, Text<'_>>], idx: usize) {
    match cells.get(idx) {
        Some(cell) => w.cell_text(cell),
        None => w.raw("null"),
    }
}

fn write_row<'a, R: JsonRow<'a>>(
    w: &mut JsonWriter<'_>,
    members: &[RowMember<'a, R::Column>],
    row: &R,
) {
    w.raw("{\"prefix\":");
    w.str(R::ROW_PREFIX);
    w.raw(",\"header_prefix\":");
    w.str(R::HEADER_PREFIX);
    for member in members {
        w.char(',');
        match member {
            RowMember::Stable(json_key, col) => {
                w.str(json_key);
                w.char(':');
                row.write_stable(*col, w);
            }
            RowMember::Array(json_key, indices) => {
                w.str(json_key);
                w.raw(":[");
                for (i, idx) in indices.iter().enumerate() {
                    if i > 0 {
                        w.char(',');
                    }
                    write_indexed_number(w, row.numbers(), *idx);
                }
                w.char(']');
            }
            RowMember::Opt(items) => {
                w.raw("\"opt\":[");
                for (i, (opt, idx)) in items.iter().enumerate() {
                    if i > 0 {
                        w.char(',');
                    }
                    w.raw("{\"identifier\":");
                    w.opt_ident(opt);
                    w.raw(",\"param\":null,\"value\":");
                    write_indexed_opt(w, row.opt(), *idx);
                    w.char('}');
                }
                w.char(']');
            }
        }
    }
    w.char('}');
}
