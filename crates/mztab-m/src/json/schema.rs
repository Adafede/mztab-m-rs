//! The JSCH shape of mzTab-M (`schema/mzTab_2_1-M.json`): which JSON
//! property carries which metadata key or table column, and in what form.

use core::num::NonZeroU32;

pub(super) use super::schema_tables::{
    SME_TABLE, SMF_TABLE, SML_TABLE, SNAKE_DIALECT, TABLE_JSON_KEYS, Table,
};
use crate::id::{
    AssayId, ContactId, CvId, DatabaseId, IdConfidenceMeasureId, InstrumentId, Ix, MsRunId,
    ProtocolId, PublicationId, SampleId, SoftwareId, StudyVariableGroupId, StudyVariableId,
};
use crate::meta::key::MtdKey;
use crate::meta::subkey::{
    AssayKey, ContactKey, CvKey, DatabaseKey, InstrumentKey, MsRunKey, ProtocolKey, SampleKey,
    SoftwareKey, StudyVariableGroupKey, StudyVariableKey,
};

/// Target element type for scalar reference fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RefKind {
    Instrument,
    Sample,
}

impl RefKind {
    pub(super) const fn element(self) -> &'static str {
        match self {
            Self::Instrument => "instrument",
            Self::Sample => "sample",
        }
    }
}

/// Target element type for list reference fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RefsKind {
    MsRun,
    Protocol,
    Assay,
    StudyVariable,
}

impl RefsKind {
    pub(super) const fn element(self) -> &'static str {
        match self {
            Self::MsRun => "ms_run",
            Self::Protocol => "protocol",
            Self::Assay => "assay",
            Self::StudyVariable => "study_variable",
        }
    }
}

/// The JSON form of a metadata value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shape {
    /// A string.
    Text,
    /// A string or a `Parameter` object (`StudyVariable.name`).
    TextOrParam,
    /// A `Parameter` object.
    Param,
    /// An array of `Parameter` objects: a `|`-separated parameter list.
    Params,
    /// An integer: a reference such as `instrument[2]`.
    Ref(RefKind),
    /// An array of integers: a list of references.
    Refs(RefsKind),
    /// An array of `Parameter` objects with `id`s: `name[1]`, `name[2]`, ...
    Indexed,
    /// An array of strings: `name[1]`, ..., by position.
    Strings,
    /// An array of `PublicationItem` objects.
    Publication,
}

/// Top-level indexed parameter list kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IndexedKind {
    DerivatizationAgent,
    Custom,
    IdConfidenceMeasure,
}

impl IndexedKind {
    pub(super) fn resolve(self, id: NonZeroU32) -> MtdKey {
        match self {
            Self::DerivatizationAgent => MtdKey::DerivatizationAgent(Ix::from(id)),
            Self::Custom => MtdKey::Custom(Ix::from(id)),
            Self::IdConfidenceMeasure => {
                MtdKey::IdConfidenceMeasure(IdConfidenceMeasureId::from(id))
            }
        }
    }
}

/// Compile-time metadata element key target (no runtime string parsing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ElementKey {
    Publication,
    Uri,
    ExternalStudyUri,
    SampleProcessing,
    Contact(ContactKey),
    InstrumentName,
    InstrumentSource,
    InstrumentAnalyzer,
    InstrumentDetector,
    SampleName,
    SampleCustom,
    SampleSpecies,
    SampleTissue,
    SampleCellType,
    SampleDisease,
    SampleDescription,
    Protocol(ProtocolKey),
    SoftwareParam,
    SoftwareSetting,
    MsRunLocation,
    MsRunInstrumentRef,
    MsRunFormat,
    MsRunIdFormat,
    MsRunFragmentationMethod,
    MsRunScanPolarity,
    MsRunHash,
    MsRunHashMethod,
    MsRunParameters,
    MsRunUsiIdentifier,
    AssayName,
    AssayCustom,
    AssayExternalUri,
    AssaySampleRef,
    AssayMsRunRef,
    AssayProtocolRefs,
    AssayParameters,
    StudyVariableGroup(StudyVariableGroupKey),
    StudyVariable(StudyVariableKey),
    Cv(CvKey),
    Database(DatabaseKey),
}

impl ElementKey {
    pub(super) fn resolve(self, id: NonZeroU32, pos: Option<NonZeroU32>) -> MtdKey {
        let ix = || Ix::from(pos.unwrap_or(NonZeroU32::MIN));
        match self {
            Self::Publication => MtdKey::Publication(PublicationId::from(id)),
            Self::Uri => MtdKey::Uri(Ix::from(id)),
            Self::ExternalStudyUri => MtdKey::ExternalStudyUri(Ix::from(id)),
            Self::SampleProcessing => MtdKey::SampleProcessing(Ix::from(id)),
            Self::Contact(k) => MtdKey::Contact(ContactId::from(id), k),
            Self::InstrumentName => MtdKey::Instrument(InstrumentId::from(id), InstrumentKey::Name),
            Self::InstrumentSource => {
                MtdKey::Instrument(InstrumentId::from(id), InstrumentKey::Source)
            }
            Self::InstrumentAnalyzer => {
                MtdKey::Instrument(InstrumentId::from(id), InstrumentKey::Analyzer(ix()))
            }
            Self::InstrumentDetector => {
                MtdKey::Instrument(InstrumentId::from(id), InstrumentKey::Detector)
            }
            Self::SampleName => MtdKey::Sample(SampleId::from(id), SampleKey::Name),
            Self::SampleCustom => MtdKey::Sample(SampleId::from(id), SampleKey::Custom(ix())),
            Self::SampleSpecies => MtdKey::Sample(SampleId::from(id), SampleKey::Species(ix())),
            Self::SampleTissue => MtdKey::Sample(SampleId::from(id), SampleKey::Tissue(ix())),
            Self::SampleCellType => MtdKey::Sample(SampleId::from(id), SampleKey::CellType(ix())),
            Self::SampleDisease => MtdKey::Sample(SampleId::from(id), SampleKey::Disease(ix())),
            Self::SampleDescription => MtdKey::Sample(SampleId::from(id), SampleKey::Description),
            Self::Protocol(k) => MtdKey::Protocol(ProtocolId::from(id), k),
            Self::SoftwareParam => MtdKey::Software(SoftwareId::from(id), SoftwareKey::Software),
            Self::SoftwareSetting => {
                MtdKey::Software(SoftwareId::from(id), SoftwareKey::Setting(ix()))
            }
            Self::MsRunLocation => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Location),
            Self::MsRunInstrumentRef => MtdKey::MsRun(MsRunId::from(id), MsRunKey::InstrumentRef),
            Self::MsRunFormat => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Format),
            Self::MsRunIdFormat => MtdKey::MsRun(MsRunId::from(id), MsRunKey::IdFormat),
            Self::MsRunFragmentationMethod => {
                MtdKey::MsRun(MsRunId::from(id), MsRunKey::FragmentationMethod(ix()))
            }
            Self::MsRunScanPolarity => {
                MtdKey::MsRun(MsRunId::from(id), MsRunKey::ScanPolarity(ix()))
            }
            Self::MsRunHash => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Hash),
            Self::MsRunHashMethod => MtdKey::MsRun(MsRunId::from(id), MsRunKey::HashMethod),
            Self::MsRunParameters => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Parameters),
            Self::MsRunUsiIdentifier => MtdKey::MsRun(MsRunId::from(id), MsRunKey::UsiIdentifier),
            Self::AssayName => MtdKey::Assay(AssayId::from(id), AssayKey::Name),
            Self::AssayCustom => MtdKey::Assay(AssayId::from(id), AssayKey::Custom(ix())),
            Self::AssayExternalUri => MtdKey::Assay(AssayId::from(id), AssayKey::ExternalUri),
            Self::AssaySampleRef => MtdKey::Assay(AssayId::from(id), AssayKey::SampleRef),
            Self::AssayMsRunRef => MtdKey::Assay(AssayId::from(id), AssayKey::MsRunRef),
            Self::AssayProtocolRefs => MtdKey::Assay(AssayId::from(id), AssayKey::ProtocolRefs),
            Self::AssayParameters => MtdKey::Assay(AssayId::from(id), AssayKey::Parameters),
            Self::StudyVariableGroup(k) => {
                MtdKey::StudyVariableGroup(StudyVariableGroupId::from(id), k)
            }
            Self::StudyVariable(k) => MtdKey::StudyVariable(StudyVariableId::from(id), k),
            Self::Cv(k) => MtdKey::Cv(CvId::from(id), k),
            Self::Database(k) => MtdKey::Database(DatabaseId::from(id), k),
        }
    }
}

/// A property of a metadata element: JSON name, target key, form.
pub(super) type Prop = (&'static str, ElementKey, Shape);

/// A metadata element `name[n]`: its JSON array, its TSV element name,
/// the property that holds the bare `name[n]` value (if any), and its props.
#[derive(Debug)]
pub(super) struct Element {
    pub(super) json: &'static str,
    pub(super) tsv: &'static str,
    pub(super) value: Option<(&'static str, ElementKey, Shape)>,
    pub(super) props: &'static [Prop],
}

/// One entry of the metadata object, in JSCH order.
#[derive(Debug)]
pub(super) enum Item {
    /// A single scalar/param key: JSON name, typed key, form.
    Field(&'static str, MtdKey, Shape),
    /// An array of elements.
    Element(Element),
    /// Top-level indexed keys `name[n]` as an array of `Parameter`s.
    Indexed(&'static str, &'static str, IndexedKind),
    /// A repeated `colunit-*` key as an array of `ColumnParameterMapping`s.
    Colunit(&'static str, MtdKey),
}

impl Item {
    /// The JSON property name under `metadata`.
    pub(super) const fn json_name(&self) -> &'static str {
        match self {
            Self::Field(json, ..) | Self::Indexed(json, ..) | Self::Colunit(json, ..) => json,
            Self::Element(e) => e.json,
        }
    }
}

use Shape::{Indexed, Param, Params, Publication, Ref, Refs, Strings, Text, TextOrParam};

pub(super) const METADATA: &[Item] = &[
    Item::Field("mzTab-version", MtdKey::Version, Text),
    Item::Field("mzTab-ID", MtdKey::Id, Text),
    Item::Field("mzTab-profile", MtdKey::Profile, Text),
    Item::Field("title", MtdKey::Title, Text),
    Item::Field("description", MtdKey::Description, Text),
    Item::Element(Element {
        json: "contact",
        tsv: "contact",
        value: None,
        props: &[
            ("name", ElementKey::Contact(ContactKey::Name), Text),
            (
                "affiliation",
                ElementKey::Contact(ContactKey::Affiliation),
                Text,
            ),
            ("email", ElementKey::Contact(ContactKey::Email), Text),
            ("orcid", ElementKey::Contact(ContactKey::Orcid), Text),
        ],
    }),
    Item::Element(Element {
        json: "publication",
        tsv: "publication",
        value: Some(("publication_items", ElementKey::Publication, Publication)),
        props: &[],
    }),
    Item::Element(Element {
        json: "uri",
        tsv: "uri",
        value: Some(("value", ElementKey::Uri, Text)),
        props: &[],
    }),
    Item::Element(Element {
        json: "external_study_uri",
        tsv: "external_study_uri",
        value: Some(("value", ElementKey::ExternalStudyUri, Text)),
        props: &[],
    }),
    Item::Element(Element {
        json: "instrument",
        tsv: "instrument",
        value: None,
        props: &[
            ("name", ElementKey::InstrumentName, Param),
            ("source", ElementKey::InstrumentSource, Param),
            ("analyzer", ElementKey::InstrumentAnalyzer, Indexed),
            ("detector", ElementKey::InstrumentDetector, Param),
        ],
    }),
    Item::Field("quantification_method", MtdKey::QuantificationMethod, Param),
    Item::Element(Element {
        json: "sample",
        tsv: "sample",
        value: Some(("name", ElementKey::SampleName, Text)),
        props: &[
            ("custom", ElementKey::SampleCustom, Indexed),
            ("species", ElementKey::SampleSpecies, Indexed),
            ("tissue", ElementKey::SampleTissue, Indexed),
            ("cell_type", ElementKey::SampleCellType, Indexed),
            ("disease", ElementKey::SampleDisease, Indexed),
            ("description", ElementKey::SampleDescription, Text),
        ],
    }),
    Item::Element(Element {
        json: "protocol",
        tsv: "protocol",
        value: None,
        props: &[
            ("name", ElementKey::Protocol(ProtocolKey::Name), Text),
            ("type", ElementKey::Protocol(ProtocolKey::Type), Param),
            (
                "description",
                ElementKey::Protocol(ProtocolKey::Description),
                Text,
            ),
            (
                "parameters",
                ElementKey::Protocol(ProtocolKey::Parameters),
                Params,
            ),
        ],
    }),
    Item::Element(Element {
        json: "sample_processing",
        tsv: "sample_processing",
        value: Some(("sample_processing", ElementKey::SampleProcessing, Params)),
        props: &[],
    }),
    Item::Element(Element {
        json: "software",
        tsv: "software",
        value: Some(("parameter", ElementKey::SoftwareParam, Param)),
        props: &[("setting", ElementKey::SoftwareSetting, Strings)],
    }),
    Item::Indexed(
        "derivatization_agent",
        "derivatization_agent",
        IndexedKind::DerivatizationAgent,
    ),
    Item::Element(Element {
        json: "ms_run",
        tsv: "ms_run",
        value: None,
        props: &[
            ("location", ElementKey::MsRunLocation, Text),
            (
                "instrument_ref",
                ElementKey::MsRunInstrumentRef,
                Ref(RefKind::Instrument),
            ),
            ("format", ElementKey::MsRunFormat, Param),
            ("id_format", ElementKey::MsRunIdFormat, Param),
            (
                "fragmentation_method",
                ElementKey::MsRunFragmentationMethod,
                Indexed,
            ),
            ("scan_polarity", ElementKey::MsRunScanPolarity, Indexed),
            ("hash", ElementKey::MsRunHash, Text),
            ("hash_method", ElementKey::MsRunHashMethod, Param),
            ("parameters", ElementKey::MsRunParameters, Params),
            ("usi_identifier", ElementKey::MsRunUsiIdentifier, Text),
        ],
    }),
    Item::Element(Element {
        json: "assay",
        tsv: "assay",
        value: Some(("name", ElementKey::AssayName, Text)),
        props: &[
            ("custom", ElementKey::AssayCustom, Indexed),
            ("external_uri", ElementKey::AssayExternalUri, Text),
            (
                "sample_ref",
                ElementKey::AssaySampleRef,
                Ref(RefKind::Sample),
            ),
            (
                "ms_run_ref",
                ElementKey::AssayMsRunRef,
                Refs(RefsKind::MsRun),
            ),
            (
                "protocol_refs",
                ElementKey::AssayProtocolRefs,
                Refs(RefsKind::Protocol),
            ),
            ("parameters", ElementKey::AssayParameters, Params),
        ],
    }),
    Item::Element(Element {
        json: "study_variable_group",
        tsv: "study_variable_group",
        value: Some((
            "name",
            ElementKey::StudyVariableGroup(StudyVariableGroupKey::Group),
            Param,
        )),
        props: &[
            (
                "description",
                ElementKey::StudyVariableGroup(StudyVariableGroupKey::Description),
                Text,
            ),
            (
                "type",
                ElementKey::StudyVariableGroup(StudyVariableGroupKey::Type),
                Param,
            ),
            (
                "datatype",
                ElementKey::StudyVariableGroup(StudyVariableGroupKey::Datatype),
                Text,
            ),
            (
                "unit",
                ElementKey::StudyVariableGroup(StudyVariableGroupKey::Unit),
                Param,
            ),
            (
                "study_variable_refs",
                ElementKey::StudyVariableGroup(StudyVariableGroupKey::StudyVariableRefs),
                Refs(RefsKind::StudyVariable),
            ),
        ],
    }),
    Item::Element(Element {
        json: "study_variable",
        tsv: "study_variable",
        value: Some((
            "name",
            ElementKey::StudyVariable(StudyVariableKey::Name),
            TextOrParam,
        )),
        props: &[
            (
                "assay_refs",
                ElementKey::StudyVariable(StudyVariableKey::AssayRefs),
                Refs(RefsKind::Assay),
            ),
            (
                "ms_run_refs",
                ElementKey::StudyVariable(StudyVariableKey::MsRunRefs),
                Refs(RefsKind::MsRun),
            ),
            (
                "description",
                ElementKey::StudyVariable(StudyVariableKey::Description),
                Text,
            ),
            (
                "average_function",
                ElementKey::StudyVariable(StudyVariableKey::AverageFunction),
                Param,
            ),
            (
                "variation_function",
                ElementKey::StudyVariable(StudyVariableKey::VariationFunction),
                Param,
            ),
            (
                "factors",
                ElementKey::StudyVariable(StudyVariableKey::Factors),
                Params,
            ),
        ],
    }),
    Item::Indexed("custom", "custom", IndexedKind::Custom),
    Item::Element(Element {
        json: "cv",
        tsv: "cv",
        value: None,
        props: &[
            ("label", ElementKey::Cv(CvKey::Label), Text),
            ("full_name", ElementKey::Cv(CvKey::FullName), Text),
            ("version", ElementKey::Cv(CvKey::Version), Text),
            ("uri", ElementKey::Cv(CvKey::Uri), Text),
        ],
    }),
    Item::Field(
        "small_molecule-quantification_unit",
        MtdKey::SmallMoleculeQuantificationUnit,
        Param,
    ),
    Item::Field(
        "small_molecule_feature-quantification_unit",
        MtdKey::SmallMoleculeFeatureQuantificationUnit,
        Param,
    ),
    Item::Field(
        "small_molecule-identification_reliability",
        MtdKey::SmallMoleculeIdentificationReliability,
        Param,
    ),
    Item::Element(Element {
        json: "database",
        tsv: "database",
        value: Some(("param", ElementKey::Database(DatabaseKey::Database), Param)),
        props: &[
            ("prefix", ElementKey::Database(DatabaseKey::Prefix), Text),
            ("version", ElementKey::Database(DatabaseKey::Version), Text),
            ("uri", ElementKey::Database(DatabaseKey::Uri), Text),
        ],
    }),
    Item::Indexed(
        "id_confidence_measure",
        "id_confidence_measure",
        IndexedKind::IdConfidenceMeasure,
    ),
    Item::Colunit("colunit-small_molecule", MtdKey::ColunitSmallMolecule),
    Item::Colunit(
        "colunit-small_molecule_feature",
        MtdKey::ColunitSmallMoleculeFeature,
    ),
    Item::Colunit(
        "colunit-small_molecule_evidence",
        MtdKey::ColunitSmallMoleculeEvidence,
    ),
];
