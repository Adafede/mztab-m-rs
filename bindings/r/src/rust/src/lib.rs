//! The native part of the `mztabm` R package: thin wrappers over
//! `mztab-m-api`. The R functions in `R/mztabm.R` add defaults and turn the
//! columns into data frames.
#![expect(
    clippy::needless_pass_by_value,
    clippy::used_underscore_binding,
    reason = "`#[extendr]` passes R vectors by value and names bindings with underscores"
)]

use std::fmt;
use std::io::{BufWriter, Write as _};

use extendr_api::prelude::*;
use mztab_m_api::{
    ColumnValues, DocumentData, DocumentInput, DocumentStreamWriter, Fact, Format, Settings,
    StreamTableInput, TableData, TableInput, Vocabularies, fmt_f64_decimal,
};

/// A result; the R wrapper turns its error into an R error.
type Result<T> = std::result::Result<T, Error>;

struct IoFmtWriter<W> {
    inner: W,
    io_err: Option<std::io::Error>,
}

impl<W: std::io::Write> fmt::Write for IoFmtWriter<W> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.inner.write_all(s.as_bytes()).map_err(|e| {
            self.io_err = Some(e);
            fmt::Error
        })
    }
}

/// `list(value = ..., error = NULL)` or `list(value = NULL, error = "...")`:
/// an `Err` returned through extendr would print a Rust panic before the R
/// error, so the R side raises it instead (`R/extendr-wrappers.R`).
fn outcome<T: Into<Robj>>(result: Result<T>) -> List {
    match result {
        Ok(value) => list!(value = value.into(), error = NULL),
        Err(e) => list!(value = NULL, error = e.to_string()),
    }
}

fn api_err(e: impl std::fmt::Display) -> Error {
    Error::Other(e.to_string())
}

fn records_to_list(records: &[mztab_m_api::Record]) -> List {
    let column = |f: fn(&mztab_m_api::Record) -> Option<&str>| text_column(records, f);
    list!(
        code = column(|r| Some(r.code)),
        severity = column(|r| Some(r.severity)),
        layer = column(|r| Some(r.layer)),
        line = integers(records.iter().map(|r| r.line)),
        column = integers(records.iter().map(|r| r.column)),
        cell = integers(records.iter().map(|r| r.cell)),
        location = column(|r| Some(r.location.as_str())),
        summary = column(|r| Some(r.summary)),
        detail = column(|r| r.detail.as_deref()),
        spec = column(|r| Some(r.spec.as_str()))
    )
}

fn table_to_robj(table: &TableData) -> Result<Robj> {
    let names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
    let cols: Vec<Robj> = table
        .columns
        .iter()
        .map(|c| Robj::from(text(c.values.iter().map(Option::as_deref))))
        .collect();
    Ok(List::from_names_and_values(names, cols)?.into())
}

fn doc_to_list(doc: &DocumentData) -> Result<List> {
    let meta_keys: Strings = doc
        .metadata
        .iter()
        .map(|(k, _)| Rstr::from(k.as_str()))
        .collect();
    let meta_vals: Strings = doc
        .metadata
        .iter()
        .map(|(_, v)| Rstr::from(v.as_str()))
        .collect();
    let sml = match &doc.sml {
        Some(t) => table_to_robj(t)?,
        None => r!(NULL),
    };
    let smf = match &doc.smf {
        Some(t) => table_to_robj(t)?,
        None => r!(NULL),
    };
    let sme = match &doc.sme {
        Some(t) => table_to_robj(t)?,
        None => r!(NULL),
    };
    let comments: Strings = doc
        .comments
        .iter()
        .map(|c| Rstr::from(c.as_str()))
        .collect();
    let findings = records_to_list(&doc.findings);
    Ok(list!(
        metadata = list!(key = meta_keys, value = meta_vals),
        sml = sml,
        smf = smf,
        sme = sme,
        comments = comments,
        findings = findings
    ))
}

type OwnedTable = Vec<(String, Vec<Option<String>>)>;

fn as_table_input(owned: Option<&OwnedTable>) -> Option<TableInput<'_>> {
    owned.map(|cols| TableInput {
        columns: cols
            .iter()
            .map(|(n, v)| (n.as_str(), v.iter().map(Option::as_deref).collect()))
            .collect(),
    })
}

/// Extracts UTF-8 string or raw bytes directly, preserving invalid UTF-8 and NUL.
fn extract_bytes(text: &Robj) -> Result<&[u8]> {
    if let Some(raw) = text.as_raw_slice() {
        return Ok(raw);
    }
    if let Some(s) = text.as_str() {
        return Ok(s.as_bytes());
    }
    Err(Error::Other(
        "`text` must be one non-NA character string or a raw vector".to_owned(),
    ))
}

fn extract_strings_vec(s: &Strings, arg: &str) -> Result<Vec<String>> {
    let mut out = Vec::with_capacity(s.len());
    for entry in s.iter() {
        if entry.is_na() {
            return Err(Error::Other(format!("`{arg}` must not contain NA")));
        }
        out.push(entry.as_ref().to_owned());
    }
    Ok(out)
}

fn extract_strings<'a>(strings: &'a Strings, name: &str) -> Result<Vec<&'a str>> {
    let mut out = Vec::with_capacity(strings.len());
    for entry in strings.iter() {
        if entry.is_na() {
            return Err(Error::Other(format!("`{name}` must not contain NA")));
        }
        out.push(entry.as_ref());
    }
    Ok(out)
}

fn vocab_ref(robj: &Robj) -> Result<&ExternalPtr<Vocabularies>> {
    <&ExternalPtr<Vocabularies>>::try_from(robj)
        .map_err(|_| Error::Other("expected an `mztabm_vocabularies` object".to_owned()))
}

/// The format: `"tsv"`, `"json"`, or `NULL` to detect it from the bytes.
fn format(given: Nullable<&str>, name: &str, bytes: &[u8]) -> Result<Format> {
    let given = match given {
        Nullable::Null => None,
        Nullable::NotNull(s) => Some(s),
    };
    Format::resolve(given, name, bytes).map_err(api_err)
}

const MAX_EXACT_R_DOUBLE: u64 = 1_u64 << 53;

#[expect(
    clippy::cast_precision_loss,
    reason = "guarded to <= 2^53, where R double represents integer counts exactly"
)]
fn count_robj(n: usize) -> Result<Robj> {
    if let Ok(i) = i32::try_from(n) {
        return Ok(Robj::from(i));
    }
    if u64::try_from(n).is_ok_and(|v| v <= MAX_EXACT_R_DOUBLE) {
        return Ok(Robj::from(n as f64));
    }
    Err(Error::Other(
        "count exceeds exact R double integer range (2^53)".to_owned(),
    ))
}

/// Text or NA.
fn text<'a>(values: impl Iterator<Item = Option<&'a str>>) -> Strings {
    values
        .map(|v| v.map_or_else(Rstr::na, Rstr::from))
        .collect()
}

/// Integers, promoting to doubles if any present value exceeds `i32::MAX`.
fn integers(values: impl Iterator<Item = Option<u32>>) -> Robj {
    let vals: Vec<Option<u32>> = values.collect();
    if vals
        .iter()
        .all(|v| v.is_none_or(|n| i32::try_from(n).is_ok()))
    {
        vals.into_iter()
            .map(|v| {
                v.and_then(|n| i32::try_from(n).ok())
                    .map_or_else(Rint::na, Rint::from)
            })
            .collect::<Integers>()
            .into()
    } else {
        vals.into_iter()
            .map(|v| v.map_or_else(Rfloat::na, |n| Rfloat::from(f64::from(n))))
            .collect::<Doubles>()
            .into()
    }
}

/// Parses OBO 1.4 vocabulary texts into a reusable external pointer.
#[extendr]
fn mztabm_vocabularies(vocabularies: Strings) -> List {
    outcome(build_vocabularies(&vocabularies))
}

fn build_vocabularies(vocabularies: &Strings) -> Result<ExternalPtr<Vocabularies>> {
    let obo = extract_strings(vocabularies, "vocabularies")?;
    Ok(ExternalPtr::new(Vocabularies::parse(&obo)))
}

/// Number of OBO documents held by an `mztabm_vocabularies` object.
#[extendr]
fn mztabm_vocabularies_len(vocabularies: Robj) -> List {
    outcome(vocab_ref(&vocabularies).and_then(|v| count_robj(v.try_addr()?.len())))
}

/// Findings of `text`, as named columns.
#[extendr]
fn mztabm_validate(
    text: Robj,
    vocabularies: Robj,
    layer: &str,
    severity_codes: Strings,
    severity_levels: Strings,
    format: Nullable<&str>,
) -> List {
    outcome(validate(
        &text,
        &vocabularies,
        layer,
        &severity_codes,
        &severity_levels,
        format,
    ))
}

fn validate(
    text: &Robj,
    vocabularies: &Robj,
    layer: &str,
    severity_codes: &Strings,
    severity_levels: &Strings,
    format: Nullable<&str>,
) -> Result<List> {
    let bytes = extract_bytes(text)?;
    let format = self::format(format, "", bytes)?;
    let mut settings = Settings::default().named_layer(layer).map_err(api_err)?;
    if severity_codes.len() != severity_levels.len() {
        return Err(Error::Other(
            "`severity_codes` and `severity_levels` must have the same length".to_owned(),
        ));
    }
    for (code, level) in severity_codes.iter().zip(severity_levels.iter()) {
        if code.is_na() || level.is_na() || code.as_ref().is_empty() {
            return Err(Error::Other(
                "`severities` must have non-NA, non-empty names and non-NA values".to_owned(),
            ));
        }
        settings = settings
            .set_code(code.as_ref(), level.as_ref())
            .map_err(api_err)?;
    }
    let records = if let Ok(vocab) = <&ExternalPtr<Vocabularies>>::try_from(vocabularies) {
        mztab_m_api::check_with(bytes, format, vocab.try_addr()?, &settings)
    } else if let Ok(strings) = Strings::try_from(vocabularies.clone()) {
        let obo = extract_strings(&strings, "vocabularies")?;
        mztab_m_api::check(bytes, format, &obo, &settings)
    } else {
        return Err(Error::Other(
            "`vocabularies` must be a character vector without NA or an `mztabm_vocabularies` object".to_owned(),
        ));
    };
    let column = |f: fn(&mztab_m_api::Record) -> Option<&str>| text_column(&records, f);
    Ok(list!(
        code = column(|r| Some(r.code)),
        severity = column(|r| Some(r.severity)),
        layer = column(|r| Some(r.layer)),
        line = integers(records.iter().map(|r| r.line)),
        column = integers(records.iter().map(|r| r.column)),
        cell = integers(records.iter().map(|r| r.cell)),
        location = column(|r| Some(r.location.as_str())),
        summary = column(|r| Some(r.summary)),
        detail = column(|r| r.detail.as_deref()),
        spec = column(|r| Some(r.spec.as_str()))
    ))
}

fn text_column(
    records: &[mztab_m_api::Record],
    f: fn(&mztab_m_api::Record) -> Option<&str>,
) -> Strings {
    text(records.iter().map(f))
}

/// Parses an mzTab-M document from text or raw bytes into structured columns.
#[extendr]
fn mztabm_read(text: Robj, format: Nullable<&str>, validate: bool) -> List {
    outcome((|| -> Result<List> {
        let bytes = extract_bytes(&text)?;
        let format = self::format(format, "", bytes)?;
        let doc = mztab_m_api::parse_document_with_options(bytes, format, validate);
        doc_to_list(&doc)
    })())
}

/// Reads and parses an mzTab-M file from disk into structured columns.
#[extendr]
fn mztabm_read_file(path: &str, format: Nullable<&str>, validate: bool) -> List {
    outcome((|| -> Result<List> {
        let bytes = std::fs::read(path).map_err(api_err)?;
        let format = self::format(format, path, &bytes)?;
        let doc = mztab_m_api::parse_document_with_options(&bytes, format, validate);
        doc_to_list(&doc)
    })())
}

fn stream_r_table<W: fmt::Write>(
    writer: &mut DocumentStreamWriter<W>,
    obj: Nullable<List>,
    kind: u8,
) -> Result<()> {
    enum ColBuf<'a> {
        Chars(Vec<Option<String>>),
        Real(Vec<Option<f64>>),
        Int(&'a [i32]),
    }
    let Nullable::NotNull(list) = obj else {
        return Ok(());
    };
    let entries: Vec<(&str, Robj)> = list.iter().collect();
    let mut names: Vec<String> = Vec::with_capacity(entries.len());
    let mut cols_buf: Vec<ColBuf<'_>> = Vec::with_capacity(entries.len());
    for (name, val) in &entries {
        names.push((*name).to_owned());
        if let Some(real) = val.as_real_slice() {
            let vals = real.iter().map(|&x| (!x.is_na()).then_some(x)).collect();
            cols_buf.push(ColBuf::Real(vals));
        } else if let Some(ints) = val.as_integer_slice() {
            cols_buf.push(ColBuf::Int(ints));
        } else if let Some(strs) = val.as_str_vector() {
            let vals = strs
                .into_iter()
                .map(|s| {
                    if s == <&str>::na() {
                        None
                    } else {
                        Some(s.to_owned())
                    }
                })
                .collect();
            cols_buf.push(ColBuf::Chars(vals));
        } else {
            return Err(Error::Other(format!(
                "table column `{name}` must be a character, double, or integer vector"
            )));
        }
    }
    let text_refs: Vec<Vec<Option<&str>>> = cols_buf
        .iter()
        .map(|cb| match cb {
            ColBuf::Chars(v) => v.iter().map(Option::as_deref).collect(),
            _ => Vec::new(),
        })
        .collect();
    let columns: Vec<(&str, ColumnValues<'_>)> = names
        .iter()
        .zip(cols_buf.iter().zip(&text_refs))
        .map(|(n, (cb, refs))| {
            let cv = match cb {
                ColBuf::Chars(_) => ColumnValues::Text(refs.as_slice()),
                ColBuf::Real(v) => ColumnValues::Float64(v),
                ColBuf::Int(s) => ColumnValues::DenseInt32 {
                    values: s,
                    na_sentinel: Some(i32::MIN),
                },
            };
            (n.as_str(), cv)
        })
        .collect();
    let input = StreamTableInput { columns };
    match kind {
        0 => writer.write_sml(&input).map_err(api_err),
        1 => writer.write_smf(&input).map_err(api_err),
        _ => writer.write_sme(&input).map_err(api_err),
    }
}

fn extract_table_as_text(obj: Nullable<List>) -> Result<Option<OwnedTable>> {
    let Nullable::NotNull(list) = obj else {
        return Ok(None);
    };
    let mut cols = Vec::with_capacity(list.len());
    let mut buf = String::new();
    for (name, val) in list.iter() {
        let vals: Vec<Option<String>> = if let Some(real) = val.as_real_slice() {
            real.iter()
                .map(|&x| {
                    if x.is_na() {
                        return Ok(None);
                    }
                    buf.clear();
                    fmt_f64_decimal(x, &mut buf).map_err(api_err)?;
                    Ok(Some(buf.clone()))
                })
                .collect::<Result<_>>()?
        } else if let Some(ints) = val.as_integer_slice() {
            ints.iter()
                .map(|&x| {
                    if x == i32::MIN {
                        None
                    } else {
                        Some(x.to_string())
                    }
                })
                .collect()
        } else if let Some(strs) = val.as_str_vector() {
            strs.into_iter()
                .map(|s| {
                    if s == <&str>::na() {
                        None
                    } else {
                        Some(s.to_owned())
                    }
                })
                .collect()
        } else {
            return Err(Error::Other(format!(
                "table column `{name}` must be a character, double, or integer vector"
            )));
        };
        cols.push((name.to_owned(), vals));
    }
    Ok(Some(cols))
}

fn prepare_meta_pairs(meta_keys: &Strings, meta_values: &Strings) -> Result<Vec<(String, String)>> {
    if meta_keys.len() != meta_values.len() {
        return Err(Error::Other(
            "`meta_keys` and `meta_values` must have the same length".to_owned(),
        ));
    }
    let mut out = Vec::with_capacity(meta_keys.len());
    for (k, v) in meta_keys.iter().zip(meta_values.iter()) {
        if k.is_na() || v.is_na() {
            return Err(Error::Other(
                "metadata keys and values must not contain NA".to_owned(),
            ));
        }
        out.push((k.as_ref().to_owned(), v.as_ref().to_owned()));
    }
    Ok(out)
}

/// Writes a structured mzTab-M document to a TSV or JSON string.
#[extendr]
#[expect(
    clippy::too_many_arguments,
    reason = "extendr FFI mirrors DocumentInput"
)]
fn mztabm_write(
    meta_keys: Strings,
    meta_values: Strings,
    sml: Nullable<List>,
    smf: Nullable<List>,
    sme: Nullable<List>,
    comments: Strings,
    trailing_comments: Strings,
    format: &str,
    base: Robj,
) -> List {
    outcome((|| -> Result<String> {
        let fmt = format.parse::<Format>().map_err(api_err)?;
        let meta = prepare_meta_pairs(&meta_keys, &meta_values)?;
        let meta_refs: Vec<(&str, &str)> =
            meta.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let c_owned = extract_strings_vec(&comments, "comments")?;
        let t_owned = extract_strings_vec(&trailing_comments, "trailing_comments")?;
        let c_refs: Vec<&str> = c_owned.iter().map(String::as_str).collect();
        let t_refs: Vec<&str> = t_owned.iter().map(String::as_str).collect();
        if fmt == Format::Tsv && base.is_null() {
            let mut writer = DocumentStreamWriter::new(String::new());
            writer
                .write_metadata(&meta_refs, &c_refs)
                .map_err(api_err)?;
            stream_r_table(&mut writer, sml, 0)?;
            stream_r_table(&mut writer, smf, 1)?;
            stream_r_table(&mut writer, sme, 2)?;
            return writer.finish(&t_refs).map_err(api_err);
        }
        let summary_tbl = extract_table_as_text(sml)?;
        let feature_tbl = extract_table_as_text(smf)?;
        let evidence_tbl = extract_table_as_text(sme)?;
        let base_bytes = if base.is_null() {
            None
        } else {
            Some(extract_bytes(&base)?)
        };
        let input = DocumentInput {
            metadata: &meta_refs,
            sml: as_table_input(summary_tbl.as_ref()),
            smf: as_table_input(feature_tbl.as_ref()),
            sme: as_table_input(evidence_tbl.as_ref()),
            comments: &c_refs,
            trailing_comments: &t_refs,
        };
        mztab_m_api::write_document(&input, fmt, base_bytes).map_err(api_err)
    })())
}

/// Streams a structured mzTab-M document directly to a file path on disk.
#[extendr]
#[expect(
    clippy::too_many_arguments,
    reason = "extendr FFI mirrors DocumentInput"
)]
fn mztabm_write_file(
    path: &str,
    meta_keys: Strings,
    meta_values: Strings,
    sml: Nullable<List>,
    smf: Nullable<List>,
    sme: Nullable<List>,
    comments: Strings,
    trailing_comments: Strings,
    format: &str,
    base: Robj,
) -> List {
    outcome((|| -> Result<bool> {
        let fmt = format.parse::<Format>().map_err(api_err)?;
        let meta = prepare_meta_pairs(&meta_keys, &meta_values)?;
        let meta_refs: Vec<(&str, &str)> =
            meta.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let c_owned = extract_strings_vec(&comments, "comments")?;
        let t_owned = extract_strings_vec(&trailing_comments, "trailing_comments")?;
        let c_refs: Vec<&str> = c_owned.iter().map(String::as_str).collect();
        let t_refs: Vec<&str> = t_owned.iter().map(String::as_str).collect();
        if fmt == Format::Tsv && base.is_null() {
            let file = std::fs::File::create(path).map_err(api_err)?;
            let mut sink = IoFmtWriter {
                inner: BufWriter::with_capacity(256 * 1024, file),
                io_err: None,
            };
            let stream_res: Result<()> = (|| {
                let mut writer = DocumentStreamWriter::new(&mut sink);
                writer
                    .write_metadata(&meta_refs, &c_refs)
                    .map_err(api_err)?;
                stream_r_table(&mut writer, sml, 0)?;
                stream_r_table(&mut writer, smf, 1)?;
                stream_r_table(&mut writer, sme, 2)?;
                writer.finish(&t_refs).map_err(api_err)?;
                Ok(())
            })();
            if let Err(e) = stream_res {
                if let Some(io_e) = sink.io_err.take() {
                    return Err(api_err(io_e));
                }
                return Err(e);
            }
            sink.inner.flush().map_err(api_err)?;
            return Ok(true);
        }
        let summary_tbl = extract_table_as_text(sml)?;
        let feature_tbl = extract_table_as_text(smf)?;
        let evidence_tbl = extract_table_as_text(sme)?;
        let base_bytes = if base.is_null() {
            None
        } else {
            Some(extract_bytes(&base)?)
        };
        let input = DocumentInput {
            metadata: &meta_refs,
            sml: as_table_input(summary_tbl.as_ref()),
            smf: as_table_input(feature_tbl.as_ref()),
            sme: as_table_input(evidence_tbl.as_ref()),
            comments: &c_refs,
            trailing_comments: &t_refs,
        };
        let file = std::fs::File::create(path).map_err(api_err)?;
        let mut writer = IoFmtWriter {
            inner: BufWriter::with_capacity(256 * 1024, file),
            io_err: None,
        };
        if let Err(e) = mztab_m_api::write_document_to(&input, fmt, base_bytes, &mut writer) {
            if let Some(io_e) = writer.io_err.take() {
                return Err(api_err(io_e));
            }
            return Err(api_err(e));
        }
        writer.inner.flush().map_err(api_err)?;
        Ok(true)
    })())
}

/// Parses an mzTab-M `[cv, acc, name, value]` parameter into a named list.
#[extendr]
fn mztabm_parse_param(text: &str) -> List {
    outcome((|| -> Result<List> {
        let p = mztab_m_api::parse_param(text).map_err(api_err)?;
        Ok(list!(
            cv_label = p.cv_label.map_or_else(Rstr::na, Rstr::from),
            accession = p.accession.map_or_else(Rstr::na, Rstr::from),
            name = Rstr::from(p.name.as_str()),
            value = p.value.map_or_else(Rstr::na, Rstr::from)
        ))
    })())
}

/// Formats a CV or user parameter into canonical mzTab-M syntax.
#[extendr]
fn mztabm_format_param(
    name: &str,
    cv_label: Nullable<&str>,
    accession: Nullable<&str>,
    value: Nullable<&str>,
) -> List {
    fn nullable_str(n: Nullable<&str>) -> Option<&str> {
        match n {
            Nullable::Null => None,
            Nullable::NotNull(s) => Some(s),
        }
    }
    outcome(
        mztab_m_api::format_param(
            nullable_str(cv_label),
            nullable_str(accession),
            name,
            nullable_str(value),
        )
        .map_err(api_err),
    )
}

/// `text` converted to `to`; with `lossy`, unknown content is dropped.
#[extendr]
fn mztabm_convert(text: Robj, to: &str, lossy: bool, format: Nullable<&str>) -> List {
    outcome(convert(&text, to, lossy, format))
}

fn convert(text: &Robj, to: &str, lossy: bool, format: Nullable<&str>) -> Result<String> {
    let bytes = extract_bytes(text)?;
    let from = self::format(format, "", bytes)?;
    let to = to.parse::<Format>().map_err(api_err)?;
    mztab_m_api::convert(bytes, from, to, lossy).map_err(api_err)
}

/// The canonical form of `text`, in its own format.
#[extendr]
fn mztabm_canonical(text: Robj, format: Nullable<&str>) -> List {
    outcome(canonical(&text, format))
}

fn canonical(text: &Robj, format: Nullable<&str>) -> Result<String> {
    let bytes = extract_bytes(text)?;
    let format = self::format(format, "", bytes)?;
    mztab_m_api::canonical(bytes, format).map_err(api_err)
}

/// A summary of `text`, as a named list.
#[extendr]
fn mztabm_inspect(text: Robj, format: Nullable<&str>) -> List {
    outcome(inspect(&text, format))
}

fn inspect(text: &Robj, format: Nullable<&str>) -> Result<List> {
    let bytes = extract_bytes(text)?;
    let format = self::format(format, "", bytes)?;
    let facts = mztab_m_api::inspect(bytes, format);
    let names: Vec<&str> = facts.iter().map(|(k, _)| *k).collect();
    let values: Vec<Robj> = facts
        .into_iter()
        .map(|(_, fact)| match fact {
            Fact::Text(t) => Ok(t.map_or_else(|| Robj::from(Rstr::na()), Robj::from)),
            Fact::Count(n) => count_robj(n),
            Fact::Rows(n) => n.map_or_else(|| Ok(Robj::from(Rint::na())), count_robj),
        })
        .collect::<Result<Vec<Robj>>>()?;
    List::from_names_and_values(names, values)
}

/// The finding codes, as named columns.
#[extendr]
fn mztabm_codes() -> List {
    let all = mztab_m_api::codes();
    let col = |f: fn(&mztab_m_api::CodeRecord) -> &str| -> Strings {
        all.iter().map(|c| Rstr::from(f(c))).collect()
    };
    list!(
        code = col(|c| c.code),
        layer = col(|c| c.layer),
        requirement = col(|c| c.requirement),
        summary = col(|c| c.summary),
        spec = col(|c| c.spec.as_str())
    )
}

/// The pinned specification commit.
#[extendr]
fn mztabm_spec_commit() -> &'static str {
    mztab_m_api::SPEC_COMMIT
}

/// The pinned specification version.
#[extendr]
fn mztabm_spec_version() -> &'static str {
    mztab_m_api::SPEC_VERSION
}

/// Number of unique terms parsed from OBO 1.4 `text` or held in `mztabm_vocabularies`.
#[extendr]
fn mztabm_vocabulary_size(text: Robj) -> List {
    outcome(vocabulary_size(&text))
}

fn vocabulary_size(text: &Robj) -> Result<Robj> {
    if let Ok(vocab) = <&ExternalPtr<Vocabularies>>::try_from(text) {
        return count_robj(vocab.try_addr()?.term_count());
    }
    let Some(s) = text.as_str() else {
        return Err(Error::Other(
            "`text` must be one non-NA character string or an `mztabm_vocabularies` object"
                .to_owned(),
        ));
    };
    count_robj(mztab_m_api::vocabulary_size(s))
}

extendr_module! {
    mod mztabm;
    fn mztabm_validate;
    fn mztabm_read;
    fn mztabm_read_file;
    fn mztabm_write;
    fn mztabm_write_file;
    fn mztabm_parse_param;
    fn mztabm_format_param;
    fn mztabm_convert;
    fn mztabm_canonical;
    fn mztabm_inspect;
    fn mztabm_codes;
    fn mztabm_spec_commit;
    fn mztabm_spec_version;
    fn mztabm_vocabularies;
    fn mztabm_vocabularies_len;
    fn mztabm_vocabulary_size;
}
