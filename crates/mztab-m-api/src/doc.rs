//! Structured columnar read/write facade over `mztab-m`.

use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::fmt::{self, Write as _};

use mztab_m::{
    AbundanceColumn, AmbiguityCode, AssayId, Cell, Column, Decimal, Header, IdConfidenceMeasureId,
    IntoOwned as _, MsRunId, MzTab, NULL, OptColumn, OptName, OptTarget, Param, Raw, SmeColumn,
    SmeId, SmeRow, SmfColumn, SmfId, SmfRow, SmlColumn, SmlId, SmlRow, SpectraRef, StudyVariableId,
    Table, Text, TsvWriter, json,
};

use super::ops::read_borrowed;
use super::report::records;
use super::{Error, Format, Record};

/// One column of a parsed table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColumnData {
    /// Header label as written (or canonicalized for generated headers).
    pub name: String,
    /// One entry per row; `None` represents `null`.
    pub values: Vec<Option<String>>,
}

/// Columnar representation of one parsed mzTab-M table (`SML`, `SMF`, or `SME`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableData {
    /// Columns in header order.
    pub columns: Vec<ColumnData>,
    /// Number of rows in the table.
    pub nrows: usize,
}

/// Structured, columnar representation of a parsed mzTab-M document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentData {
    /// `MTD` key-value pairs in canonical field-reference order (followed by unknown keys).
    pub metadata: Vec<(String, String)>,
    /// Small molecule summary (`SML`), if present.
    pub sml: Option<TableData>,
    /// Small molecule features (`SMF`), if present.
    pub smf: Option<TableData>,
    /// Small molecule evidence (`SME`), if present.
    pub sme: Option<TableData>,
    /// `COM` comment bodies with the leading `COM\t` or `COM` stripped.
    pub comments: Vec<String>,
    /// Reader findings (syntax-level diagnostics).
    pub findings: Vec<Record>,
}

/// Columnar input for writing one mzTab-M table (`SML`, `SMF`, or `SME`).
#[derive(Clone, Debug, Default)]
pub struct TableInput<'a> {
    /// Columns in desired header order: `(header_label, values)`.
    /// All columns must have the same length.
    pub columns: Vec<(&'a str, Vec<Option<&'a str>>)>,
}

/// The common length of the columns, each given as `(header_label, length)`.
fn common_len<'a>(mut columns: impl Iterator<Item = (&'a str, usize)>) -> Result<usize, Error> {
    let Some((_, n)) = columns.next() else {
        return Ok(0);
    };
    for (name, len) in columns {
        if len != n {
            return Err(Error::Input(alloc::format!(
                "column `{name}` has length {len}, expected {n}"
            )));
        }
    }
    Ok(n)
}

impl TableInput<'_> {
    fn nrows(&self) -> Result<usize, Error> {
        common_len(self.columns.iter().map(|(name, col)| (*name, col.len())))
    }
}

/// Structured input for writing a TSV or JSON mzTab-M document.
#[derive(Clone, Debug, Default)]
pub struct DocumentInput<'a> {
    /// `MTD` key-value pairs.
    pub metadata: &'a [(&'a str, &'a str)],
    /// Optional `SML` table.
    pub sml: Option<TableInput<'a>>,
    /// Optional `SMF` table.
    pub smf: Option<TableInput<'a>>,
    /// Optional `SME` table.
    pub sme: Option<TableInput<'a>>,
    /// Header `COM` comment bodies (written after `MTD`, before tables).
    pub comments: &'a [&'a str],
    /// Trailing `COM` comment bodies (written after all tables).
    pub trailing_comments: &'a [&'a str],
}

fn cell_to_opt(cell: &Cell<'_, impl fmt::Display>, buf: &mut String) -> Option<String> {
    match cell {
        Cell::Null => None,
        Cell::Value(v) => {
            buf.clear();
            let _ = write!(buf, "{v}").ok();
            Some(buf.clone())
        }
        Cell::Invalid(r) => Some(r.as_str().to_string()),
    }
}

fn cell_text_to_opt(cell: &Cell<'_, Text<'_>>) -> Option<String> {
    match cell {
        Cell::Null => None,
        Cell::Value(v) => Some(v.as_str().to_string()),
        Cell::Invalid(r) => Some(r.as_str().to_string()),
    }
}

fn cell_dec_to_opt(cell: &Cell<'_, Decimal<'_>>) -> Option<String> {
    match cell {
        Cell::Null => None,
        Cell::Value(v) => Some(v.as_str().to_string()),
        Cell::Invalid(r) => Some(r.as_str().to_string()),
    }
}

fn list_to_opt(
    cell: &Cell<'_, Vec<Cell<'_, impl fmt::Display>>>,
    buf: &mut String,
) -> Option<String> {
    match cell {
        Cell::Null => None,
        Cell::Invalid(r) => Some(r.as_str().to_string()),
        Cell::Value(items) => {
            buf.clear();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    buf.push('|');
                }
                match item {
                    Cell::Null => buf.push_str(NULL),
                    Cell::Value(v) => {
                        let _ = write!(buf, "{v}").ok();
                    }
                    Cell::Invalid(r) => buf.push_str(r.as_str()),
                }
            }
            Some(buf.clone())
        }
    }
}

fn extract_table<S: Copy + fmt::Display, R>(
    table: &Table<'_, S, R>,
    mut get_cell: impl FnMut(&Column<'_, S>, &R, usize, usize, usize, &mut String) -> Option<String>,
) -> TableData {
    let nrows = table.rows.len();
    let mut columns: Vec<ColumnData> = table
        .header
        .columns
        .iter()
        .map(|col| ColumnData {
            name: col.to_string(),
            values: Vec::with_capacity(nrows),
        })
        .collect();
    let mut buf = String::new();
    for row in &table.rows {
        let (mut num_i, mut opt_i, mut unk_i) = (0_usize, 0_usize, 0_usize);
        for (cd, col) in columns.iter_mut().zip(&table.header.columns) {
            let val = get_cell(col, row, num_i, opt_i, unk_i, &mut buf);
            match col {
                Column::Abundance(_) | Column::IdConfidence(_) => num_i += 1,
                Column::Opt(_) => opt_i += 1,
                Column::Unknown(_) => unk_i += 1,
                Column::Stable(_) => {}
            }
            cd.values.push(val);
        }
    }
    TableData { columns, nrows }
}

fn extract_sml(table: &Table<'_, SmlColumn, SmlRow<'_>>) -> TableData {
    extract_table(table, |col, row, num_i, opt_i, unk_i, buf| match col {
        Column::Stable(s) => match s {
            SmlColumn::SmlId => cell_to_opt(&row.sml_id, buf),
            SmlColumn::SmfIdRefs => list_to_opt(&row.smf_id_refs, buf),
            SmlColumn::DatabaseIdentifier => list_to_opt(&row.database_identifier, buf),
            SmlColumn::ChemicalFormula => list_to_opt(&row.chemical_formula, buf),
            SmlColumn::Smiles => list_to_opt(&row.smiles, buf),
            SmlColumn::Inchi => list_to_opt(&row.inchi, buf),
            SmlColumn::ChemicalName => list_to_opt(&row.chemical_name, buf),
            SmlColumn::Uri => list_to_opt(&row.uri, buf),
            SmlColumn::TheoreticalNeutralMass => list_to_opt(&row.theoretical_neutral_mass, buf),
            SmlColumn::AdductIons => list_to_opt(&row.adduct_ions, buf),
            SmlColumn::Reliability => cell_text_to_opt(&row.reliability),
            SmlColumn::BestIdConfidenceMeasure => cell_to_opt(&row.best_id_confidence_measure, buf),
            SmlColumn::BestIdConfidenceValue => cell_dec_to_opt(&row.best_id_confidence_value),
        },
        Column::Abundance(_) | Column::IdConfidence(_) => {
            row.abundance.get(num_i).and_then(cell_dec_to_opt)
        }
        Column::Opt(_) => row.opt.get(opt_i).and_then(cell_text_to_opt),
        Column::Unknown(_) => row.unknown.get(unk_i).map(|r| r.as_str().to_string()),
    })
}

fn extract_smf(table: &Table<'_, SmfColumn, SmfRow<'_>>) -> TableData {
    extract_table(table, |col, row, num_i, opt_i, unk_i, buf| match col {
        Column::Stable(s) => match s {
            SmfColumn::SmfId => cell_to_opt(&row.smf_id, buf),
            SmfColumn::SmeIdRefs => list_to_opt(&row.sme_id_refs, buf),
            SmfColumn::SmeIdRefAmbiguityCode => cell_to_opt(&row.sme_id_ref_ambiguity_code, buf),
            SmfColumn::AdductIon => cell_text_to_opt(&row.adduct_ion),
            SmfColumn::Isotopomer => cell_to_opt(&row.isotopomer, buf),
            SmfColumn::ExpMassToCharge => cell_dec_to_opt(&row.exp_mass_to_charge),
            SmfColumn::Charge => cell_to_opt(&row.charge, buf),
            SmfColumn::RetentionTimeInSeconds => cell_dec_to_opt(&row.retention_time_in_seconds),
            SmfColumn::RetentionTimeInSecondsStart => {
                cell_dec_to_opt(&row.retention_time_in_seconds_start)
            }
            SmfColumn::RetentionTimeInSecondsEnd => {
                cell_dec_to_opt(&row.retention_time_in_seconds_end)
            }
        },
        Column::Abundance(_) | Column::IdConfidence(_) => {
            row.abundance.get(num_i).and_then(cell_dec_to_opt)
        }
        Column::Opt(_) => row.opt.get(opt_i).and_then(cell_text_to_opt),
        Column::Unknown(_) => row.unknown.get(unk_i).map(|r| r.as_str().to_string()),
    })
}

fn extract_sme(table: &Table<'_, SmeColumn, SmeRow<'_>>) -> TableData {
    extract_table(table, |col, row, num_i, opt_i, unk_i, buf| match col {
        Column::Stable(s) => match s {
            SmeColumn::SmeId => cell_to_opt(&row.sme_id, buf),
            SmeColumn::EvidenceInputId => cell_text_to_opt(&row.evidence_input_id),
            SmeColumn::DatabaseIdentifier => cell_text_to_opt(&row.database_identifier),
            SmeColumn::ChemicalFormula => cell_text_to_opt(&row.chemical_formula),
            SmeColumn::Smiles => cell_text_to_opt(&row.smiles),
            SmeColumn::Inchi => cell_text_to_opt(&row.inchi),
            SmeColumn::ChemicalName => cell_text_to_opt(&row.chemical_name),
            SmeColumn::Uri => cell_text_to_opt(&row.uri),
            SmeColumn::DerivatizedForm => cell_to_opt(&row.derivatized_form, buf),
            SmeColumn::AdductIon => cell_text_to_opt(&row.adduct_ion),
            SmeColumn::ExpMassToCharge => cell_dec_to_opt(&row.exp_mass_to_charge),
            SmeColumn::Charge => cell_to_opt(&row.charge, buf),
            SmeColumn::TheoreticalMassToCharge => cell_dec_to_opt(&row.theoretical_mass_to_charge),
            SmeColumn::SpectraRef => list_to_opt(&row.spectra_ref, buf),
            SmeColumn::IdentificationMethod => cell_to_opt(&row.identification_method, buf),
            SmeColumn::MsLevel => cell_to_opt(&row.ms_level, buf),
            SmeColumn::Rank => cell_to_opt(&row.rank, buf),
        },
        Column::Abundance(_) | Column::IdConfidence(_) => {
            row.id_confidence.get(num_i).and_then(cell_dec_to_opt)
        }
        Column::Opt(_) => row.opt.get(opt_i).and_then(cell_text_to_opt),
        Column::Unknown(_) => row.unknown.get(unk_i).map(|r| r.as_str().to_string()),
    })
}

/// Parses TSV or JSON mzTab-M bytes into a structured, columnar [`DocumentData`],
/// optionally skipping DOM validation on TSV inputs for fast streaming reads.
#[must_use]
pub fn parse_document_with_options(bytes: &[u8], format: Format, validate: bool) -> DocumentData {
    if format == Format::Tsv && !validate {
        return parse_tsv_fast(bytes);
    }
    let parsed = read_borrowed(bytes, format);
    let mut metadata = Vec::new();
    let mut buf = String::new();
    for (key, value) in parsed.mztab.metadata.entries() {
        buf.clear();
        let val_str = render_meta_value(value, &mut buf);
        metadata.push((key.to_string(), val_str));
    }
    for (key, value) in &parsed.mztab.metadata.unknown {
        metadata.push((key.as_str().to_string(), value.as_str().to_string()));
    }
    let comments = parsed
        .mztab
        .comments()
        .map(|c| {
            c.strip_prefix("COM\t")
                .or_else(|| c.strip_prefix("COM"))
                .unwrap_or(c)
                .to_string()
        })
        .collect();
    let findings = if validate {
        records(&parsed.findings)
    } else {
        Vec::new()
    };
    DocumentData {
        metadata,
        sml: parsed.mztab.sml.as_ref().map(extract_sml),
        smf: parsed.mztab.smf.as_ref().map(extract_smf),
        sme: parsed.mztab.sme.as_ref().map(extract_sme),
        comments,
        findings,
    }
}

/// Parses TSV or JSON mzTab-M bytes into a structured, columnar [`DocumentData`].
#[must_use]
pub fn parse_document(bytes: &[u8], format: Format) -> DocumentData {
    parse_document_with_options(bytes, format, true)
}

struct FastTable {
    columns: Vec<ColumnData>,
    nrows: usize,
}

impl FastTable {
    const fn new() -> Self {
        Self {
            columns: Vec::new(),
            nrows: 0,
        }
    }
    fn set_header(&mut self, fields: &[&str]) {
        if !self.columns.is_empty() {
            return;
        }
        self.columns = fields
            .iter()
            .map(|&name| ColumnData {
                name: name.to_string(),
                values: Vec::new(),
            })
            .collect();
    }
    fn push_row(&mut self, fields: &[&str]) {
        if self.columns.is_empty() {
            return;
        }
        for (i, col) in self.columns.iter_mut().enumerate() {
            let val = fields.get(i).copied().and_then(|cell| {
                if cell == NULL || cell.is_empty() {
                    None
                } else {
                    Some(cell.to_string())
                }
            });
            col.values.push(val);
        }
        self.nrows += 1;
    }
    fn into_data(self) -> Option<TableData> {
        if self.columns.is_empty() {
            None
        } else {
            Some(TableData {
                columns: self.columns,
                nrows: self.nrows,
            })
        }
    }
}

/// Fast single-pass TSV reader that skips typed DOM construction and validation.
fn parse_tsv_fast(bytes: &[u8]) -> DocumentData {
    let text = String::from_utf8_lossy(bytes);
    let mut metadata = Vec::new();
    let mut comments = Vec::new();
    let mut sml = FastTable::new();
    let mut smf = FastTable::new();
    let mut sme = FastTable::new();
    let mut fields: Vec<&str> = Vec::with_capacity(32);

    for raw_line in text.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let line = line.strip_prefix('\u{feff}').unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        let Some((prefix, rest)) = line.split_once('\t') else {
            if line == "COM" {
                comments.push(String::new());
            } else if line == "SMH" {
                sml.set_header(&[]);
            } else if line == "SFH" {
                smf.set_header(&[]);
            } else if line == "SEH" {
                sme.set_header(&[]);
            }
            continue;
        };
        match prefix {
            "MTD" => {
                if let Some((k, v)) = rest.split_once('\t') {
                    metadata.push((k.to_string(), v.to_string()));
                }
            }
            "COM" => comments.push(rest.to_string()),
            "SMH" => {
                fields.clear();
                fields.extend(rest.split('\t'));
                sml.set_header(&fields);
            }
            "SML" => {
                fields.clear();
                fields.extend(rest.split('\t'));
                sml.push_row(&fields);
            }
            "SFH" => {
                fields.clear();
                fields.extend(rest.split('\t'));
                smf.set_header(&fields);
            }
            "SMF" => {
                fields.clear();
                fields.extend(rest.split('\t'));
                smf.push_row(&fields);
            }
            "SEH" => {
                fields.clear();
                fields.extend(rest.split('\t'));
                sme.set_header(&fields);
            }
            "SME" => {
                fields.clear();
                fields.extend(rest.split('\t'));
                sme.push_row(&fields);
            }
            _ => {}
        }
    }

    DocumentData {
        metadata,
        sml: sml.into_data(),
        smf: smf.into_data(),
        sme: sme.into_data(),
        comments,
        findings: Vec::new(),
    }
}

fn render_meta_value(value: mztab_m::ValueRef<'_, '_>, buf: &mut String) -> String {
    use mztab_m::ValueRef as V;
    match value {
        V::Version(c) => cell_to_opt(c, buf),
        V::Profile(c) => cell_to_opt(c, buf),
        V::Datatype(c) => cell_to_opt(c, buf),
        V::Text(c) => cell_text_to_opt(c),
        V::Param(c) => cell_to_opt(c, buf),
        V::ParamList(c) => list_to_opt(c, buf),
        V::Publication(c) => list_to_opt(c, buf),
        V::InstrumentRef(c) => cell_to_opt(c, buf),
        V::SampleRef(c) => cell_to_opt(c, buf),
        V::MsRunRefs(c) => list_to_opt(c, buf),
        V::ProtocolRefs(c) => list_to_opt(c, buf),
        V::AssayRefs(c) => list_to_opt(c, buf),
        V::StudyVariableRefs(c) => list_to_opt(c, buf),
        V::ColUnit(c) => cell_to_opt(c, buf),
    }
    .unwrap_or_else(|| NULL.to_string())
}

// --- Writing helpers ---

fn parse_pos_u32(s: &str) -> Option<u32> {
    if s.is_empty() || s.starts_with('0') || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn parse_indexed(label: &str, prefix: &str) -> Option<core::num::NonZeroU32> {
    let rest = label
        .strip_prefix(prefix)?
        .strip_prefix('[')?
        .strip_suffix(']')?;
    core::num::NonZeroU32::new(parse_pos_u32(rest)?)
}

fn parse_opt_target(label: &str) -> Option<OptColumn<'_>> {
    let rest = label.strip_prefix("opt_")?;
    let (target, name) = if let Some(n) = rest.strip_prefix("global_") {
        (OptTarget::Global, n)
    } else if let Some((head, n)) = rest.split_once("]_") {
        if let Some(i) = head.strip_prefix("assay[").and_then(parse_pos_u32) {
            (OptTarget::Assay(AssayId::new(i)?), n)
        } else if let Some(i) = head.strip_prefix("study_variable[").and_then(parse_pos_u32) {
            (OptTarget::StudyVariable(StudyVariableId::new(i)?), n)
        } else {
            let i = head.strip_prefix("ms_run[").and_then(parse_pos_u32)?;
            (OptTarget::MsRun(MsRunId::new(i)?), n)
        }
    } else {
        return None;
    };
    Some(OptColumn {
        target,
        name: OptName::new(name).ok()?,
    })
}

fn parse_sml_col(label: &str) -> Column<'_, SmlColumn> {
    SmlColumn::from_label(label)
        .map(Column::Stable)
        .or_else(|| parse_opt_target(label).map(Column::Opt))
        .or_else(|| {
            parse_indexed(label, "abundance_assay")
                .map(|n| Column::Abundance(AbundanceColumn::Assay(AssayId::from(n))))
        })
        .or_else(|| {
            parse_indexed(label, "abundance_study_variable").map(|n| {
                Column::Abundance(AbundanceColumn::StudyVariable(StudyVariableId::from(n)))
            })
        })
        .or_else(|| {
            parse_indexed(label, "abundance_variation_study_variable").map(|n| {
                Column::Abundance(AbundanceColumn::VariationStudyVariable(
                    StudyVariableId::from(n),
                ))
            })
        })
        .unwrap_or_else(|| Column::Unknown(Raw::new(label)))
}

fn parse_smf_col(label: &str) -> Column<'_, SmfColumn> {
    SmfColumn::from_label(label)
        .map(Column::Stable)
        .or_else(|| parse_opt_target(label).map(Column::Opt))
        .or_else(|| {
            parse_indexed(label, "abundance_assay")
                .map(|n| Column::Abundance(AbundanceColumn::Assay(AssayId::from(n))))
        })
        .unwrap_or_else(|| Column::Unknown(Raw::new(label)))
}

fn parse_sme_col(label: &str) -> Column<'_, SmeColumn> {
    SmeColumn::from_label(label)
        .map(Column::Stable)
        .or_else(|| parse_opt_target(label).map(Column::Opt))
        .or_else(|| {
            parse_indexed(label, "id_confidence_measure")
                .map(|n| Column::IdConfidence(IdConfidenceMeasureId::from(n)))
        })
        .unwrap_or_else(|| Column::Unknown(Raw::new(label)))
}

fn split_list_str(s: &str) -> Vec<&str> {
    s.split('|').collect()
}

fn parse_cell<'a, T>(raw: Option<&'a str>, f: impl Fn(&'a str) -> Option<T>) -> Cell<'a, T> {
    let Some(s) = raw else {
        return Cell::Null;
    };
    if s == NULL {
        return Cell::Null;
    }
    f(s).map_or_else(|| Cell::Invalid(Raw::new(s)), Cell::Value)
}

fn parse_text_cell(raw: Option<&str>) -> Cell<'_, Text<'_>> {
    parse_cell(raw, |s| Text::new(s).ok())
}

fn parse_dec_cell(raw: Option<&str>) -> Cell<'_, Decimal<'_>> {
    parse_cell(raw, |s| Decimal::parse(s).ok())
}

fn parse_param_cell(raw: Option<&str>) -> Cell<'_, Param<'_>> {
    parse_cell(raw, |s| Param::parse(s).ok())
}

fn parse_list_cell<'a, T>(
    raw: Option<&'a str>,
    f: impl Fn(&'a str) -> Option<T>,
) -> Cell<'a, Vec<Cell<'a, T>>> {
    let Some(s) = raw else {
        return Cell::Null;
    };
    if s == NULL {
        return Cell::Null;
    }
    let items = split_list_str(s)
        .into_iter()
        .map(|part| parse_cell(Some(part), &f))
        .collect();
    Cell::Value(items)
}

fn fill_sml_row<'a>(
    row: &mut SmlRow<'a>,
    cols: &[Column<'a, SmlColumn>],
    input: &TableInput<'a>,
    r: usize,
) {
    row.abundance.clear();
    row.opt.clear();
    row.unknown.clear();
    row.extra.clear();
    for (ci, col) in cols.iter().enumerate() {
        let cell = input
            .columns
            .get(ci)
            .and_then(|(_, v)| v.get(r).copied().flatten());
        match col {
            Column::Stable(s) => match s {
                SmlColumn::SmlId => row.sml_id = parse_cell(cell, |v| v.parse().ok().map(SmlId)),
                SmlColumn::SmfIdRefs => {
                    row.smf_id_refs = parse_list_cell(cell, |v| v.parse().ok().map(SmfId));
                }
                SmlColumn::DatabaseIdentifier => {
                    row.database_identifier = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::ChemicalFormula => {
                    row.chemical_formula = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::Smiles => {
                    row.smiles = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::Inchi => {
                    row.inchi = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::ChemicalName => {
                    row.chemical_name = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::Uri => {
                    row.uri = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::TheoreticalNeutralMass => {
                    row.theoretical_neutral_mass =
                        parse_list_cell(cell, |v| Decimal::parse(v).ok());
                }
                SmlColumn::AdductIons => {
                    row.adduct_ions = parse_list_cell(cell, |v| Text::new(v).ok());
                }
                SmlColumn::Reliability => row.reliability = parse_text_cell(cell),
                SmlColumn::BestIdConfidenceMeasure => {
                    row.best_id_confidence_measure = parse_param_cell(cell);
                }
                SmlColumn::BestIdConfidenceValue => {
                    row.best_id_confidence_value = parse_dec_cell(cell);
                }
            },
            Column::Abundance(_) | Column::IdConfidence(_) => {
                row.abundance.push(parse_dec_cell(cell));
            }
            Column::Opt(_) => row.opt.push(parse_text_cell(cell)),
            Column::Unknown(_) => row.unknown.push(Raw::new(cell.unwrap_or(NULL))),
        }
    }
}

fn fill_smf_row<'a>(
    row: &mut SmfRow<'a>,
    cols: &[Column<'a, SmfColumn>],
    input: &TableInput<'a>,
    r: usize,
) {
    row.abundance.clear();
    row.opt.clear();
    row.unknown.clear();
    row.extra.clear();
    for (ci, col) in cols.iter().enumerate() {
        let cell = input
            .columns
            .get(ci)
            .and_then(|(_, v)| v.get(r).copied().flatten());
        match col {
            Column::Stable(s) => match s {
                SmfColumn::SmfId => row.smf_id = parse_cell(cell, |v| v.parse().ok().map(SmfId)),
                SmfColumn::SmeIdRefs => {
                    row.sme_id_refs = parse_list_cell(cell, |v| v.parse().ok().map(SmeId));
                }
                SmfColumn::SmeIdRefAmbiguityCode => {
                    row.sme_id_ref_ambiguity_code =
                        parse_cell(cell, |v| v.parse::<AmbiguityCode>().ok());
                }
                SmfColumn::AdductIon => row.adduct_ion = parse_text_cell(cell),
                SmfColumn::Isotopomer => row.isotopomer = parse_param_cell(cell),
                SmfColumn::ExpMassToCharge => row.exp_mass_to_charge = parse_dec_cell(cell),
                SmfColumn::Charge => row.charge = parse_cell(cell, |v| v.parse().ok()),
                SmfColumn::RetentionTimeInSeconds => {
                    row.retention_time_in_seconds = parse_dec_cell(cell);
                }
                SmfColumn::RetentionTimeInSecondsStart => {
                    row.retention_time_in_seconds_start = parse_dec_cell(cell);
                }
                SmfColumn::RetentionTimeInSecondsEnd => {
                    row.retention_time_in_seconds_end = parse_dec_cell(cell);
                }
            },
            Column::Abundance(_) | Column::IdConfidence(_) => {
                row.abundance.push(parse_dec_cell(cell));
            }
            Column::Opt(_) => row.opt.push(parse_text_cell(cell)),
            Column::Unknown(_) => row.unknown.push(Raw::new(cell.unwrap_or(NULL))),
        }
    }
}

fn fill_sme_row<'a>(
    row: &mut SmeRow<'a>,
    cols: &[Column<'a, SmeColumn>],
    input: &TableInput<'a>,
    r: usize,
) {
    row.id_confidence.clear();
    row.opt.clear();
    row.unknown.clear();
    row.extra.clear();
    for (ci, col) in cols.iter().enumerate() {
        let cell = input
            .columns
            .get(ci)
            .and_then(|(_, v)| v.get(r).copied().flatten());
        match col {
            Column::Stable(s) => match s {
                SmeColumn::SmeId => row.sme_id = parse_cell(cell, |v| v.parse().ok().map(SmeId)),
                SmeColumn::EvidenceInputId => row.evidence_input_id = parse_text_cell(cell),
                SmeColumn::DatabaseIdentifier => row.database_identifier = parse_text_cell(cell),
                SmeColumn::ChemicalFormula => row.chemical_formula = parse_text_cell(cell),
                SmeColumn::Smiles => row.smiles = parse_text_cell(cell),
                SmeColumn::Inchi => row.inchi = parse_text_cell(cell),
                SmeColumn::ChemicalName => row.chemical_name = parse_text_cell(cell),
                SmeColumn::Uri => row.uri = parse_text_cell(cell),
                SmeColumn::DerivatizedForm => row.derivatized_form = parse_param_cell(cell),
                SmeColumn::AdductIon => row.adduct_ion = parse_text_cell(cell),
                SmeColumn::ExpMassToCharge => row.exp_mass_to_charge = parse_dec_cell(cell),
                SmeColumn::Charge => row.charge = parse_cell(cell, |v| v.parse().ok()),
                SmeColumn::TheoreticalMassToCharge => {
                    row.theoretical_mass_to_charge = parse_dec_cell(cell);
                }
                SmeColumn::SpectraRef => {
                    row.spectra_ref = parse_list_cell(cell, |v| SpectraRef::parse(v).ok());
                }
                SmeColumn::IdentificationMethod => {
                    row.identification_method = parse_param_cell(cell);
                }
                SmeColumn::MsLevel => row.ms_level = parse_param_cell(cell),
                SmeColumn::Rank => row.rank = parse_cell(cell, |v| v.parse().ok()),
            },
            Column::Abundance(_) | Column::IdConfidence(_) => {
                row.id_confidence.push(parse_dec_cell(cell));
            }
            Column::Opt(_) => row.opt.push(parse_text_cell(cell)),
            Column::Unknown(_) => row.unknown.push(Raw::new(cell.unwrap_or(NULL))),
        }
    }
}

fn parse_mtd_section(entries: &[(&str, &str)]) -> Result<mztab_m::Metadata<'static>, Error> {
    let mut text = String::new();
    for (k, v) in entries {
        if k.contains(['\t', '\n', '\r']) || v.contains(['\t', '\n', '\r']) {
            return Err(Error::Input(alloc::format!(
                "metadata entry `{k}` contains a tab or line break"
            )));
        }
        text.push_str("MTD\t");
        text.push_str(k);
        text.push('\t');
        text.push_str(v);
        text.push('\n');
    }
    Ok(mztab_m::parse(&text).mztab.into_owned().metadata)
}

fn stream_tsv(input: &DocumentInput<'_>, out: &mut dyn fmt::Write) -> Result<(), Error> {
    let mut w = TsvWriter::new(out);
    let mut wrote_any = if input.metadata.is_empty() {
        false
    } else {
        let meta = parse_mtd_section(input.metadata)?;
        w.write_metadata(&meta).map_err(Error::Write)?;
        true
    };
    for c in input.comments {
        w.write_comment(c).map_err(Error::Write)?;
        wrote_any = true;
    }
    if let Some(sml) = &input.sml {
        let nrows = sml.nrows()?;
        if wrote_any {
            w.write_blank().map_err(Error::Write)?;
        }
        let header = Header {
            columns: sml.columns.iter().map(|(k, _)| parse_sml_col(k)).collect(),
        };
        let mut tw = w.start_sml(&header).map_err(Error::Write)?;
        let mut row = SmlRow::default();
        for r in 0..nrows {
            fill_sml_row(&mut row, &header.columns, sml, r);
            tw.write_row(&row).map_err(Error::Write)?;
        }
        wrote_any = true;
    }
    if let Some(smf) = &input.smf {
        let nrows = smf.nrows()?;
        if wrote_any {
            w.write_blank().map_err(Error::Write)?;
        }
        let header = Header {
            columns: smf.columns.iter().map(|(k, _)| parse_smf_col(k)).collect(),
        };
        let mut tw = w.start_smf(&header).map_err(Error::Write)?;
        let mut row = SmfRow::default();
        for r in 0..nrows {
            fill_smf_row(&mut row, &header.columns, smf, r);
            tw.write_row(&row).map_err(Error::Write)?;
        }
        wrote_any = true;
    }
    if let Some(sme) = &input.sme {
        let nrows = sme.nrows()?;
        if wrote_any {
            w.write_blank().map_err(Error::Write)?;
        }
        let header = Header {
            columns: sme.columns.iter().map(|(k, _)| parse_sme_col(k)).collect(),
        };
        let mut tw = w.start_sme(&header).map_err(Error::Write)?;
        let mut row = SmeRow::default();
        for r in 0..nrows {
            fill_sme_row(&mut row, &header.columns, sme, r);
            tw.write_row(&row).map_err(Error::Write)?;
        }
        wrote_any = true;
    }
    if !input.trailing_comments.is_empty() {
        if wrote_any {
            w.write_blank().map_err(Error::Write)?;
        }
        for c in input.trailing_comments {
            w.write_comment(c).map_err(Error::Write)?;
        }
    }
    Ok(())
}

fn build_table<'a, S: Copy, R: Default>(
    input: &TableInput<'a>,
    parse_col: fn(&'a str) -> Column<'a, S>,
    fill_row: fn(&mut R, &[Column<'a, S>], &TableInput<'a>, usize),
) -> Result<Table<'a, S, R>, Error> {
    let nrows = input.nrows()?;
    let header = Header {
        columns: input.columns.iter().map(|(k, _)| parse_col(k)).collect(),
    };
    let mut rows = Vec::with_capacity(nrows);
    for r in 0..nrows {
        let mut row = R::default();
        fill_row(&mut row, &header.columns, input, r);
        rows.push(row);
    }
    Ok(Table { header, rows })
}

fn build_mztab<'a>(
    input: &'a DocumentInput<'a>,
    base: Option<&[u8]>,
) -> Result<MzTab<'static>, Error> {
    use mztab_m::IntoOwned as _;
    let mut mztab = base.map_or_else(MzTab::default, |bytes| {
        mztab_m::parse_bytes(bytes).mztab.into_owned()
    });
    if !input.metadata.is_empty() {
        if base.is_some() {
            let mut buf = String::new();
            let mut merged: Vec<(String, String)> = mztab
                .metadata
                .entries()
                .into_iter()
                .map(|(k, v)| (k.to_string(), render_meta_value(v, &mut buf)))
                .collect();
            for (k, v) in &mztab.metadata.unknown {
                merged.push((k.as_str().to_string(), v.as_str().to_string()));
            }
            for &(k, v) in input.metadata {
                let is_repeatable = k.starts_with("colunit-");
                if !is_repeatable
                    && let Some((_, slot_val)) = merged.iter_mut().find(|(ek, _)| ek == k)
                {
                    *slot_val = v.to_string();
                } else {
                    merged.push((k.to_string(), v.to_string()));
                }
            }
            let refs: Vec<(&str, &str)> = merged
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            mztab.metadata = parse_mtd_section(&refs)?;
        } else {
            mztab.metadata = parse_mtd_section(input.metadata)?;
        }
    }
    if let Some(sml) = &input.sml {
        mztab.sml = Some(build_table(sml, parse_sml_col, fill_sml_row)?.into_owned());
    }
    if let Some(smf) = &input.smf {
        mztab.smf = Some(build_table(smf, parse_smf_col, fill_smf_row)?.into_owned());
    }
    if let Some(sme) = &input.sme {
        mztab.sme = Some(build_table(sme, parse_sme_col, fill_sme_row)?.into_owned());
    }
    for c in input.comments.iter().chain(input.trailing_comments.iter()) {
        mztab.layout.push_comment((*c).to_string());
    }
    Ok(mztab)
}

/// Writes a structured [`DocumentInput`] as TSV (streamed zero-DOM when
/// `base` is `None`) or JSON directly into `out`.
///
/// # Errors
///
/// Returns [`Error::Input`] if column lengths differ or metadata keys/values
/// contain tabs or line breaks, or [`Error::Write`] if serialization fails.
pub fn write_document_to(
    input: &DocumentInput<'_>,
    format: Format,
    base: Option<&[u8]>,
    out: &mut dyn fmt::Write,
) -> Result<(), Error> {
    if format == Format::Tsv && base.is_none() {
        return stream_tsv(input, out);
    }
    let mztab = build_mztab(input, base)?;
    let text = match format {
        Format::Tsv => mztab_m::to_string(&mztab),
        Format::Json => json::to_string(&mztab),
    }
    .map_err(Error::Write)?;
    out.write_str(&text)
        .map_err(|_| Error::Write(mztab_m::WriteError::Fmt))
}

/// Writes a structured [`DocumentInput`] to a new `String`.
///
/// # Errors
///
/// See [`write_document_to`].
pub fn write_document(
    input: &DocumentInput<'_>,
    format: Format,
    base: Option<&[u8]>,
) -> Result<String, Error> {
    let mut out = String::new();
    write_document_to(input, format, base, &mut out)?;
    Ok(out)
}

// --- Zero-DOM typed streaming writer ---

/// Typed columnar values accepted by [`DocumentStreamWriter`].
#[derive(Clone, Copy, Debug)]
pub enum ColumnValues<'a> {
    /// Optional UTF-8 text cells (`None` emits `null`).
    Text(&'a [Option<&'a str>]),
    /// Optional IEEE-754 floats (`None` emits `null`, NaN emits `NaN`, an infinity is an error).
    Float64(&'a [Option<f64>]),
    /// Optional signed 64-bit integers (`None` emits `null`).
    Int64(&'a [Option<i64>]),
    /// Optional signed 32-bit integers (`None` emits `null`).
    Int32(&'a [Option<i32>]),
    /// Dense IEEE-754 float slice (NaN emits `NaN`, an infinity is an error), suitable for zero-copy `NumPy` doubles.
    DenseFloat64(&'a [f64]),
    /// Dense 32-bit integer slice with an optional NA sentinel (e.g. `i32::MIN` for R integers).
    DenseInt32 {
        /// Contiguous integer buffer.
        values: &'a [i32],
        /// Sentinel value serialized as `null`.
        na_sentinel: Option<i32>,
    },
}

impl ColumnValues<'_> {
    /// Number of rows in this column.
    #[must_use]
    pub const fn len(&self) -> usize {
        match self {
            Self::Text(v) => v.len(),
            Self::Float64(v) => v.len(),
            Self::Int64(v) => v.len(),
            Self::Int32(v) => v.len(),
            Self::DenseFloat64(v) => v.len(),
            Self::DenseInt32 { values, .. } => values.len(),
        }
    }

    /// Returns `true` if this column has zero rows.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Columnar input for one streamed table (`SML`, `SMF`, or `SME`).
#[derive(Clone, Debug, Default)]
pub struct StreamTableInput<'a> {
    /// Columns in header order: `(header_label, typed_values)`.
    pub columns: Vec<(&'a str, ColumnValues<'a>)>,
}

impl StreamTableInput<'_> {
    fn nrows(&self) -> Result<usize, Error> {
        common_len(self.columns.iter().map(|(name, col)| (*name, col.len())))
    }
}

/// Formats an `f64` as an mzTab-M number: a plain decimal string (no scientific
/// notation, no `-0`), or `NaN` for a value that could not be calculated.
///
/// # Errors
///
/// Returns [`Error::Input`] for an infinity, which mzTab-M cannot represent.
pub fn fmt_f64_decimal(v: f64, buf: &mut String) -> Result<(), Error> {
    if v.is_nan() {
        buf.push_str("NaN");
    } else if v.is_infinite() {
        return Err(Error::Input(String::from(
            "an infinite number cannot be written in mzTab-M",
        )));
    } else if v == 0.0 {
        buf.push('0');
    } else {
        let _ = write!(buf, "{v}").ok();
    }
    Ok(())
}

fn check_no_tsv_control(label: &str, value: &str) -> Result<(), Error> {
    if value.contains(['\t', '\n', '\r']) {
        return Err(Error::Input(alloc::format!(
            "{label} contains a tab or line break"
        )));
    }
    Ok(())
}

fn check_no_line_break(label: &str, value: &str) -> Result<(), Error> {
    if value.contains(['\n', '\r']) {
        return Err(Error::Input(alloc::format!(
            "{label} contains a line break"
        )));
    }
    Ok(())
}

/// Zero-DOM, per-section streaming TSV writer over any [`core::fmt::Write`] sink.
///
/// Callers can stream `metadata`, then each table (`sml`, `smf`, `sme`) one at a time
/// and drop each table's buffers before building the next.
#[derive(Debug)]
pub struct DocumentStreamWriter<W> {
    out: W,
    wrote_any: bool,
    line_buf: String,
}

impl<W: fmt::Write> DocumentStreamWriter<W> {
    /// Creates a new streaming writer wrapping `out`.
    #[must_use]
    pub const fn new(out: W) -> Self {
        Self {
            out,
            wrote_any: false,
            line_buf: String::new(),
        }
    }

    fn write_raw_line(&mut self, s: &str) -> Result<(), Error> {
        self.out
            .write_str(s)
            .map_err(|_| Error::Write(mztab_m::WriteError::Fmt))
    }

    /// Writes `MTD` metadata (in canonical field order) and optional header `COM` comments.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Input`] if any metadata key/value or comment contains tabs or line breaks,
    /// or [`Error::Write`] if the sink fails.
    pub fn write_metadata(
        &mut self,
        metadata: &[(&str, &str)],
        comments: &[&str],
    ) -> Result<(), Error> {
        if !metadata.is_empty() {
            let meta = parse_mtd_section(metadata)?;
            let mut w = TsvWriter::new(&mut self.out);
            w.write_metadata(&meta).map_err(Error::Write)?;
            self.wrote_any = true;
        }
        if !comments.is_empty() {
            let mut w = TsvWriter::new(&mut self.out);
            for c in comments {
                check_no_line_break("comment", c)?;
                w.write_comment(c).map_err(Error::Write)?;
            }
            self.wrote_any = true;
        }
        Ok(())
    }

    fn write_section(
        &mut self,
        header_prefix: &str,
        row_prefix: &str,
        table: &StreamTableInput<'_>,
    ) -> Result<(), Error> {
        let nrows = table.nrows()?;
        if self.wrote_any {
            self.write_raw_line("\n")?;
        }
        self.line_buf.clear();
        self.line_buf.push_str(header_prefix);
        for (name, _) in &table.columns {
            check_no_tsv_control("column header", name)?;
            self.line_buf.push('\t');
            self.line_buf.push_str(name);
        }
        self.line_buf.push('\n');
        self.out
            .write_str(&self.line_buf)
            .map_err(|_| Error::Write(mztab_m::WriteError::Fmt))?;

        for r in 0..nrows {
            self.line_buf.clear();
            self.line_buf.push_str(row_prefix);
            for (_, col) in &table.columns {
                self.line_buf.push('\t');
                match col {
                    ColumnValues::Text(vals) => match vals.get(r).copied().flatten() {
                        None => self.line_buf.push_str(NULL),
                        Some(s) => {
                            if s.is_empty() {
                                self.line_buf.push_str(NULL);
                            } else {
                                check_no_tsv_control("cell value", s)?;
                                self.line_buf.push_str(s);
                            }
                        }
                    },
                    ColumnValues::Float64(vals) => match vals.get(r).copied().flatten() {
                        None => self.line_buf.push_str(NULL),
                        Some(v) => fmt_f64_decimal(v, &mut self.line_buf)?,
                    },
                    ColumnValues::Int64(vals) => match vals.get(r).copied().flatten() {
                        None => self.line_buf.push_str(NULL),
                        Some(v) => {
                            let _ = write!(self.line_buf, "{v}").ok();
                        }
                    },
                    ColumnValues::Int32(vals) => match vals.get(r).copied().flatten() {
                        None => self.line_buf.push_str(NULL),
                        Some(v) => {
                            let _ = write!(self.line_buf, "{v}").ok();
                        }
                    },
                    ColumnValues::DenseFloat64(vals) => match vals.get(r).copied() {
                        None => self.line_buf.push_str(NULL),
                        Some(v) => fmt_f64_decimal(v, &mut self.line_buf)?,
                    },
                    ColumnValues::DenseInt32 {
                        values,
                        na_sentinel,
                    } => match values.get(r).copied() {
                        None => self.line_buf.push_str(NULL),
                        Some(v) if *na_sentinel == Some(v) => self.line_buf.push_str(NULL),
                        Some(v) => {
                            let _ = write!(self.line_buf, "{v}").ok();
                        }
                    },
                }
            }
            self.line_buf.push('\n');
            self.out
                .write_str(&self.line_buf)
                .map_err(|_| Error::Write(mztab_m::WriteError::Fmt))?;
        }
        self.wrote_any = true;
        Ok(())
    }

    /// Streams an `SML` section (`SMH` header + `SML` rows).
    ///
    /// # Errors
    ///
    /// Returns [`Error::Input`] if column lengths differ, any cell contains tabs/line breaks,
    /// or a number is infinite, or [`Error::Write`] if the sink fails.
    pub fn write_sml(&mut self, table: &StreamTableInput<'_>) -> Result<(), Error> {
        self.write_section("SMH", "SML", table)
    }

    /// Streams an `SMF` section (`SFH` header + `SMF` rows).
    ///
    /// # Errors
    ///
    /// See [`Self::write_sml`].
    pub fn write_smf(&mut self, table: &StreamTableInput<'_>) -> Result<(), Error> {
        self.write_section("SFH", "SMF", table)
    }

    /// Streams an `SME` section (`SEH` header + `SME` rows).
    ///
    /// # Errors
    ///
    /// See [`Self::write_sml`].
    pub fn write_sme(&mut self, table: &StreamTableInput<'_>) -> Result<(), Error> {
        self.write_section("SEH", "SME", table)
    }

    /// Writes optional trailing `COM` comments and returns the underlying sink.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Input`] if any comment contains tabs/line breaks or [`Error::Write`] if writing fails.
    pub fn finish(mut self, trailing_comments: &[&str]) -> Result<W, Error> {
        if !trailing_comments.is_empty() {
            if self.wrote_any {
                self.write_raw_line("\n")?;
            }
            let mut w = TsvWriter::new(&mut self.out);
            for c in trailing_comments {
                check_no_line_break("trailing comment", c)?;
                w.write_comment(c).map_err(Error::Write)?;
            }
        }
        Ok(self.out)
    }
}
