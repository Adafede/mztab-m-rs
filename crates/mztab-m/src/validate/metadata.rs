//! Metadata validation: version, profile, mandatory/profile-dependent fields,
//! contiguous index gaps, references, study-variable groups, and values.

mod mandatory;
mod refs;
mod values;

use super::label;
use super::report::{Report, Site};
use crate::diag::code::Code;
use crate::diag::finding::Detail;
use crate::id::{
    AssayId, ContactId, CvId, DatabaseId, IdConfidenceMeasureId, InstrumentId, Ix, MsRunId,
    ProtocolId, PublicationId, SampleId, SoftwareId, StudyVariableGroupId, StudyVariableId,
};
use crate::meta::key::MtdKey;
use crate::meta::subkey::{AssayKey, InstrumentKey, MsRunKey, SampleKey, SoftwareKey};
use crate::model::Field;
use crate::model::document::MzTab;
use crate::vocab::profile::Profile;
use crate::vocab::version::RuleSet;

pub(super) fn check(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    version(mztab, report);
    profile(mztab, rules, report);
    mandatory::check(mztab, rules, report);
    gaps(mztab, report);
    refs::references(mztab, report);
    refs::groups(mztab, report);
    values::check(mztab, report);
}

/// Whether a field holds something other than `null` (a value, or text
/// that failed to type, which the reader reports).
pub(super) fn present<T>(field: &Field<'_, T>) -> bool {
    field.as_ref().is_some_and(|cell| !cell.is_null())
}

pub(super) fn missing(report: &mut Report<'_, '_>, site: Site, key: MtdKey) {
    report.add(Code::MissingField, site, Detail::Key(key));
}

fn version(mztab: &MzTab<'_>, report: &mut Report<'_, '_>) {
    match mztab.metadata.version.as_ref() {
        None | Some(crate::value::cell::Cell::Null) => {
            missing(report, Site::Document, MtdKey::Version);
        }
        Some(cell) => {
            if cell.value().is_some_and(|v| !v.is_known()) {
                report.add(
                    Code::UnknownVersion,
                    Site::Value(MtdKey::Version),
                    Detail::None,
                );
            }
        }
    }
    if !present(&mztab.metadata.id) {
        missing(report, Site::Document, MtdKey::Id);
    }
}

fn profile(mztab: &MzTab<'_>, rules: RuleSet, report: &mut Report<'_, '_>) {
    let declared = mztab
        .metadata
        .profile
        .as_ref()
        .and_then(|cell| cell.value())
        .copied();
    let inferred = mztab.inferred_profile();
    if rules == RuleSet::V2_0 {
        // Profiles were introduced in 2.1: a 2.0 file only learns its
        // profile (DECISIONS J-12).
        if let Ok(profile) = inferred {
            report.add(
                Code::ProfileInferred,
                Site::Document,
                Detail::Profile(profile),
            );
        }
        return;
    }
    match (declared, inferred) {
        (_, Err(tables)) => {
            report.add(
                Code::ProhibitedProfile,
                Site::Header(crate::vocab::section::TableSection::Sme),
                Detail::Prohibited(tables),
            );
        }
        (None, Ok(profile)) => {
            report.add(
                Code::ProfileInferred,
                Site::Document,
                Detail::Profile(profile),
            );
            if profile == Profile::MSF {
                report.add(
                    Code::DiscouragedProfile,
                    Site::Document,
                    Detail::Profile(profile),
                );
            }
        }
        (Some(declared), Ok(profile)) => {
            if declared == Profile::MSF {
                report.add(
                    Code::DiscouragedProfile,
                    Site::Document,
                    Detail::Profile(declared),
                );
            }
            if declared != profile {
                report.add(
                    Code::ProfileMismatch,
                    Site::Value(MtdKey::Profile),
                    Detail::Profile(profile),
                );
            }
        }
    }
}

fn check_gap(
    report: &mut Report<'_, '_>,
    mut make_name: impl FnMut() -> alloc::borrow::Cow<'static, str>,
    indices: impl Iterator<Item = (u32, Site)>,
) {
    let mut name: Option<alloc::borrow::Cow<'static, str>> = None;
    let mut expected = 1_u32;
    for (index, site) in indices {
        if index > expected {
            let label_name = name.get_or_insert_with(&mut make_name);
            report.add(
                Code::IndexGap,
                site,
                label(alloc::format!("{label_name}[{expected}]")),
            );
        }
        expected = index.saturating_add(1);
    }
}

/// Element and repeatable-subelement indices that are not `1..=n`.
fn gaps(mztab: &MzTab<'_>, report: &mut Report<'_, '_>) {
    element_gaps(&mztab.metadata, report);
    subelement_gaps(&mztab.metadata, report);
}

fn element_gaps(m: &crate::model::metadata::Metadata<'_>, report: &mut Report<'_, '_>) {
    macro_rules! gap {
        ($field:ident, $id:ty) => {
            check_gap(
                report,
                || alloc::borrow::Cow::Borrowed(stringify!($field)),
                m.$field.keys().map(|k| {
                    (
                        <$id>::get(k),
                        Site::Element(stringify!($field), <$id>::get(k)),
                    )
                }),
            );
        };
    }
    gap!(sample_processing, Ix);
    gap!(instrument, InstrumentId);
    gap!(software, SoftwareId);
    gap!(publication, PublicationId);
    gap!(contact, ContactId);
    gap!(uri, Ix);
    gap!(external_study_uri, Ix);
    gap!(sample, SampleId);
    gap!(ms_run, MsRunId);
    gap!(assay, AssayId);
    gap!(study_variable, StudyVariableId);
    gap!(study_variable_group, StudyVariableGroupId);
    gap!(protocol, ProtocolId);
    gap!(custom, Ix);
    gap!(cv, CvId);
    gap!(database, DatabaseId);
    gap!(derivatization_agent, Ix);
    gap!(id_confidence_measure, IdConfidenceMeasureId);
}

fn subelement_gaps(m: &crate::model::metadata::Metadata<'_>, report: &mut Report<'_, '_>) {
    macro_rules! subgap {
        ($parent:expr, $id:expr, $sub:expr, $label:expr, $make_key:expr) => {
            check_gap(
                report,
                || {
                    alloc::borrow::Cow::Owned(alloc::format!(
                        "{}[{}]-{}",
                        $parent,
                        $id.get(),
                        $label
                    ))
                },
                $sub.keys().map(|k| (k.get(), Site::Value($make_key(k)))),
            );
        };
    }
    for (id, inst) in m.instrument.iter() {
        subgap!("instrument", id, inst.analyzer, "analyzer", |k| {
            MtdKey::Instrument(id, InstrumentKey::Analyzer(k))
        });
    }
    for (id, sw) in m.software.iter() {
        subgap!("software", id, sw.setting, "setting", |k| {
            MtdKey::Software(id, SoftwareKey::Setting(k))
        });
    }
    for (id, sample) in m.sample.iter() {
        subgap!("sample", id, sample.species, "species", |k| {
            MtdKey::Sample(id, SampleKey::Species(k))
        });
        subgap!("sample", id, sample.tissue, "tissue", |k| {
            MtdKey::Sample(id, SampleKey::Tissue(k))
        });
        subgap!("sample", id, sample.cell_type, "cell_type", |k| {
            MtdKey::Sample(id, SampleKey::CellType(k))
        });
        subgap!("sample", id, sample.disease, "disease", |k| {
            MtdKey::Sample(id, SampleKey::Disease(k))
        });
        subgap!("sample", id, sample.custom, "custom", |k| {
            MtdKey::Sample(id, SampleKey::Custom(k))
        });
    }
    for (id, run) in m.ms_run.iter() {
        subgap!(
            "ms_run",
            id,
            run.fragmentation_method,
            "fragmentation_method",
            |k| MtdKey::MsRun(id, MsRunKey::FragmentationMethod(k))
        );
        subgap!("ms_run", id, run.scan_polarity, "scan_polarity", |k| {
            MtdKey::MsRun(id, MsRunKey::ScanPolarity(k))
        });
    }
    for (id, assay) in m.assay.iter() {
        subgap!("assay", id, assay.custom, "custom", |k| {
            MtdKey::Assay(id, AssayKey::Custom(k))
        });
    }
}
