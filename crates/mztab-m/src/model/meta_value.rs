//! Typed metadata value variants, borrowed views, and [`InsertError`].

use core::fmt;

use super::List;
use super::colunit::ColUnit;
use crate::id::{AssayId, InstrumentId, MsRunId, ProtocolId, SampleId, StudyVariableId};
use crate::meta::key::MtdKey;
use crate::param::{ExtendedParam, Param};
use crate::value::cell::Cell;
use crate::value::text::{Raw, Text};
use crate::vocab::field::{Datatype, PublicationItem};
use crate::vocab::profile::Profile;
use crate::vocab::version::Version;

/// A typed metadata value. Each variant matches one [`ValueKind`](crate::meta::key::ValueKind).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MtdValue<'a> {
    /// `ValueKind::Version`.
    Version(Cell<'a, Version>),
    /// `ValueKind::Profile`.
    Profile(Cell<'a, Profile>),
    /// `ValueKind::Datatype`.
    Datatype(Cell<'a, Datatype>),
    /// `ValueKind::Text`.
    Text(Cell<'a, Text<'a>>),
    /// `ValueKind::Param`.
    Param(Cell<'a, Param<'a>>),
    /// `ValueKind::ParamList`.
    ParamList(Cell<'a, List<'a, Param<'a>>>),
    /// `ValueKind::ExtendedParamList`.
    ExtendedParamList(Cell<'a, List<'a, ExtendedParam<'a>>>),
    /// `ValueKind::Publication`.
    Publication(Cell<'a, List<'a, PublicationItem<'a>>>),
    /// `ValueKind::InstrumentRef`.
    InstrumentRef(Cell<'a, InstrumentId>),
    /// `ValueKind::SampleRef`.
    SampleRef(Cell<'a, SampleId>),
    /// `ValueKind::MsRunRefs`.
    MsRunRefs(Cell<'a, List<'a, MsRunId>>),
    /// `ValueKind::ProtocolRefs`.
    ProtocolRefs(Cell<'a, List<'a, ProtocolId>>),
    /// `ValueKind::AssayRefs`.
    AssayRefs(Cell<'a, List<'a, AssayId>>),
    /// `ValueKind::StudyVariableRefs`.
    StudyVariableRefs(Cell<'a, List<'a, StudyVariableId>>),
    /// `ValueKind::ColUnit`.
    ColUnit(Cell<'a, ColUnit<'a>>),
}

/// Why [`Metadata::insert`](crate::Metadata::insert) did not place a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InsertError {
    /// The key already has a value. Only `colunit-*` keys repeat.
    Occupied,
    /// The value is not of the key's [`ValueKind`](crate::ValueKind).
    WrongKind,
}

impl fmt::Display for InsertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Occupied => "metadata key already has a value",
            Self::WrongKind => "metadata value does not match the key kind",
        })
    }
}

impl core::error::Error for InsertError {}

/// One `MTD` line: the key and value as written, and their typed form.
///
/// `typed` is `None` when the key is unknown; the line then belongs in
/// [`Metadata::unknown`](crate::Metadata::unknown).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MtdEntry<'a> {
    /// The key cell, as written.
    pub key: Raw<'a>,
    /// The value cell, as written (empty if the line has no value cell).
    pub value: Raw<'a>,
    /// Everything after the value cell, starting with its tab; usually
    /// empty, sometimes a run of empty cells.
    pub trailing: Raw<'a>,
    /// The parsed key and typed value.
    pub typed: Option<(MtdKey, MtdValue<'a>)>,
}

/// A borrowed metadata value, as [`Metadata::entries`](crate::Metadata::entries) lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueRef<'r, 'a> {
    /// See [`MtdValue::Version`].
    Version(&'r Cell<'a, Version>),
    /// See [`MtdValue::Profile`].
    Profile(&'r Cell<'a, Profile>),
    /// See [`MtdValue::Datatype`].
    Datatype(&'r Cell<'a, Datatype>),
    /// See [`MtdValue::Text`].
    Text(&'r Cell<'a, Text<'a>>),
    /// See [`MtdValue::Param`].
    Param(&'r Cell<'a, Param<'a>>),
    /// See [`MtdValue::ParamList`].
    ParamList(&'r Cell<'a, List<'a, Param<'a>>>),
    /// See [`MtdValue::ExtendedParamList`].
    ExtendedParamList(&'r Cell<'a, List<'a, ExtendedParam<'a>>>),
    /// See [`MtdValue::Publication`].
    Publication(&'r Cell<'a, List<'a, PublicationItem<'a>>>),
    /// See [`MtdValue::InstrumentRef`].
    InstrumentRef(&'r Cell<'a, InstrumentId>),
    /// See [`MtdValue::SampleRef`].
    SampleRef(&'r Cell<'a, SampleId>),
    /// See [`MtdValue::MsRunRefs`].
    MsRunRefs(&'r Cell<'a, List<'a, MsRunId>>),
    /// See [`MtdValue::ProtocolRefs`].
    ProtocolRefs(&'r Cell<'a, List<'a, ProtocolId>>),
    /// See [`MtdValue::AssayRefs`].
    AssayRefs(&'r Cell<'a, List<'a, AssayId>>),
    /// See [`MtdValue::StudyVariableRefs`].
    StudyVariableRefs(&'r Cell<'a, List<'a, StudyVariableId>>),
    /// See [`MtdValue::ColUnit`].
    ColUnit(&'r Cell<'a, ColUnit<'a>>),
}

impl MtdValue<'_> {
    /// The value, borrowed.
    pub(crate) const fn as_ref(&self) -> ValueRef<'_, '_> {
        match self {
            Self::Version(c) => ValueRef::Version(c),
            Self::Profile(c) => ValueRef::Profile(c),
            Self::Datatype(c) => ValueRef::Datatype(c),
            Self::Text(c) => ValueRef::Text(c),
            Self::Param(c) => ValueRef::Param(c),
            Self::ParamList(c) => ValueRef::ParamList(c),
            Self::ExtendedParamList(c) => ValueRef::ExtendedParamList(c),
            Self::Publication(c) => ValueRef::Publication(c),
            Self::InstrumentRef(c) => ValueRef::InstrumentRef(c),
            Self::SampleRef(c) => ValueRef::SampleRef(c),
            Self::MsRunRefs(c) => ValueRef::MsRunRefs(c),
            Self::ProtocolRefs(c) => ValueRef::ProtocolRefs(c),
            Self::AssayRefs(c) => ValueRef::AssayRefs(c),
            Self::StudyVariableRefs(c) => ValueRef::StudyVariableRefs(c),
            Self::ColUnit(c) => ValueRef::ColUnit(c),
        }
    }

    /// An empty invalid cell of `kind`, for a metadata line missing cell 3.
    pub(crate) const fn empty_invalid(kind: crate::meta::key::ValueKind) -> Self {
        use crate::meta::key::ValueKind as K;
        const fn empty<'a, T>() -> Cell<'a, T> {
            Cell::Invalid(Raw::new(""))
        }
        match kind {
            K::Version => Self::Version(empty()),
            K::Profile => Self::Profile(empty()),
            K::Datatype => Self::Datatype(empty()),
            K::Text => Self::Text(empty()),
            K::Param => Self::Param(empty()),
            K::ParamList => Self::ParamList(empty()),
            K::ExtendedParamList => Self::ExtendedParamList(empty()),
            K::Publication => Self::Publication(empty()),
            K::InstrumentRef => Self::InstrumentRef(empty()),
            K::SampleRef => Self::SampleRef(empty()),
            K::MsRunRefs => Self::MsRunRefs(empty()),
            K::ProtocolRefs => Self::ProtocolRefs(empty()),
            K::AssayRefs => Self::AssayRefs(empty()),
            K::StudyVariableRefs => Self::StudyVariableRefs(empty()),
            K::ColUnit => Self::ColUnit(empty()),
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{InsertError, MtdValue, ValueRef};
    use crate::meta::key::ValueKind as K;
    use alloc::string::ToString as _;

    #[test]
    fn insert_error_implements_display_and_error() {
        let err: &dyn core::error::Error = &InsertError::Occupied;
        assert_eq!(err.to_string(), "metadata key already has a value");
        let wrong: &dyn core::error::Error = &InsertError::WrongKind;
        assert_eq!(
            wrong.to_string(),
            "metadata value does not match the key kind"
        );
    }

    #[test]
    fn empty_invalid_covers_all_value_kinds() {
        let kinds = [
            K::Version,
            K::Profile,
            K::Datatype,
            K::Text,
            K::Param,
            K::ParamList,
            K::ExtendedParamList,
            K::Publication,
            K::InstrumentRef,
            K::SampleRef,
            K::MsRunRefs,
            K::ProtocolRefs,
            K::AssayRefs,
            K::StudyVariableRefs,
            K::ColUnit,
        ];
        for kind in kinds {
            let val = MtdValue::empty_invalid(kind);
            let is_empty_invalid = match val.as_ref() {
                ValueRef::Version(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::Profile(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::Datatype(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::Text(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::Param(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::ParamList(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::ExtendedParamList(c) => {
                    c.invalid().is_some_and(|r| r.as_str().is_empty())
                }
                ValueRef::Publication(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::InstrumentRef(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::SampleRef(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::MsRunRefs(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::ProtocolRefs(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::AssayRefs(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
                ValueRef::StudyVariableRefs(c) => {
                    c.invalid().is_some_and(|r| r.as_str().is_empty())
                }
                ValueRef::ColUnit(c) => c.invalid().is_some_and(|r| r.as_str().is_empty()),
            };
            assert!(is_empty_invalid, "{kind:?}");
        }
    }
}
