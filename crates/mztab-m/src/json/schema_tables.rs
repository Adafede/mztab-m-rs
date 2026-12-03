//! JSCH JSON table schemas, static column key mappings, and standard empty-table headers.

use crate::id::{AssayId, IdConfidenceMeasureId, StudyVariableId};
use crate::model::table::{AbundanceColumn, Column, SmeColumn, SmfColumn, SmlColumn};

/// The JSON form of a table column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Col {
    Text,
    Number,
    Integer,
    Param,
    Texts,
    Numbers,
    Integers,
    SpectraRefs,
}

/// Maps a 1-based element id to a typed table column.
pub(super) type MakeArrayColumn<S> = fn(core::num::NonZeroU32) -> Column<'static, S>;

fn sml_assay_col(id: core::num::NonZeroU32) -> Column<'static, SmlColumn> {
    Column::Abundance(AbundanceColumn::Assay(AssayId::from(id)))
}

fn sml_sv_col(id: core::num::NonZeroU32) -> Column<'static, SmlColumn> {
    Column::Abundance(AbundanceColumn::StudyVariable(StudyVariableId::from(id)))
}

fn sml_vsv_col(id: core::num::NonZeroU32) -> Column<'static, SmlColumn> {
    Column::Abundance(AbundanceColumn::VariationStudyVariable(
        StudyVariableId::from(id),
    ))
}

fn smf_assay_col(id: core::num::NonZeroU32) -> Column<'static, SmfColumn> {
    Column::Abundance(AbundanceColumn::Assay(AssayId::from(id)))
}

fn sme_icm_col(id: core::num::NonZeroU32) -> Column<'static, SmeColumn> {
    Column::IdConfidence(IdConfidenceMeasureId::from(id))
}

/// A table: its JSON array, stable columns `(stable, json_key, form)`, and abundance arrays.
#[derive(Debug)]
pub(super) struct Table<S: 'static> {
    pub(super) json: &'static str,
    pub(super) columns: &'static [(S, &'static str, Col)],
    /// The abundance arrays: JSON name, metadata element whose ids index it, prefix, column builder.
    pub(super) arrays: &'static [(&'static str, &'static str, &'static str, MakeArrayColumn<S>)],
}

pub(super) const SML_TABLE: Table<SmlColumn> = Table {
    json: "smallMoleculeSummary",
    columns: &[
        (SmlColumn::SmlId, "sml_id", Col::Integer),
        (SmlColumn::SmfIdRefs, "smf_id_refs", Col::Integers),
        (
            SmlColumn::DatabaseIdentifier,
            "database_identifier",
            Col::Texts,
        ),
        (SmlColumn::ChemicalFormula, "chemical_formula", Col::Texts),
        (SmlColumn::Smiles, "smiles", Col::Texts),
        (SmlColumn::Inchi, "inchi", Col::Texts),
        (SmlColumn::ChemicalName, "chemical_name", Col::Texts),
        (SmlColumn::Uri, "uri", Col::Texts),
        (
            SmlColumn::TheoreticalNeutralMass,
            "theoretical_neutral_mass",
            Col::Numbers,
        ),
        (SmlColumn::AdductIons, "adduct_ions", Col::Texts),
        (SmlColumn::Reliability, "reliability", Col::Text),
        (
            SmlColumn::BestIdConfidenceMeasure,
            "best_id_confidence_measure",
            Col::Param,
        ),
        (
            SmlColumn::BestIdConfidenceValue,
            "best_id_confidence_value",
            Col::Number,
        ),
    ],
    arrays: &[
        ("abundance_assay", "assay", "abundance_assay", sml_assay_col),
        (
            "abundance_study_variable",
            "study_variable",
            "abundance_study_variable",
            sml_sv_col,
        ),
        (
            "abundance_variation_study_variable",
            "study_variable",
            "abundance_variation_study_variable",
            sml_vsv_col,
        ),
    ],
};

pub(super) const SMF_TABLE: Table<SmfColumn> = Table {
    json: "smallMoleculeFeature",
    columns: &[
        (SmfColumn::SmfId, "smf_id", Col::Integer),
        (SmfColumn::SmeIdRefs, "sme_id_refs", Col::Integers),
        (
            SmfColumn::SmeIdRefAmbiguityCode,
            "sme_id_ref_ambiguity_code",
            Col::Integer,
        ),
        (SmfColumn::AdductIon, "adduct_ion", Col::Text),
        (SmfColumn::Isotopomer, "isotopomer", Col::Param),
        (
            SmfColumn::ExpMassToCharge,
            "exp_mass_to_charge",
            Col::Number,
        ),
        (SmfColumn::Charge, "charge", Col::Integer),
        (
            SmfColumn::RetentionTimeInSeconds,
            "retention_time_in_seconds",
            Col::Number,
        ),
        (
            SmfColumn::RetentionTimeInSecondsStart,
            "retention_time_in_seconds_start",
            Col::Number,
        ),
        (
            SmfColumn::RetentionTimeInSecondsEnd,
            "retention_time_in_seconds_end",
            Col::Number,
        ),
    ],
    arrays: &[("abundance_assay", "assay", "abundance_assay", smf_assay_col)],
};

pub(super) const SME_TABLE: Table<SmeColumn> = Table {
    json: "smallMoleculeEvidence",
    columns: &[
        (SmeColumn::SmeId, "sme_id", Col::Integer),
        (SmeColumn::EvidenceInputId, "evidence_input_id", Col::Text),
        (
            SmeColumn::DatabaseIdentifier,
            "database_identifier",
            Col::Text,
        ),
        (SmeColumn::ChemicalFormula, "chemical_formula", Col::Text),
        (SmeColumn::Smiles, "smiles", Col::Text),
        (SmeColumn::Inchi, "inchi", Col::Text),
        (SmeColumn::ChemicalName, "chemical_name", Col::Text),
        (SmeColumn::Uri, "uri", Col::Text),
        (SmeColumn::DerivatizedForm, "derivatized_form", Col::Param),
        (SmeColumn::AdductIon, "adduct_ion", Col::Text),
        (
            SmeColumn::ExpMassToCharge,
            "exp_mass_to_charge",
            Col::Number,
        ),
        (SmeColumn::Charge, "charge", Col::Integer),
        (
            SmeColumn::TheoreticalMassToCharge,
            "theoretical_mass_to_charge",
            Col::Number,
        ),
        (SmeColumn::SpectraRef, "spectra_ref", Col::SpectraRefs),
        (
            SmeColumn::IdentificationMethod,
            "identification_method",
            Col::Param,
        ),
        (SmeColumn::MsLevel, "ms_level", Col::Param),
        (SmeColumn::Rank, "rank", Col::Integer),
    ],
    arrays: &[(
        "id_confidence_measure",
        "id_confidence_measure",
        "id_confidence_measure",
        sme_icm_col,
    )],
};

pub(super) const TABLE_JSON_KEYS: [&str; 3] = [SML_TABLE.json, SMF_TABLE.json, SME_TABLE.json];

/// The top-level keys of the `snake_case` dialect some tools write
/// (`MetaboScape`), which JSCH does not define (DECISIONS D-004).
pub(super) const SNAKE_DIALECT: &[&str] = &[
    "small_molecule_summary",
    "small_molecule_feature",
    "small_molecule_evidence",
];
