//! Direct validation and JSCH JSON serialization of [`Metadata`].

use core::fmt;

use super::emit::{JsonWriter, ListChecker, ListItemCheck, check_opt_invalid, check_raw};
use super::unwritable;
use crate::id::{ElementId, IndexMap, IndexedKey, Ix};
use crate::meta::key::MtdKey;
use crate::meta::subkey::{AssayKey, InstrumentKey, MsRunKey, SampleKey, SoftwareKey};
use crate::model::List;
use crate::model::meta_value::ValueRef;
use crate::model::metadata::{
    Assay, Contact, Cv, Database, Instrument, Metadata, MsRun, Protocol, Sample, Software,
    StudyVariable, StudyVariableGroup,
};
use crate::param::Param;
use crate::value::NULL;
use crate::value::cell::Cell;
use crate::value::text::{Raw, Text};
use crate::write::error::WriteError;
use crate::write::render::check_list_write;

/// Padding beyond this many `null`s makes a model unwritable.
const MAX_PADDING: u32 = 1024;

/// Validates `meta` for JSON/TSV writability and returns its canonical line count.
pub(super) fn validate_metadata(meta: &Metadata<'_>) -> Result<u32, WriteError> {
    let entries = meta.entries();
    for (idx, (_key, value)) in entries.iter().enumerate() {
        let line = u32::try_from(idx + 1).unwrap_or(u32::MAX);
        check_value_ref(line, *value)?;
    }
    let unknown_start = u32::try_from(entries.len() + 1).unwrap_or(u32::MAX);
    for (i, (key, val)) in meta.unknown.iter().enumerate() {
        let line = unknown_start.saturating_add(u32::try_from(i).unwrap_or(u32::MAX));
        check_raw(line, key.as_str(), false)?;
        check_raw(line, val.as_str(), true)?;
    }
    if !meta.unknown.is_empty() {
        return Err(unwritable(unknown_start, "metadata key has no JSON form"));
    }
    check_all_padding(meta, &entries)?;
    Ok(u32::try_from(entries.len()).unwrap_or(u32::MAX))
}

fn check_value_ref(line: u32, value: ValueRef<'_, '_>) -> Result<(), WriteError> {
    match value {
        ValueRef::Version(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::Profile(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::Datatype(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::Text(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::Param(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::InstrumentRef(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::SampleRef(c) => check_opt_invalid(line, c.invalid(), true),
        ValueRef::ParamList(c) => check_list_cell(line, c, true, true, |_| ListItemCheck::Clean),
        ValueRef::Publication(c) => check_list_cell(line, c, false, true, |p| {
            ListItemCheck::Text(p.accession.as_str())
        }),
        ValueRef::MsRunRefs(c) => check_list_cell(line, c, false, true, |_| ListItemCheck::Clean),
        ValueRef::ProtocolRefs(c) => {
            check_list_cell(line, c, false, true, |_| ListItemCheck::Clean)
        }
        ValueRef::AssayRefs(c) => check_list_cell(line, c, false, true, |_| ListItemCheck::Clean),
        ValueRef::StudyVariableRefs(c) => {
            check_list_cell(line, c, false, true, |_| ListItemCheck::Clean)
        }
        ValueRef::ColUnit(c) => {
            if let Some(unit) = c.value()
                && unit.column.as_str().contains('=')
            {
                return Err(unwritable(line, "a unit column name containing `=`"));
            }
            check_opt_invalid(line, c.invalid(), true)
        }
    }
}

enum ListEntry<'a> {
    Null,
    Invalid(&'a Raw<'a>),
    Value(ListItemCheck<'a>),
}

fn check_list_entries(
    line: u32,
    brackets: bool,
    ends_line: bool,
    len: usize,
    first_is_null: bool,
    first_invalid: Option<&str>,
    entries: &mut dyn Iterator<Item = ListEntry<'_>>,
) -> Result<(), WriteError> {
    check_list_write(len, first_is_null, first_invalid)
        .map_err(|reason| unwritable(line, reason))?;
    let mut checker = ListChecker::new(line, brackets, ends_line);
    let last = len.saturating_sub(1);
    for (i, entry) in entries.enumerate() {
        let is_last = i == last;
        match entry {
            ListEntry::Invalid(raw) => checker.step_invalid(raw, is_last)?,
            ListEntry::Value(ListItemCheck::Text(s)) => checker.step_str(s, is_last)?,
            ListEntry::Null | ListEntry::Value(ListItemCheck::Clean) => {}
        }
    }
    Ok(())
}

pub(super) fn check_list_cell<'a, T>(
    line: u32,
    cell: &'a Cell<'a, List<'a, T>>,
    brackets: bool,
    ends_line: bool,
    item_text: impl Fn(&'a T) -> ListItemCheck<'a>,
) -> Result<(), WriteError> {
    match cell {
        Cell::Null => Ok(()),
        Cell::Invalid(raw) => super::emit::check_invalid(line, raw, ends_line),
        Cell::Value(items) => {
            let mut entries = items.iter().map(|item| match item {
                Cell::Null => ListEntry::Null,
                Cell::Invalid(raw) => ListEntry::Invalid(raw),
                Cell::Value(v) => ListEntry::Value(item_text(v)),
            });
            check_list_entries(
                line,
                brackets,
                ends_line,
                items.len(),
                items.first().is_some_and(Cell::is_null),
                items.first().and_then(Cell::invalid).map(Raw::as_str),
                &mut entries,
            )
        }
    }
}

fn check_all_padding(
    meta: &Metadata<'_>,
    entries: &[(MtdKey, ValueRef<'_, '_>)],
) -> Result<(), WriteError> {
    let mut err = Ok(());
    let mut check = |iter: &mut dyn Iterator<Item = (u32, bool, MtdKey)>| {
        if err.is_ok() {
            err = check_padding_iter(iter, entries);
        }
    };
    for (id, inst) in meta.instrument.iter() {
        check(&mut inst.analyzer.iter().map(|(m, cell)| {
            (
                m.get(),
                is_single_valid_param(cell),
                MtdKey::Instrument(id, InstrumentKey::Analyzer(m)),
            )
        }));
    }
    for (id, sample) in meta.sample.iter() {
        for (map, make) in [
            (&sample.custom, SampleKey::Custom as fn(Ix) -> SampleKey),
            (&sample.species, SampleKey::Species),
            (&sample.tissue, SampleKey::Tissue),
            (&sample.cell_type, SampleKey::CellType),
            (&sample.disease, SampleKey::Disease),
        ] {
            check(&mut map.iter().map(|(m, cell)| {
                (
                    m.get(),
                    is_single_valid_param(cell),
                    MtdKey::Sample(id, make(m)),
                )
            }));
        }
    }
    for (id, sw) in meta.software.iter() {
        check(&mut sw.setting.iter().map(|(m, _)| {
            (
                m.get(),
                false,
                MtdKey::Software(id, SoftwareKey::Setting(m)),
            )
        }));
    }
    check(&mut meta.derivatization_agent.iter().map(|(m, cell)| {
        (
            m.get(),
            is_single_valid_param(cell),
            MtdKey::DerivatizationAgent(m),
        )
    }));
    for (id, run) in meta.ms_run.iter() {
        for (map, make) in [
            (
                &run.fragmentation_method,
                MsRunKey::FragmentationMethod as fn(Ix) -> MsRunKey,
            ),
            (&run.scan_polarity, MsRunKey::ScanPolarity),
        ] {
            check(&mut map.iter().map(|(m, cell)| {
                (
                    m.get(),
                    is_single_valid_param(cell),
                    MtdKey::MsRun(id, make(m)),
                )
            }));
        }
    }
    for (id, assay) in meta.assay.iter() {
        check(&mut assay.custom.iter().map(|(m, cell)| {
            (
                m.get(),
                is_single_valid_param(cell),
                MtdKey::Assay(id, AssayKey::Custom(m)),
            )
        }));
    }
    check(
        &mut meta
            .custom
            .iter()
            .map(|(m, cell)| (m.get(), is_single_valid_param(cell), MtdKey::Custom(m))),
    );
    check(&mut meta.id_confidence_measure.iter().map(|(id, cell)| {
        (
            id.get(),
            is_single_valid_param(cell),
            MtdKey::IdConfidenceMeasure(id),
        )
    }));
    err
}

fn check_padding_iter(
    items: &mut dyn Iterator<Item = (u32, bool, MtdKey)>,
    entries: &[(MtdKey, ValueRef<'_, '_>)],
) -> Result<(), WriteError> {
    let mut len: u32 = 0;
    let mut padding: u32 = 0;
    for (index, is_param, key) in items {
        if is_param {
            len += 1;
            continue;
        }
        let missing = index.saturating_sub(1).saturating_sub(len);
        padding += missing;
        if padding > MAX_PADDING {
            let line = entries
                .iter()
                .position(|(k, _)| *k == key)
                .map_or(1, |i| u32::try_from(i + 1).unwrap_or(u32::MAX));
            return Err(unwritable(
                line,
                "indices too far apart to place in a JSON array",
            ));
        }
        len += missing + 1;
    }
    Ok(())
}

fn is_single_valid_param(cell: &Cell<'_, List<'_, Param<'_>>>) -> bool {
    matches!(cell, Cell::Value(list) if list.len() == 1 && list.first().is_some_and(|c| c.value().is_some()))
}

/// Writes `meta` as a JSCH JSON `metadata` object in schema key order.
pub(super) fn write_metadata(meta: &Metadata<'_>, w: &mut JsonWriter<'_>) {
    w.raw("{\"prefix\":\"MTD\"");
    write_field(w, "mzTab-version", |w| {
        write_display_cell(w, meta.version.as_ref());
    });
    write_field(w, "mzTab-ID", |w| w.meta_text(meta.id.as_ref()));
    write_field(w, "mzTab-profile", |w| {
        write_display_cell(w, meta.profile.as_ref());
    });
    write_field(w, "title", |w| w.meta_text(meta.title.as_ref()));
    write_field(w, "description", |w| w.meta_text(meta.description.as_ref()));
    write_field(w, "contact", |w| write_contacts(w, &meta.contact));
    write_field(w, "publication", |w| {
        write_elements(
            w,
            &meta.publication,
            |_| true,
            |w, cell| {
                w.raw(",\"publication_items\":");
                w.meta_publications(cell);
            },
        );
    });
    write_field(w, "uri", |w| write_uri_elements(w, &meta.uri));
    write_field(w, "external_study_uri", |w| {
        write_uri_elements(w, &meta.external_study_uri);
    });
    write_field(w, "instrument", |w| write_instruments(w, &meta.instrument));
    write_field(w, "quantification_method", |w| {
        w.meta_param(meta.quantification_method.as_ref());
    });
    write_field(w, "sample", |w| write_samples(w, &meta.sample));
    write_field(w, "protocol", |w| write_protocols(w, &meta.protocol));
    write_field(w, "sample_processing", |w| {
        write_elements(
            w,
            &meta.sample_processing,
            |_| true,
            |w, cell| {
                w.raw(",\"sample_processing\":");
                w.meta_params(Some(cell));
            },
        );
    });
    write_field(w, "software", |w| write_software(w, &meta.software));
    write_field(w, "derivatization_agent", |w| {
        write_positioned_params(w, &meta.derivatization_agent);
    });
    write_field(w, "ms_run", |w| write_ms_runs(w, &meta.ms_run));
    write_field(w, "assay", |w| write_assays(w, &meta.assay));
    write_field(w, "study_variable_group", |w| {
        write_sv_groups(w, &meta.study_variable_group);
    });
    write_field(w, "study_variable", |w| {
        write_study_variables(w, &meta.study_variable);
    });
    write_field(w, "custom", |w| write_positioned_params(w, &meta.custom));
    write_field(w, "cv", |w| write_cvs(w, &meta.cv));
    write_field(w, "small_molecule-quantification_unit", |w| {
        w.meta_param(meta.small_molecule_quantification_unit.as_ref());
    });
    write_field(w, "small_molecule_feature-quantification_unit", |w| {
        w.meta_param(meta.small_molecule_feature_quantification_unit.as_ref());
    });
    write_field(w, "small_molecule-identification_reliability", |w| {
        w.meta_param(meta.small_molecule_identification_reliability.as_ref());
    });
    write_field(w, "database", |w| write_databases(w, &meta.database));
    write_field(w, "id_confidence_measure", |w| {
        write_positioned_params(w, &meta.id_confidence_measure);
    });
    write_field(w, "colunit-small_molecule", |w| {
        write_colunits(w, &meta.colunit_small_molecule);
    });
    write_field(w, "colunit-small_molecule_feature", |w| {
        write_colunits(w, &meta.colunit_small_molecule_feature);
    });
    write_field(w, "colunit-small_molecule_evidence", |w| {
        write_colunits(w, &meta.colunit_small_molecule_evidence);
    });
    w.char('}');
}

fn write_field(w: &mut JsonWriter<'_>, key: &str, write_val: impl FnOnce(&mut JsonWriter<'_>)) {
    w.char(',');
    w.str(key);
    w.char(':');
    write_val(w);
}

fn write_display_cell<T: fmt::Display>(w: &mut JsonWriter<'_>, field: Option<&Cell<'_, T>>) {
    w.meta_display(match field {
        None => None,
        Some(Cell::Null) => Some(Err(NULL)),
        Some(Cell::Value(v)) => Some(Ok(v as &dyn fmt::Display)),
        Some(Cell::Invalid(r)) => Some(Err(r.as_str())),
    });
}

fn write_ref_cell<I: ElementId>(w: &mut JsonWriter<'_>, field: Option<&Cell<'_, I>>) {
    match field {
        None => w.meta_ref(None),
        Some(Cell::Null) => w.meta_ref(Some(Err(NULL))),
        Some(Cell::Value(id)) => w.meta_ref(Some(Ok(id.index()))),
        Some(Cell::Invalid(r)) => w.meta_ref(Some(Err(r.as_str()))),
    }
}

fn write_refs_cell<I: ElementId + fmt::Display>(
    w: &mut JsonWriter<'_>,
    field: Option<&Cell<'_, List<'_, I>>>,
) {
    match field {
        None => w.raw("null"),
        Some(Cell::Null) => w.raw("\"null\""),
        Some(Cell::Invalid(r)) => w.str(r.as_str()),
        Some(Cell::Value(list)) => {
            if let Some(ids) = list
                .iter()
                .map(|c| c.value().map(|id| id.index()))
                .collect::<Option<alloc::vec::Vec<_>>>()
            {
                w.char('[');
                for (i, id) in ids.iter().enumerate() {
                    if i > 0 {
                        w.char(',');
                    }
                    w.u32(*id);
                }
                w.char(']');
            } else {
                w.write_joined_tsv(list);
            }
        }
    }
}

fn write_elements<K: IndexedKey + Ord + Copy, V>(
    w: &mut JsonWriter<'_>,
    map: &IndexMap<K, V>,
    active: impl Fn(&V) -> bool,
    mut write_props: impl FnMut(&mut JsonWriter<'_>, &V),
) {
    let mut any = false;
    for (id, value) in map.iter() {
        if !active(value) {
            continue;
        }
        w.char(if any { ',' } else { '[' });
        any = true;
        w.raw("{\"id\":");
        w.u32(id.index());
        write_props(w, value);
        w.char('}');
    }
    if any {
        w.char(']');
    } else {
        w.raw("null");
    }
}

fn write_uri_elements(w: &mut JsonWriter<'_>, map: &IndexMap<Ix, Cell<'_, Text<'_>>>) {
    write_elements(
        w,
        map,
        |_| true,
        |w, cell| {
            w.raw(",\"value\":");
            write_text_cell_in_meta(w, cell);
        },
    );
}

fn write_text_cell_in_meta(w: &mut JsonWriter<'_>, cell: &Cell<'_, Text<'_>>) {
    match cell {
        Cell::Null => w.raw("\"null\""),
        Cell::Value(t) => w.str(t.as_str()),
        Cell::Invalid(r) => w.str(r.as_str()),
    }
}

fn write_contacts(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::ContactId, Contact<'_>>) {
    write_elements(
        w,
        map,
        |c| c.name.is_some() || c.affiliation.is_some() || c.email.is_some() || c.orcid.is_some(),
        |w, c| {
            write_field(w, "name", |w| w.meta_text(c.name.as_ref()));
            write_field(w, "affiliation", |w| w.meta_text(c.affiliation.as_ref()));
            write_field(w, "email", |w| w.meta_text(c.email.as_ref()));
            write_field(w, "orcid", |w| w.meta_text(c.orcid.as_ref()));
        },
    );
}

fn write_instruments(
    w: &mut JsonWriter<'_>,
    map: &IndexMap<crate::id::InstrumentId, Instrument<'_>>,
) {
    write_elements(
        w,
        map,
        |x| {
            x.name.is_some() || x.source.is_some() || !x.analyzer.is_empty() || x.detector.is_some()
        },
        |w, x| {
            write_field(w, "name", |w| w.meta_param(x.name.as_ref()));
            write_field(w, "source", |w| w.meta_param(x.source.as_ref()));
            write_field(w, "analyzer", |w| write_positioned_params(w, &x.analyzer));
            write_field(w, "detector", |w| w.meta_param(x.detector.as_ref()));
        },
    );
}

fn write_samples(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::SampleId, Sample<'_>>) {
    write_elements(
        w,
        map,
        |s| {
            s.name.is_some()
                || !s.custom.is_empty()
                || !s.species.is_empty()
                || !s.tissue.is_empty()
                || !s.cell_type.is_empty()
                || !s.disease.is_empty()
                || s.description.is_some()
        },
        |w, s| {
            write_field(w, "name", |w| w.meta_text(s.name.as_ref()));
            write_field(w, "custom", |w| write_positioned_params(w, &s.custom));
            write_field(w, "species", |w| write_positioned_params(w, &s.species));
            write_field(w, "tissue", |w| write_positioned_params(w, &s.tissue));
            write_field(w, "cell_type", |w| write_positioned_params(w, &s.cell_type));
            write_field(w, "disease", |w| write_positioned_params(w, &s.disease));
            write_field(w, "description", |w| w.meta_text(s.description.as_ref()));
        },
    );
}

fn write_protocols(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::ProtocolId, Protocol<'_>>) {
    write_elements(
        w,
        map,
        |p| {
            p.name.is_some()
                || p.type_.is_some()
                || p.description.is_some()
                || p.parameters.is_some()
        },
        |w, p| {
            write_field(w, "name", |w| w.meta_text(p.name.as_ref()));
            write_field(w, "type", |w| w.meta_param(p.type_.as_ref()));
            write_field(w, "description", |w| w.meta_text(p.description.as_ref()));
            write_field(w, "parameters", |w| w.meta_params(p.parameters.as_ref()));
        },
    );
}

fn write_software(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::SoftwareId, Software<'_>>) {
    write_elements(
        w,
        map,
        |s| s.param.is_some() || !s.setting.is_empty(),
        |w, s| {
            write_field(w, "parameter", |w| w.meta_param(s.param.as_ref()));
            write_field(w, "setting", |w| write_positioned_strings(w, &s.setting));
        },
    );
}

fn write_ms_runs(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::MsRunId, MsRun<'_>>) {
    write_elements(
        w,
        map,
        |r| {
            r.location.is_some()
                || r.instrument_ref.is_some()
                || r.format.is_some()
                || r.id_format.is_some()
                || !r.fragmentation_method.is_empty()
                || !r.scan_polarity.is_empty()
                || r.hash.is_some()
                || r.hash_method.is_some()
                || r.parameters.is_some()
                || r.usi_identifier.is_some()
        },
        |w, r| {
            write_field(w, "location", |w| w.meta_text(r.location.as_ref()));
            write_field(w, "instrument_ref", |w| {
                write_ref_cell(w, r.instrument_ref.as_ref());
            });
            write_field(w, "format", |w| w.meta_param(r.format.as_ref()));
            write_field(w, "id_format", |w| w.meta_param(r.id_format.as_ref()));
            write_field(w, "fragmentation_method", |w| {
                write_positioned_params(w, &r.fragmentation_method);
            });
            write_field(w, "scan_polarity", |w| {
                write_positioned_params(w, &r.scan_polarity);
            });
            write_field(w, "hash", |w| w.meta_text(r.hash.as_ref()));
            write_field(w, "hash_method", |w| w.meta_param(r.hash_method.as_ref()));
            write_field(w, "parameters", |w| w.meta_params(r.parameters.as_ref()));
            write_field(w, "usi_identifier", |w| {
                w.meta_text(r.usi_identifier.as_ref());
            });
        },
    );
}

pub(super) const fn assay_is_active(a: &Assay<'_>) -> bool {
    a.name.is_some()
        || !a.custom.is_empty()
        || a.external_uri.is_some()
        || a.sample_ref.is_some()
        || a.ms_run_ref.is_some()
        || a.protocol_refs.is_some()
        || a.parameters.is_some()
}

pub(super) const fn sv_is_active(sv: &StudyVariable<'_>) -> bool {
    sv.name.is_some()
        || sv.assay_refs.is_some()
        || sv.ms_run_refs.is_some()
        || sv.description.is_some()
        || sv.average_function.is_some()
        || sv.variation_function.is_some()
        || sv.factors.is_some()
}

fn write_assays(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::AssayId, Assay<'_>>) {
    write_elements(w, map, assay_is_active, |w, a| {
        write_field(w, "name", |w| w.meta_text(a.name.as_ref()));
        write_field(w, "custom", |w| write_positioned_params(w, &a.custom));
        write_field(w, "external_uri", |w| w.meta_text(a.external_uri.as_ref()));
        write_field(w, "sample_ref", |w| {
            write_ref_cell(w, a.sample_ref.as_ref());
        });
        write_field(w, "ms_run_ref", |w| {
            write_refs_cell(w, a.ms_run_ref.as_ref());
        });
        write_field(w, "protocol_refs", |w| {
            write_refs_cell(w, a.protocol_refs.as_ref());
        });
        write_field(w, "parameters", |w| w.meta_params(a.parameters.as_ref()));
    });
}

fn write_sv_groups(
    w: &mut JsonWriter<'_>,
    map: &IndexMap<crate::id::StudyVariableGroupId, StudyVariableGroup<'_>>,
) {
    write_elements(
        w,
        map,
        |g| {
            g.param.is_some()
                || g.description.is_some()
                || g.type_.is_some()
                || g.datatype.is_some()
                || g.unit.is_some()
                || g.study_variable_refs.is_some()
        },
        |w, g| {
            write_field(w, "name", |w| w.meta_param(g.param.as_ref()));
            write_field(w, "description", |w| w.meta_text(g.description.as_ref()));
            write_field(w, "type", |w| w.meta_param(g.type_.as_ref()));
            write_field(w, "datatype", |w| {
                write_display_cell(w, g.datatype.as_ref());
            });
            write_field(w, "unit", |w| w.meta_param(g.unit.as_ref()));
            write_field(w, "study_variable_refs", |w| {
                write_refs_cell(w, g.study_variable_refs.as_ref());
            });
        },
    );
}

fn write_study_variables(
    w: &mut JsonWriter<'_>,
    map: &IndexMap<crate::id::StudyVariableId, StudyVariable<'_>>,
) {
    write_elements(w, map, sv_is_active, |w, sv| {
        write_field(w, "name", |w| w.meta_text(sv.name.as_ref()));
        write_field(w, "assay_refs", |w| {
            write_refs_cell(w, sv.assay_refs.as_ref());
        });
        write_field(w, "ms_run_refs", |w| {
            write_refs_cell(w, sv.ms_run_refs.as_ref());
        });
        write_field(w, "description", |w| w.meta_text(sv.description.as_ref()));
        write_field(w, "average_function", |w| {
            w.meta_param(sv.average_function.as_ref());
        });
        write_field(w, "variation_function", |w| {
            w.meta_param(sv.variation_function.as_ref());
        });
        write_field(w, "factors", |w| w.meta_params(sv.factors.as_ref()));
    });
}

fn write_cvs(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::CvId, Cv<'_>>) {
    write_elements(
        w,
        map,
        |cv| {
            cv.label.is_some() || cv.full_name.is_some() || cv.version.is_some() || cv.uri.is_some()
        },
        |w, cv| {
            write_field(w, "label", |w| w.meta_text(cv.label.as_ref()));
            write_field(w, "full_name", |w| w.meta_text(cv.full_name.as_ref()));
            write_field(w, "version", |w| w.meta_text(cv.version.as_ref()));
            write_field(w, "uri", |w| w.meta_text(cv.uri.as_ref()));
        },
    );
}

fn write_databases(w: &mut JsonWriter<'_>, map: &IndexMap<crate::id::DatabaseId, Database<'_>>) {
    write_elements(
        w,
        map,
        |db| db.param.is_some() || db.prefix.is_some() || db.version.is_some() || db.uri.is_some(),
        |w, db| {
            write_field(w, "param", |w| w.meta_param(db.param.as_ref()));
            write_field(w, "prefix", |w| w.meta_text(db.prefix.as_ref()));
            write_field(w, "version", |w| w.meta_text(db.version.as_ref()));
            write_field(w, "uri", |w| w.meta_text(db.uri.as_ref()));
        },
    );
}

fn write_colunits(w: &mut JsonWriter<'_>, units: &[Cell<'_, crate::model::colunit::ColUnit<'_>>]) {
    if units.is_empty() {
        w.raw("null");
        return;
    }
    w.char('[');
    for (i, unit) in units.iter().enumerate() {
        if i > 0 {
            w.char(',');
        }
        w.colunit(unit);
    }
    w.char(']');
}

fn write_null_padding(w: &mut JsonWriter<'_>, len: &mut u32, index: u32) {
    let missing = index.saturating_sub(1).saturating_sub(*len);
    for _ in 0..missing {
        if *len > 0 {
            w.char(',');
        }
        w.raw("null");
        *len += 1;
    }
}

fn write_positioned_params<K: IndexedKey + Ord + Copy>(
    w: &mut JsonWriter<'_>,
    map: &IndexMap<K, Cell<'_, List<'_, Param<'_>>>>,
) {
    if map.is_empty() {
        w.raw("null");
        return;
    }
    w.char('[');
    let mut len: u32 = 0;
    for (id, cell) in map.iter() {
        if let Cell::Value(list) = cell
            && list.len() == 1
            && let Some(Cell::Value(param)) = list.first()
        {
            if len > 0 {
                w.char(',');
            }
            w.write_param(param, Some(id.index()));
            len += 1;
            continue;
        }
        write_null_padding(w, &mut len, id.index());
        if len > 0 {
            w.char(',');
        }
        match cell {
            Cell::Null => w.raw("\"null\""),
            Cell::Invalid(r) => w.str(r.as_str()),
            Cell::Value(list) => w.write_joined_tsv(list),
        }
        len += 1;
    }
    w.char(']');
}

fn write_positioned_strings(w: &mut JsonWriter<'_>, map: &IndexMap<Ix, Cell<'_, Text<'_>>>) {
    if map.is_empty() {
        w.raw("null");
        return;
    }
    w.char('[');
    let mut len: u32 = 0;
    for (id, cell) in map.iter() {
        write_null_padding(w, &mut len, id.get());
        if len > 0 {
            w.char(',');
        }
        write_text_cell_in_meta(w, cell);
        len += 1;
    }
    w.char(']');
}
