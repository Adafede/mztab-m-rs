//! Placing typed [`MtdValue`]s into indexed metadata element containers.

use super::{expect_kind, put, put_at};
use crate::id::{
    AssayId, ContactId, CvId, DatabaseId, InstrumentId, MsRunId, ProtocolId, SampleId, SoftwareId,
    StudyVariableGroupId, StudyVariableId,
};
use crate::meta::subkey::{
    AssayKey, ContactKey, CvKey, DatabaseKey, InstrumentKey, MsRunKey, ProtocolKey, SampleKey,
    SoftwareKey, StudyVariableGroupKey, StudyVariableKey,
};
use crate::model::meta_value::{InsertError, MtdValue};
use crate::model::metadata::Metadata;

macro_rules! put_elem_field {
    ($map:expr, $id:expr, $field:ident, $value:ident, $variant:ident) => {{
        let cell = expect_kind!($value, $variant);
        put(&mut $map.get_or_insert_default($id).$field, cell)
    }};
}

macro_rules! put_elem_at {
    ($map:expr, $id:expr, $field:ident, $sub_id:expr, $value:ident, $variant:ident) => {{
        let cell = expect_kind!($value, $variant);
        put_at(&mut $map.get_or_insert_default($id).$field, $sub_id, cell)
    }};
}

pub(super) fn software_value<'a>(
    meta: &mut Metadata<'a>,
    n: SoftwareId,
    k: SoftwareKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        SoftwareKey::Software => put_elem_field!(meta.software, n, param, value, Param),
        SoftwareKey::Setting(m) => put_elem_at!(meta.software, n, setting, m, value, Text),
    }
}

pub(super) fn contact_value<'a>(
    meta: &mut Metadata<'a>,
    n: ContactId,
    k: ContactKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    let cell = expect_kind!(value, Text);
    let contact = meta.contact.get_or_insert_default(n);
    put(
        match k {
            ContactKey::Name => &mut contact.name,
            ContactKey::Affiliation => &mut contact.affiliation,
            ContactKey::Email => &mut contact.email,
            ContactKey::Orcid => &mut contact.orcid,
        },
        cell,
    )
}

pub(super) fn protocol_value<'a>(
    meta: &mut Metadata<'a>,
    n: ProtocolId,
    k: ProtocolKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        ProtocolKey::Name => put_elem_field!(meta.protocol, n, name, value, Text),
        ProtocolKey::Description => put_elem_field!(meta.protocol, n, description, value, Text),
        ProtocolKey::Type => put_elem_field!(meta.protocol, n, type_, value, Param),
        ProtocolKey::Parameters => {
            put_elem_field!(meta.protocol, n, parameters, value, ExtendedParamList)
        }
    }
}

pub(super) fn cv_value<'a>(
    meta: &mut Metadata<'a>,
    n: CvId,
    k: CvKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    let cell = expect_kind!(value, Text);
    let cv = meta.cv.get_or_insert_default(n);
    put(
        match k {
            CvKey::Label => &mut cv.label,
            CvKey::FullName => &mut cv.full_name,
            CvKey::Version => &mut cv.version,
            CvKey::Uri => &mut cv.uri,
        },
        cell,
    )
}

pub(super) fn database_value<'a>(
    meta: &mut Metadata<'a>,
    n: DatabaseId,
    k: DatabaseKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        DatabaseKey::Database => put_elem_field!(meta.database, n, param, value, Param),
        DatabaseKey::Prefix => put_elem_field!(meta.database, n, prefix, value, Text),
        DatabaseKey::Version => put_elem_field!(meta.database, n, version, value, Text),
        DatabaseKey::Uri => put_elem_field!(meta.database, n, uri, value, Text),
    }
}

pub(super) fn instrument_value<'a>(
    meta: &mut Metadata<'a>,
    n: InstrumentId,
    k: InstrumentKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        InstrumentKey::Analyzer(m) => {
            put_elem_at!(meta.instrument, n, analyzer, m, value, ParamList)
        }
        InstrumentKey::Name => put_elem_field!(meta.instrument, n, name, value, Param),
        InstrumentKey::Source => put_elem_field!(meta.instrument, n, source, value, Param),
        InstrumentKey::Detector => put_elem_field!(meta.instrument, n, detector, value, Param),
    }
}

pub(super) fn sample_value<'a>(
    meta: &mut Metadata<'a>,
    n: SampleId,
    k: SampleKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        SampleKey::Name => put_elem_field!(meta.sample, n, name, value, Text),
        SampleKey::Description => put_elem_field!(meta.sample, n, description, value, Text),
        SampleKey::Species(m) => put_elem_at!(meta.sample, n, species, m, value, ParamList),
        SampleKey::Tissue(m) => put_elem_at!(meta.sample, n, tissue, m, value, ParamList),
        SampleKey::CellType(m) => put_elem_at!(meta.sample, n, cell_type, m, value, ParamList),
        SampleKey::Disease(m) => put_elem_at!(meta.sample, n, disease, m, value, ParamList),
        SampleKey::Custom(m) => put_elem_at!(meta.sample, n, custom, m, value, ParamList),
    }
}

pub(super) fn ms_run_value<'a>(
    meta: &mut Metadata<'a>,
    n: MsRunId,
    k: MsRunKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        MsRunKey::Location => put_elem_field!(meta.ms_run, n, location, value, Text),
        MsRunKey::Hash => put_elem_field!(meta.ms_run, n, hash, value, Text),
        MsRunKey::UsiIdentifier => put_elem_field!(meta.ms_run, n, usi_identifier, value, Text),
        MsRunKey::InstrumentRef => {
            put_elem_field!(meta.ms_run, n, instrument_ref, value, InstrumentRef)
        }
        MsRunKey::Format => put_elem_field!(meta.ms_run, n, format, value, Param),
        MsRunKey::IdFormat => put_elem_field!(meta.ms_run, n, id_format, value, Param),
        MsRunKey::HashMethod => put_elem_field!(meta.ms_run, n, hash_method, value, Param),
        MsRunKey::Parameters => {
            put_elem_field!(meta.ms_run, n, parameters, value, ExtendedParamList)
        }
        MsRunKey::FragmentationMethod(m) => {
            put_elem_at!(meta.ms_run, n, fragmentation_method, m, value, ParamList)
        }
        MsRunKey::ScanPolarity(m) => {
            put_elem_at!(meta.ms_run, n, scan_polarity, m, value, ParamList)
        }
    }
}

pub(super) fn assay_value<'a>(
    meta: &mut Metadata<'a>,
    n: AssayId,
    k: AssayKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        AssayKey::Name => put_elem_field!(meta.assay, n, name, value, Text),
        AssayKey::ExternalUri => put_elem_field!(meta.assay, n, external_uri, value, Text),
        AssayKey::Custom(m) => put_elem_at!(meta.assay, n, custom, m, value, ParamList),
        AssayKey::SampleRef => put_elem_field!(meta.assay, n, sample_ref, value, SampleRef),
        AssayKey::MsRunRef => put_elem_field!(meta.assay, n, ms_run_ref, value, MsRunRefs),
        AssayKey::ProtocolRefs => {
            put_elem_field!(meta.assay, n, protocol_refs, value, ProtocolRefs)
        }
        AssayKey::Parameters => {
            put_elem_field!(meta.assay, n, parameters, value, ExtendedParamList)
        }
    }
}

pub(super) fn study_variable_value<'a>(
    meta: &mut Metadata<'a>,
    n: StudyVariableId,
    k: StudyVariableKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        StudyVariableKey::Name => put_elem_field!(meta.study_variable, n, name, value, Text),
        StudyVariableKey::Description => {
            put_elem_field!(meta.study_variable, n, description, value, Text)
        }
        StudyVariableKey::AssayRefs => {
            put_elem_field!(meta.study_variable, n, assay_refs, value, AssayRefs)
        }
        StudyVariableKey::MsRunRefs => {
            put_elem_field!(meta.study_variable, n, ms_run_refs, value, MsRunRefs)
        }
        StudyVariableKey::AverageFunction => {
            put_elem_field!(meta.study_variable, n, average_function, value, Param)
        }
        StudyVariableKey::VariationFunction => {
            put_elem_field!(meta.study_variable, n, variation_function, value, Param)
        }
        StudyVariableKey::Factors => {
            put_elem_field!(meta.study_variable, n, factors, value, ParamList)
        }
    }
}

pub(super) fn study_variable_group_value<'a>(
    meta: &mut Metadata<'a>,
    n: StudyVariableGroupId,
    k: StudyVariableGroupKey,
    value: MtdValue<'a>,
) -> Result<(), InsertError> {
    match k {
        StudyVariableGroupKey::Group => {
            put_elem_field!(meta.study_variable_group, n, param, value, Param)
        }
        StudyVariableGroupKey::Description => {
            put_elem_field!(meta.study_variable_group, n, description, value, Text)
        }
        StudyVariableGroupKey::Type => {
            put_elem_field!(meta.study_variable_group, n, type_, value, Param)
        }
        StudyVariableGroupKey::Datatype => {
            put_elem_field!(meta.study_variable_group, n, datatype, value, Datatype)
        }
        StudyVariableGroupKey::Unit => {
            put_elem_field!(meta.study_variable_group, n, unit, value, Param)
        }
        StudyVariableGroupKey::StudyVariableRefs => put_elem_field!(
            meta.study_variable_group,
            n,
            study_variable_refs,
            value,
            StudyVariableRefs
        ),
    }
}
