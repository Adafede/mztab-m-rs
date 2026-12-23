//! Metadata key parsing, formatting, and value-kind classification.

mod codec;

use super::subkey::{
    AssayKey, ContactKey, CvKey, DatabaseKey, InstrumentKey, MsRunKey, ProtocolKey, SampleKey,
    SoftwareKey, StudyVariableGroupKey, StudyVariableKey,
};
use crate::id::{
    AssayId, ContactId, CvId, DatabaseId, IdConfidenceMeasureId, InstrumentId, Ix, MsRunId,
    ProtocolId, PublicationId, SampleId, SoftwareId, StudyVariableGroupId, StudyVariableId,
};

/// The type of value a metadata key takes, from the field reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ValueKind {
    /// `major.minor.patch-M`.
    Version,
    /// A profile name.
    Profile,
    /// A study-variable group datatype.
    Datatype,
    /// A string.
    Text,
    /// One parameter.
    Param,
    /// A `|`-separated parameter list.
    ParamList,
    /// A `|`-separated list of parameters whose values may be parameters.
    ExtendedParamList,
    /// A `|`-separated list of publication items.
    Publication,
    /// `instrument[n]`.
    InstrumentRef,
    /// `sample[n]`.
    SampleRef,
    /// A `|`-separated list of `ms_run[n]`.
    MsRunRefs,
    /// A `|`-separated list of `protocol[n]`.
    ProtocolRefs,
    /// A `|`-separated list of `assay[n]`.
    AssayRefs,
    /// A `|`-separated list of `study_variable[n]`.
    StudyVariableRefs,
    /// `column=[unit]`.
    ColUnit,
}

/// A metadata key: the second cell of an `MTD` line.
///
/// Keys are case-sensitive (SPEC §6) and indices are positive integers
/// without sign or leading zeros. `Display` writes the key back exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[non_exhaustive]
pub enum MtdKey {
    /// `mzTab-version`.
    Version,
    /// `mzTab-ID`.
    Id,
    /// `mzTab-profile`.
    Profile,
    /// `title`.
    Title,
    /// `description`.
    Description,
    /// `sample_processing[n]`.
    SampleProcessing(Ix),
    /// `instrument[n]-…`.
    Instrument(InstrumentId, InstrumentKey),
    /// `software[n]…`.
    Software(SoftwareId, SoftwareKey),
    /// `publication[n]`.
    Publication(PublicationId),
    /// `contact[n]-…`.
    Contact(ContactId, ContactKey),
    /// `uri[n]`.
    Uri(Ix),
    /// `external_study_uri[n]`.
    ExternalStudyUri(Ix),
    /// `quantification_method`.
    QuantificationMethod,
    /// `sample[n]…`.
    Sample(SampleId, SampleKey),
    /// `ms_run[n]-…`.
    MsRun(MsRunId, MsRunKey),
    /// `assay[n]…`.
    Assay(AssayId, AssayKey),
    /// `study_variable[n]…`.
    StudyVariable(StudyVariableId, StudyVariableKey),
    /// `study_variable_group[n]…`.
    StudyVariableGroup(StudyVariableGroupId, StudyVariableGroupKey),
    /// `protocol[n]-…`.
    Protocol(ProtocolId, ProtocolKey),
    /// `custom[n]`.
    Custom(Ix),
    /// `cv[n]-…`.
    Cv(CvId, CvKey),
    /// `database[n]…`.
    Database(DatabaseId, DatabaseKey),
    /// `derivatization_agent[n]`.
    DerivatizationAgent(Ix),
    /// `small_molecule-quantification_unit`.
    SmallMoleculeQuantificationUnit,
    /// `small_molecule_feature-quantification_unit`.
    SmallMoleculeFeatureQuantificationUnit,
    /// `small_molecule-identification_reliability`.
    SmallMoleculeIdentificationReliability,
    /// `id_confidence_measure[n]`.
    IdConfidenceMeasure(IdConfidenceMeasureId),
    /// `colunit-small_molecule`. May repeat.
    ColunitSmallMolecule,
    /// `colunit-small_molecule_feature`. May repeat.
    ColunitSmallMoleculeFeature,
    /// `colunit-small_molecule_evidence`. May repeat.
    ColunitSmallMoleculeEvidence,
}

impl MtdKey {
    /// The indexed element this key belongs to, as its name and index:
    /// `assay[2]-ms_run_ref` belongs to `("assay", 2)`. `None` for keys of
    /// the document as a whole (`mzTab-version`, `title`, …).
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::MtdKey;
    ///
    /// let key: MtdKey = "assay[2]-ms_run_ref".parse()?;
    /// assert_eq!(key.element(), Some(("assay", 2)));
    /// assert_eq!(MtdKey::Title.element(), None);
    /// # Ok::<(), mztab_m::VocabError>(())
    /// ```
    #[must_use]
    pub const fn element(self) -> Option<(&'static str, u32)> {
        Some(match self {
            Self::SampleProcessing(n) => ("sample_processing", n.get()),
            Self::Instrument(n, _) => ("instrument", n.get()),
            Self::Software(n, _) => ("software", n.get()),
            Self::Publication(n) => ("publication", n.get()),
            Self::Contact(n, _) => ("contact", n.get()),
            Self::Uri(n) => ("uri", n.get()),
            Self::ExternalStudyUri(n) => ("external_study_uri", n.get()),
            Self::Sample(n, _) => ("sample", n.get()),
            Self::MsRun(n, _) => ("ms_run", n.get()),
            Self::Assay(n, _) => ("assay", n.get()),
            Self::StudyVariable(n, _) => ("study_variable", n.get()),
            Self::StudyVariableGroup(n, _) => ("study_variable_group", n.get()),
            Self::Protocol(n, _) => ("protocol", n.get()),
            Self::Custom(n) => ("custom", n.get()),
            Self::Cv(n, _) => ("cv", n.get()),
            Self::Database(n, _) => ("database", n.get()),
            Self::DerivatizationAgent(n) => ("derivatization_agent", n.get()),
            Self::IdConfidenceMeasure(n) => ("id_confidence_measure", n.get()),
            Self::Version
            | Self::Id
            | Self::Profile
            | Self::Title
            | Self::Description
            | Self::QuantificationMethod
            | Self::SmallMoleculeQuantificationUnit
            | Self::SmallMoleculeFeatureQuantificationUnit
            | Self::SmallMoleculeIdentificationReliability
            | Self::ColunitSmallMolecule
            | Self::ColunitSmallMoleculeFeature
            | Self::ColunitSmallMoleculeEvidence => return None,
        })
    }

    /// Whether the key may appear more than once (`colunit-*` only).
    #[must_use]
    pub const fn repeats(self) -> bool {
        matches!(
            self,
            Self::ColunitSmallMolecule
                | Self::ColunitSmallMoleculeFeature
                | Self::ColunitSmallMoleculeEvidence
        )
    }

    /// The kind of value the key takes.
    #[must_use]
    pub const fn kind(self) -> ValueKind {
        use ValueKind as V;
        match self {
            Self::Version => V::Version,
            Self::Profile => V::Profile,
            Self::Id
            | Self::Title
            | Self::Description
            | Self::Uri(_)
            | Self::ExternalStudyUri(_)
            | Self::Software(_, SoftwareKey::Setting(_))
            | Self::Contact(..)
            | Self::Sample(_, SampleKey::Name | SampleKey::Description)
            | Self::Protocol(_, ProtocolKey::Name | ProtocolKey::Description)
            | Self::Cv(..)
            | Self::Database(_, DatabaseKey::Prefix | DatabaseKey::Version | DatabaseKey::Uri) => {
                V::Text
            }
            Self::QuantificationMethod
            | Self::SmallMoleculeQuantificationUnit
            | Self::SmallMoleculeFeatureQuantificationUnit
            | Self::SmallMoleculeIdentificationReliability
            | Self::Instrument(
                _,
                InstrumentKey::Name | InstrumentKey::Source | InstrumentKey::Detector,
            )
            | Self::Software(_, SoftwareKey::Software)
            | Self::Protocol(_, ProtocolKey::Type)
            | Self::Database(_, DatabaseKey::Database) => V::Param,
            Self::SampleProcessing(_)
            | Self::Instrument(_, InstrumentKey::Analyzer(_))
            | Self::Custom(_)
            | Self::DerivatizationAgent(_)
            | Self::IdConfidenceMeasure(_)
            | Self::Sample(
                _,
                SampleKey::Species(_)
                | SampleKey::Tissue(_)
                | SampleKey::CellType(_)
                | SampleKey::Disease(_)
                | SampleKey::Custom(_),
            ) => V::ParamList,
            Self::Protocol(_, ProtocolKey::Parameters) => V::ExtendedParamList,
            Self::Publication(_) => V::Publication,
            Self::MsRun(_, sub) => ms_run_kind(sub),
            Self::Assay(_, sub) => assay_kind(sub),
            Self::StudyVariable(_, sub) => study_variable_kind(sub),
            Self::StudyVariableGroup(_, sub) => study_variable_group_kind(sub),
            Self::ColunitSmallMolecule
            | Self::ColunitSmallMoleculeFeature
            | Self::ColunitSmallMoleculeEvidence => V::ColUnit,
        }
    }
}

const fn ms_run_kind(sub: MsRunKey) -> ValueKind {
    match sub {
        MsRunKey::Location | MsRunKey::Hash | MsRunKey::UsiIdentifier => ValueKind::Text,
        MsRunKey::InstrumentRef => ValueKind::InstrumentRef,
        MsRunKey::Format | MsRunKey::IdFormat | MsRunKey::HashMethod => ValueKind::Param,
        MsRunKey::FragmentationMethod(_) | MsRunKey::ScanPolarity(_) => ValueKind::ParamList,
        MsRunKey::Parameters => ValueKind::ExtendedParamList,
    }
}

const fn assay_kind(sub: AssayKey) -> ValueKind {
    match sub {
        AssayKey::Name | AssayKey::ExternalUri => ValueKind::Text,
        AssayKey::SampleRef => ValueKind::SampleRef,
        AssayKey::MsRunRef => ValueKind::MsRunRefs,
        AssayKey::ProtocolRefs => ValueKind::ProtocolRefs,
        AssayKey::Custom(_) => ValueKind::ParamList,
        AssayKey::Parameters => ValueKind::ExtendedParamList,
    }
}

const fn study_variable_kind(sub: StudyVariableKey) -> ValueKind {
    match sub {
        StudyVariableKey::Name | StudyVariableKey::Description => ValueKind::Text,
        StudyVariableKey::AssayRefs => ValueKind::AssayRefs,
        StudyVariableKey::MsRunRefs => ValueKind::MsRunRefs,
        StudyVariableKey::AverageFunction | StudyVariableKey::VariationFunction => ValueKind::Param,
        StudyVariableKey::Factors => ValueKind::ParamList,
    }
}

const fn study_variable_group_kind(sub: StudyVariableGroupKey) -> ValueKind {
    match sub {
        StudyVariableGroupKey::Description => ValueKind::Text,
        StudyVariableGroupKey::Group
        | StudyVariableGroupKey::Type
        | StudyVariableGroupKey::Unit => ValueKind::Param,
        StudyVariableGroupKey::Datatype => ValueKind::Datatype,
        StudyVariableGroupKey::StudyVariableRefs => ValueKind::StudyVariableRefs,
    }
}
