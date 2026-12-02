//! Placing typed [`MtdValue`]s into [`Metadata`].

mod elements;

use super::Field;
use super::colunit::ColUnit;
use super::meta_value::{InsertError, MtdValue};
use super::metadata::Metadata;
use crate::id::IndexMap;
use crate::meta::key::MtdKey;
use crate::param::Param;
use crate::value::cell::Cell;

/// Places `cell` in an empty field.
fn put<'a, T>(slot: &mut Field<'a, T>, cell: Cell<'a, T>) -> Result<(), InsertError> {
    if slot.is_some() {
        return Err(InsertError::Occupied);
    }
    *slot = Some(cell);
    Ok(())
}

/// Places `cell` at an unused index.
fn put_at<'a, K: Ord + Copy, T>(
    map: &mut IndexMap<K, Cell<'a, T>>,
    key: K,
    cell: Cell<'a, T>,
) -> Result<(), InsertError> {
    if map.contains_key(key) {
        return Err(InsertError::Occupied);
    }
    map.insert(key, cell);
    Ok(())
}

macro_rules! expect_kind {
    ($value:ident, $variant:ident) => {
        match $value {
            MtdValue::$variant(cell) => cell,
            _ => return Err(InsertError::WrongKind),
        }
    };
}
use expect_kind;

fn put_param<'a>(slot: &mut Field<'a, Param<'a>>, v: MtdValue<'a>) -> Result<(), InsertError> {
    put(slot, expect_kind!(v, Param))
}

fn push_col<'a>(
    list: &mut alloc::vec::Vec<Cell<'a, ColUnit<'a>>>,
    v: MtdValue<'a>,
) -> Result<(), InsertError> {
    list.push(expect_kind!(v, ColUnit));
    Ok(())
}

pub(super) fn insert_value<'a>(
    m: &mut Metadata<'a>,
    key: MtdKey,
    v: MtdValue<'a>,
) -> Result<(), InsertError> {
    match key {
        MtdKey::Version => put(&mut m.version, expect_kind!(v, Version)),
        MtdKey::Profile => put(&mut m.profile, expect_kind!(v, Profile)),
        MtdKey::Id => put(&mut m.id, expect_kind!(v, Text)),
        MtdKey::Title => put(&mut m.title, expect_kind!(v, Text)),
        MtdKey::Description => put(&mut m.description, expect_kind!(v, Text)),
        MtdKey::SampleProcessing(n) => {
            put_at(&mut m.sample_processing, n, expect_kind!(v, ParamList))
        }
        MtdKey::Instrument(n, k) => elements::instrument_value(m, n, k, v),
        MtdKey::Software(n, k) => elements::software_value(m, n, k, v),
        MtdKey::Publication(n) => put_at(&mut m.publication, n, expect_kind!(v, Publication)),
        MtdKey::Contact(n, k) => elements::contact_value(m, n, k, v),
        MtdKey::Uri(n) => put_at(&mut m.uri, n, expect_kind!(v, Text)),
        MtdKey::ExternalStudyUri(n) => put_at(&mut m.external_study_uri, n, expect_kind!(v, Text)),
        MtdKey::QuantificationMethod => put_param(&mut m.quantification_method, v),
        MtdKey::Sample(n, k) => elements::sample_value(m, n, k, v),
        MtdKey::MsRun(n, k) => elements::ms_run_value(m, n, k, v),
        MtdKey::Assay(n, k) => elements::assay_value(m, n, k, v),
        MtdKey::StudyVariable(n, k) => elements::study_variable_value(m, n, k, v),
        MtdKey::StudyVariableGroup(n, k) => elements::study_variable_group_value(m, n, k, v),
        MtdKey::Custom(n) => put_at(&mut m.custom, n, expect_kind!(v, ParamList)),
        MtdKey::Cv(n, k) => elements::cv_value(m, n, k, v),
        MtdKey::SmallMoleculeQuantificationUnit => {
            put_param(&mut m.small_molecule_quantification_unit, v)
        }
        MtdKey::SmallMoleculeFeatureQuantificationUnit => {
            put_param(&mut m.small_molecule_feature_quantification_unit, v)
        }
        MtdKey::SmallMoleculeIdentificationReliability => {
            put_param(&mut m.small_molecule_identification_reliability, v)
        }
        MtdKey::Database(n, k) => elements::database_value(m, n, k, v),
        MtdKey::DerivatizationAgent(n) => {
            put_at(&mut m.derivatization_agent, n, expect_kind!(v, ParamList))
        }
        MtdKey::IdConfidenceMeasure(n) => {
            put_at(&mut m.id_confidence_measure, n, expect_kind!(v, ParamList))
        }
        MtdKey::Protocol(n, k) => elements::protocol_value(m, n, k, v),
        MtdKey::ColunitSmallMolecule => push_col(&mut m.colunit_small_molecule, v),
        MtdKey::ColunitSmallMoleculeFeature => push_col(&mut m.colunit_small_molecule_feature, v),
        MtdKey::ColunitSmallMoleculeEvidence => push_col(&mut m.colunit_small_molecule_evidence, v),
    }
}
