//! JSCH JSON table schemas, static column key mappings, and standard empty-table headers.

use alloc::vec::Vec;
use core::num::NonZeroU32;

use crate::id::{AssayId, IdConfidenceMeasureId, StudyVariableId};
use crate::model::table::{AbundanceColumn, Column, SmeColumn, SmfColumn, SmlColumn};

/// Maps a 1-based element id to a typed table column.
pub(super) type MakeArrayColumn<S> = fn(NonZeroU32) -> Column<'static, S>;

fn sml_assay_col(id: NonZeroU32) -> Column<'static, SmlColumn> {
    Column::Abundance(AbundanceColumn::Assay(AssayId::from(id)))
}

fn sml_sv_col(id: NonZeroU32) -> Column<'static, SmlColumn> {
    Column::Abundance(AbundanceColumn::StudyVariable(StudyVariableId::from(id)))
}

fn sml_vsv_col(id: NonZeroU32) -> Column<'static, SmlColumn> {
    Column::Abundance(AbundanceColumn::VariationStudyVariable(
        StudyVariableId::from(id),
    ))
}

fn smf_assay_col(id: NonZeroU32) -> Column<'static, SmfColumn> {
    Column::Abundance(AbundanceColumn::Assay(AssayId::from(id)))
}

fn sme_icm_col(id: NonZeroU32) -> Column<'static, SmeColumn> {
    Column::IdConfidence(IdConfidenceMeasureId::from(id))
}

/// Non-generic descriptor for a repeating JSON column array.
#[derive(Clone, Copy, Debug)]
pub(super) struct ArrayMeta {
    pub(super) json: &'static str,
    pub(super) element: &'static str,
}

/// Repeating JSON column array paired with its typed column constructor.
#[derive(Debug)]
pub(super) struct ArrayDesc<S: 'static> {
    pub(super) meta: ArrayMeta,
    pub(super) make_col: MakeArrayColumn<S>,
}

/// A table: prefixes, stable columns `(column, json_key)`, and repeating column arrays.
#[derive(Debug)]
pub(super) struct Table<S: 'static> {
    pub(super) json: &'static str,
    pub(super) header_prefix: &'static str,
    pub(super) row_prefix: &'static str,
    pub(super) columns: &'static [(S, &'static str)],
    pub(super) arrays: &'static [ArrayDesc<S>],
}

impl<S: Copy + PartialEq + 'static> Table<S> {
    /// Looks up the JSCH JSON property name for a stable column.
    pub(super) fn stable_json_key(&self, col: S) -> &'static str {
        self.columns
            .iter()
            .find(|&&(c, _)| c == col)
            .map_or("", |&(_, k)| k)
    }

    /// Standard empty-table columns in JSCH/TSV canonical order.
    pub(super) fn standard_columns(
        &self,
        mut ids_for: impl FnMut(&'static str) -> Vec<u32>,
    ) -> Vec<Column<'static, S>> {
        let split = self
            .columns
            .iter()
            .position(|&(_, k)| k == "rank")
            .unwrap_or(self.columns.len());
        let mut out: Vec<_> = self
            .columns
            .iter()
            .take(split)
            .map(|&(c, _)| Column::Stable(c))
            .collect();
        for array in self.arrays {
            for id in ids_for(array.meta.element)
                .into_iter()
                .filter_map(NonZeroU32::new)
            {
                out.push((array.make_col)(id));
            }
        }
        out.extend(
            self.columns
                .iter()
                .skip(split)
                .map(|&(c, _)| Column::Stable(c)),
        );
        out
    }
}

pub(super) const SML_TABLE: Table<SmlColumn> = Table {
    json: "smallMoleculeSummary",
    header_prefix: "SMH",
    row_prefix: "SML",
    columns: &[
        (SmlColumn::SmlId, "sml_id"),
        (SmlColumn::SmfIdRefs, "smf_id_refs"),
        (SmlColumn::DatabaseIdentifier, "database_identifier"),
        (SmlColumn::ChemicalFormula, "chemical_formula"),
        (SmlColumn::Smiles, "smiles"),
        (SmlColumn::Inchi, "inchi"),
        (SmlColumn::ChemicalName, "chemical_name"),
        (SmlColumn::Uri, "uri"),
        (
            SmlColumn::TheoreticalNeutralMass,
            "theoretical_neutral_mass",
        ),
        (SmlColumn::AdductIons, "adduct_ions"),
        (SmlColumn::Reliability, "reliability"),
        (
            SmlColumn::BestIdConfidenceMeasure,
            "best_id_confidence_measure",
        ),
        (SmlColumn::BestIdConfidenceValue, "best_id_confidence_value"),
    ],
    arrays: &[
        ArrayDesc {
            meta: ArrayMeta {
                json: "abundance_assay",
                element: "assay",
            },
            make_col: sml_assay_col,
        },
        ArrayDesc {
            meta: ArrayMeta {
                json: "abundance_study_variable",
                element: "study_variable",
            },
            make_col: sml_sv_col,
        },
        ArrayDesc {
            meta: ArrayMeta {
                json: "abundance_variation_study_variable",
                element: "study_variable",
            },
            make_col: sml_vsv_col,
        },
    ],
};

pub(super) const SMF_TABLE: Table<SmfColumn> = Table {
    json: "smallMoleculeFeature",
    header_prefix: "SFH",
    row_prefix: "SMF",
    columns: &[
        (SmfColumn::SmfId, "smf_id"),
        (SmfColumn::SmeIdRefs, "sme_id_refs"),
        (
            SmfColumn::SmeIdRefAmbiguityCode,
            "sme_id_ref_ambiguity_code",
        ),
        (SmfColumn::AdductIon, "adduct_ion"),
        (SmfColumn::Isotopomer, "isotopomer"),
        (SmfColumn::ExpMassToCharge, "exp_mass_to_charge"),
        (SmfColumn::Charge, "charge"),
        (
            SmfColumn::RetentionTimeInSeconds,
            "retention_time_in_seconds",
        ),
        (
            SmfColumn::RetentionTimeInSecondsStart,
            "retention_time_in_seconds_start",
        ),
        (
            SmfColumn::RetentionTimeInSecondsEnd,
            "retention_time_in_seconds_end",
        ),
    ],
    arrays: &[ArrayDesc {
        meta: ArrayMeta {
            json: "abundance_assay",
            element: "assay",
        },
        make_col: smf_assay_col,
    }],
};

pub(super) const SME_TABLE: Table<SmeColumn> = Table {
    json: "smallMoleculeEvidence",
    header_prefix: "SEH",
    row_prefix: "SME",
    columns: &[
        (SmeColumn::SmeId, "sme_id"),
        (SmeColumn::EvidenceInputId, "evidence_input_id"),
        (SmeColumn::DatabaseIdentifier, "database_identifier"),
        (SmeColumn::ChemicalFormula, "chemical_formula"),
        (SmeColumn::Smiles, "smiles"),
        (SmeColumn::Inchi, "inchi"),
        (SmeColumn::ChemicalName, "chemical_name"),
        (SmeColumn::Uri, "uri"),
        (SmeColumn::DerivatizedForm, "derivatized_form"),
        (SmeColumn::AdductIon, "adduct_ion"),
        (SmeColumn::ExpMassToCharge, "exp_mass_to_charge"),
        (SmeColumn::Charge, "charge"),
        (
            SmeColumn::TheoreticalMassToCharge,
            "theoretical_mass_to_charge",
        ),
        (SmeColumn::SpectraRef, "spectra_ref"),
        (SmeColumn::IdentificationMethod, "identification_method"),
        (SmeColumn::MsLevel, "ms_level"),
        (SmeColumn::Rank, "rank"),
    ],
    arrays: &[ArrayDesc {
        meta: ArrayMeta {
            json: "id_confidence_measure",
            element: "id_confidence_measure",
        },
        make_col: sme_icm_col,
    }],
};

pub(super) const TABLE_JSON_KEYS: [&str; 3] = [SML_TABLE.json, SMF_TABLE.json, SME_TABLE.json];

/// The top-level keys of the `snake_case` dialect some tools write
/// (`MetaboScape`), which JSCH does not define (DECISIONS D-004).
pub(super) const SNAKE_DIALECT: &[&str] = &[
    "small_molecule_summary",
    "small_molecule_feature",
    "small_molecule_evidence",
];
