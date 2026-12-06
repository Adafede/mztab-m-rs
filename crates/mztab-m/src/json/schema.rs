//! The JSCH shape of mzTab-M (`schema/mzTab_2_1-M.json`): which JSON
//! property carries which metadata key or table column, and in what form.

use core::num::NonZeroU32;

pub(super) use super::schema_tables::{
    ArrayMeta, SME_TABLE, SMF_TABLE, SML_TABLE, SNAKE_DIALECT, TABLE_JSON_KEYS, Table,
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

/// The JSON form of a non-indexed metadata value.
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

/// Compile-time scalar property target on a metadata element (`element[id]-prop`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScalarKey {
    Publication,
    Uri,
    ExternalStudyUri,
    SampleProcessing,
    Contact(ContactKey),
    InstrumentName,
    InstrumentSource,
    InstrumentDetector,
    SampleName,
    SampleDescription,
    Protocol(ProtocolKey),
    SoftwareParam,
    MsRunLocation,
    MsRunInstrumentRef,
    MsRunFormat,
    MsRunIdFormat,
    MsRunHash,
    MsRunHashMethod,
    MsRunParameters,
    MsRunUsiIdentifier,
    AssayName,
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

impl ScalarKey {
    pub(super) fn resolve(self, id: NonZeroU32) -> MtdKey {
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
            Self::InstrumentDetector => {
                MtdKey::Instrument(InstrumentId::from(id), InstrumentKey::Detector)
            }
            Self::SampleName => MtdKey::Sample(SampleId::from(id), SampleKey::Name),
            Self::SampleDescription => MtdKey::Sample(SampleId::from(id), SampleKey::Description),
            Self::Protocol(k) => MtdKey::Protocol(ProtocolId::from(id), k),
            Self::SoftwareParam => MtdKey::Software(SoftwareId::from(id), SoftwareKey::Software),
            Self::MsRunLocation => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Location),
            Self::MsRunInstrumentRef => MtdKey::MsRun(MsRunId::from(id), MsRunKey::InstrumentRef),
            Self::MsRunFormat => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Format),
            Self::MsRunIdFormat => MtdKey::MsRun(MsRunId::from(id), MsRunKey::IdFormat),
            Self::MsRunHash => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Hash),
            Self::MsRunHashMethod => MtdKey::MsRun(MsRunId::from(id), MsRunKey::HashMethod),
            Self::MsRunParameters => MtdKey::MsRun(MsRunId::from(id), MsRunKey::Parameters),
            Self::MsRunUsiIdentifier => MtdKey::MsRun(MsRunId::from(id), MsRunKey::UsiIdentifier),
            Self::AssayName => MtdKey::Assay(AssayId::from(id), AssayKey::Name),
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

/// Compile-time sub-indexed property target on a metadata element (`element[id]-sub[pos]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IndexedPropKey {
    InstrumentAnalyzer,
    SampleCustom,
    SampleSpecies,
    SampleTissue,
    SampleCellType,
    SampleDisease,
    SoftwareSetting,
    MsRunFragmentationMethod,
    MsRunScanPolarity,
    AssayCustom,
}

impl IndexedPropKey {
    pub(super) fn resolve(self, id: NonZeroU32, pos: Ix) -> MtdKey {
        match self {
            Self::InstrumentAnalyzer => {
                MtdKey::Instrument(InstrumentId::from(id), InstrumentKey::Analyzer(pos))
            }
            Self::SampleCustom => MtdKey::Sample(SampleId::from(id), SampleKey::Custom(pos)),
            Self::SampleSpecies => MtdKey::Sample(SampleId::from(id), SampleKey::Species(pos)),
            Self::SampleTissue => MtdKey::Sample(SampleId::from(id), SampleKey::Tissue(pos)),
            Self::SampleCellType => MtdKey::Sample(SampleId::from(id), SampleKey::CellType(pos)),
            Self::SampleDisease => MtdKey::Sample(SampleId::from(id), SampleKey::Disease(pos)),
            Self::SoftwareSetting => {
                MtdKey::Software(SoftwareId::from(id), SoftwareKey::Setting(pos))
            }
            Self::MsRunFragmentationMethod => {
                MtdKey::MsRun(MsRunId::from(id), MsRunKey::FragmentationMethod(pos))
            }
            Self::MsRunScanPolarity => {
                MtdKey::MsRun(MsRunId::from(id), MsRunKey::ScanPolarity(pos))
            }
            Self::AssayCustom => MtdKey::Assay(AssayId::from(id), AssayKey::Custom(pos)),
        }
    }
}

/// Property shape paired with its matching typed key constructor.
#[derive(Clone, Copy, Debug)]
pub(super) enum ElementProp {
    /// Scalar (non-sub-indexed) property.
    Scalar(ScalarKey, Shape),
    /// Sub-indexed `Parameter` array (`element[id]-sub[pos]`), keyed by `id` or position.
    IndexedParams(IndexedPropKey),
    /// Sub-indexed string array (`element[id]-sub[pos]`), keyed by 1-based array position.
    IndexedStrings(IndexedPropKey),
}

/// A property of a metadata element: JSON name and typed field mapping.
pub(super) type Prop = (&'static str, ElementProp);

/// A metadata element `name[n]`: its JSON array, its TSV element name,
/// the property that holds the bare `name[n]` value (if any), and its props.
#[derive(Debug)]
pub(super) struct Element {
    pub(super) json: &'static str,
    pub(super) tsv: &'static str,
    pub(super) value: Option<(&'static str, ScalarKey, Shape)>,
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

use Shape::{Param, Params, Publication, Ref, Refs, Text, TextOrParam};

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
            (
                "name",
                ElementProp::Scalar(ScalarKey::Contact(ContactKey::Name), Text),
            ),
            (
                "affiliation",
                ElementProp::Scalar(ScalarKey::Contact(ContactKey::Affiliation), Text),
            ),
            (
                "email",
                ElementProp::Scalar(ScalarKey::Contact(ContactKey::Email), Text),
            ),
            (
                "orcid",
                ElementProp::Scalar(ScalarKey::Contact(ContactKey::Orcid), Text),
            ),
        ],
    }),
    Item::Element(Element {
        json: "publication",
        tsv: "publication",
        value: Some(("publication_items", ScalarKey::Publication, Publication)),
        props: &[],
    }),
    Item::Element(Element {
        json: "uri",
        tsv: "uri",
        value: Some(("value", ScalarKey::Uri, Text)),
        props: &[],
    }),
    Item::Element(Element {
        json: "external_study_uri",
        tsv: "external_study_uri",
        value: Some(("value", ScalarKey::ExternalStudyUri, Text)),
        props: &[],
    }),
    Item::Element(Element {
        json: "instrument",
        tsv: "instrument",
        value: None,
        props: &[
            (
                "name",
                ElementProp::Scalar(ScalarKey::InstrumentName, Param),
            ),
            (
                "source",
                ElementProp::Scalar(ScalarKey::InstrumentSource, Param),
            ),
            (
                "analyzer",
                ElementProp::IndexedParams(IndexedPropKey::InstrumentAnalyzer),
            ),
            (
                "detector",
                ElementProp::Scalar(ScalarKey::InstrumentDetector, Param),
            ),
        ],
    }),
    Item::Field("quantification_method", MtdKey::QuantificationMethod, Param),
    Item::Element(Element {
        json: "sample",
        tsv: "sample",
        value: Some(("name", ScalarKey::SampleName, Text)),
        props: &[
            (
                "custom",
                ElementProp::IndexedParams(IndexedPropKey::SampleCustom),
            ),
            (
                "species",
                ElementProp::IndexedParams(IndexedPropKey::SampleSpecies),
            ),
            (
                "tissue",
                ElementProp::IndexedParams(IndexedPropKey::SampleTissue),
            ),
            (
                "cell_type",
                ElementProp::IndexedParams(IndexedPropKey::SampleCellType),
            ),
            (
                "disease",
                ElementProp::IndexedParams(IndexedPropKey::SampleDisease),
            ),
            (
                "description",
                ElementProp::Scalar(ScalarKey::SampleDescription, Text),
            ),
        ],
    }),
    Item::Element(Element {
        json: "protocol",
        tsv: "protocol",
        value: None,
        props: &[
            (
                "name",
                ElementProp::Scalar(ScalarKey::Protocol(ProtocolKey::Name), Text),
            ),
            (
                "type",
                ElementProp::Scalar(ScalarKey::Protocol(ProtocolKey::Type), Param),
            ),
            (
                "description",
                ElementProp::Scalar(ScalarKey::Protocol(ProtocolKey::Description), Text),
            ),
            (
                "parameters",
                ElementProp::Scalar(ScalarKey::Protocol(ProtocolKey::Parameters), Params),
            ),
        ],
    }),
    Item::Element(Element {
        json: "sample_processing",
        tsv: "sample_processing",
        value: Some(("sample_processing", ScalarKey::SampleProcessing, Params)),
        props: &[],
    }),
    Item::Element(Element {
        json: "software",
        tsv: "software",
        value: Some(("parameter", ScalarKey::SoftwareParam, Param)),
        props: &[(
            "setting",
            ElementProp::IndexedStrings(IndexedPropKey::SoftwareSetting),
        )],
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
            (
                "location",
                ElementProp::Scalar(ScalarKey::MsRunLocation, Text),
            ),
            (
                "instrument_ref",
                ElementProp::Scalar(ScalarKey::MsRunInstrumentRef, Ref(RefKind::Instrument)),
            ),
            ("format", ElementProp::Scalar(ScalarKey::MsRunFormat, Param)),
            (
                "id_format",
                ElementProp::Scalar(ScalarKey::MsRunIdFormat, Param),
            ),
            (
                "fragmentation_method",
                ElementProp::IndexedParams(IndexedPropKey::MsRunFragmentationMethod),
            ),
            (
                "scan_polarity",
                ElementProp::IndexedParams(IndexedPropKey::MsRunScanPolarity),
            ),
            ("hash", ElementProp::Scalar(ScalarKey::MsRunHash, Text)),
            (
                "hash_method",
                ElementProp::Scalar(ScalarKey::MsRunHashMethod, Param),
            ),
            (
                "parameters",
                ElementProp::Scalar(ScalarKey::MsRunParameters, Params),
            ),
            (
                "usi_identifier",
                ElementProp::Scalar(ScalarKey::MsRunUsiIdentifier, Text),
            ),
        ],
    }),
    Item::Element(Element {
        json: "assay",
        tsv: "assay",
        value: Some(("name", ScalarKey::AssayName, Text)),
        props: &[
            (
                "custom",
                ElementProp::IndexedParams(IndexedPropKey::AssayCustom),
            ),
            (
                "external_uri",
                ElementProp::Scalar(ScalarKey::AssayExternalUri, Text),
            ),
            (
                "sample_ref",
                ElementProp::Scalar(ScalarKey::AssaySampleRef, Ref(RefKind::Sample)),
            ),
            (
                "ms_run_ref",
                ElementProp::Scalar(ScalarKey::AssayMsRunRef, Refs(RefsKind::MsRun)),
            ),
            (
                "protocol_refs",
                ElementProp::Scalar(ScalarKey::AssayProtocolRefs, Refs(RefsKind::Protocol)),
            ),
            (
                "parameters",
                ElementProp::Scalar(ScalarKey::AssayParameters, Params),
            ),
        ],
    }),
    Item::Element(Element {
        json: "study_variable_group",
        tsv: "study_variable_group",
        value: Some((
            "name",
            ScalarKey::StudyVariableGroup(StudyVariableGroupKey::Group),
            Param,
        )),
        props: &[
            (
                "description",
                ElementProp::Scalar(
                    ScalarKey::StudyVariableGroup(StudyVariableGroupKey::Description),
                    Text,
                ),
            ),
            (
                "type",
                ElementProp::Scalar(
                    ScalarKey::StudyVariableGroup(StudyVariableGroupKey::Type),
                    Param,
                ),
            ),
            (
                "datatype",
                ElementProp::Scalar(
                    ScalarKey::StudyVariableGroup(StudyVariableGroupKey::Datatype),
                    Text,
                ),
            ),
            (
                "unit",
                ElementProp::Scalar(
                    ScalarKey::StudyVariableGroup(StudyVariableGroupKey::Unit),
                    Param,
                ),
            ),
            (
                "study_variable_refs",
                ElementProp::Scalar(
                    ScalarKey::StudyVariableGroup(StudyVariableGroupKey::StudyVariableRefs),
                    Refs(RefsKind::StudyVariable),
                ),
            ),
        ],
    }),
    Item::Element(Element {
        json: "study_variable",
        tsv: "study_variable",
        value: Some((
            "name",
            ScalarKey::StudyVariable(StudyVariableKey::Name),
            TextOrParam,
        )),
        props: &[
            (
                "assay_refs",
                ElementProp::Scalar(
                    ScalarKey::StudyVariable(StudyVariableKey::AssayRefs),
                    Refs(RefsKind::Assay),
                ),
            ),
            (
                "ms_run_refs",
                ElementProp::Scalar(
                    ScalarKey::StudyVariable(StudyVariableKey::MsRunRefs),
                    Refs(RefsKind::MsRun),
                ),
            ),
            (
                "description",
                ElementProp::Scalar(
                    ScalarKey::StudyVariable(StudyVariableKey::Description),
                    Text,
                ),
            ),
            (
                "average_function",
                ElementProp::Scalar(
                    ScalarKey::StudyVariable(StudyVariableKey::AverageFunction),
                    Param,
                ),
            ),
            (
                "variation_function",
                ElementProp::Scalar(
                    ScalarKey::StudyVariable(StudyVariableKey::VariationFunction),
                    Param,
                ),
            ),
            (
                "factors",
                ElementProp::Scalar(ScalarKey::StudyVariable(StudyVariableKey::Factors), Params),
            ),
        ],
    }),
    Item::Indexed("custom", "custom", IndexedKind::Custom),
    Item::Element(Element {
        json: "cv",
        tsv: "cv",
        value: None,
        props: &[
            (
                "label",
                ElementProp::Scalar(ScalarKey::Cv(CvKey::Label), Text),
            ),
            (
                "full_name",
                ElementProp::Scalar(ScalarKey::Cv(CvKey::FullName), Text),
            ),
            (
                "version",
                ElementProp::Scalar(ScalarKey::Cv(CvKey::Version), Text),
            ),
            ("uri", ElementProp::Scalar(ScalarKey::Cv(CvKey::Uri), Text)),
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
        value: Some(("param", ScalarKey::Database(DatabaseKey::Database), Param)),
        props: &[
            (
                "prefix",
                ElementProp::Scalar(ScalarKey::Database(DatabaseKey::Prefix), Text),
            ),
            (
                "version",
                ElementProp::Scalar(ScalarKey::Database(DatabaseKey::Version), Text),
            ),
            (
                "uri",
                ElementProp::Scalar(ScalarKey::Database(DatabaseKey::Uri), Text),
            ),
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
