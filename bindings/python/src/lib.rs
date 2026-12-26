//! The native part of the `mztab_m` Python package: thin wrappers over
//! `mztab-m-api`. Everything is plain data on the Python side: findings are
//! dicts, documents are strings.

use std::fmt;
use std::io::{BufWriter, Write as _};

use mztab_m_api::{
    ColumnValues, DocumentData, DocumentInput, DocumentStreamWriter, Error, Fact, Format, Record,
    SPEC_COMMIT, SPEC_VERSION, Settings, StreamTableInput, TableData, TableInput, fmt_f64_decimal,
};
use pyo3::exceptions::{PyOSError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyDict, PyList, PyMapping, PyString};

/// A Python `ValueError` for a bad argument or an unwritable document.
fn error(e: &Error) -> PyErr {
    PyValueError::new_err(e.to_string())
}

/// Bridges `std::io::Write` to `core::fmt::Write` for zero-DOM streaming to disk.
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

/// The bytes of a `str`, `bytes`, or `bytearray` argument.
fn bytes(text: &Bound<'_, PyAny>) -> PyResult<Vec<u8>> {
    if let Ok(s) = text.cast::<PyString>() {
        return s.extract::<String>().map(String::into_bytes);
    }
    if let Ok(b) = text.cast::<PyBytes>() {
        return Ok(b.as_bytes().to_vec());
    }
    if let Ok(array) = text.cast::<PyByteArray>() {
        return Ok(array.to_vec());
    }
    Err(PyTypeError::new_err("expected str, bytes, or bytearray"))
}

/// The format: given (`"tsv"` or `"json"`), or detected from the text.
fn format(given: Option<&str>, name: &str, bytes: &[u8]) -> PyResult<Format> {
    Format::resolve(given, name, bytes).map_err(|e| error(&e))
}

/// The `str` items of `vocabularies`: a sequence of OBO texts, but not a
/// `str` or `bytes` itself, which would otherwise iterate as characters.
fn obo_texts(given: Option<&Bound<'_, PyAny>>) -> PyResult<Vec<String>> {
    let Some(v) = given else {
        return Ok(Vec::new());
    };
    if v.is_instance_of::<PyString>()
        || v.is_instance_of::<PyBytes>()
        || v.is_instance_of::<PyByteArray>()
    {
        return Err(PyTypeError::new_err(
            "`vocabularies` must be a sequence of OBO strings, not str or bytes",
        ));
    }
    v.extract()
}

/// A finding as the dict documented on [`validate`].
fn finding<'py>(py: Python<'py>, r: &Record) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("code", r.code)?;
    d.set_item("severity", r.severity)?;
    d.set_item("layer", r.layer)?;
    d.set_item("line", r.line)?;
    d.set_item("column", r.column)?;
    d.set_item("cell", r.cell)?;
    d.set_item("location", &r.location)?;
    d.set_item("summary", r.summary)?;
    d.set_item("detail", r.detail.as_deref())?;
    d.set_item("spec", &r.spec)?;
    Ok(d)
}

fn parse_settings(layer: &str, severities: Option<&Bound<'_, PyMapping>>) -> PyResult<Settings> {
    let overrides: Vec<(String, String)> = match severities {
        Some(map) => map.items()?.extract()?,
        None => Vec::new(),
    };
    Settings::parse(
        layer,
        overrides.iter().map(|(c, l)| (c.as_str(), l.as_str())),
    )
    .map_err(|e| error(&e))
}

fn table_to_dict<'py>(py: Python<'py>, table: &TableData) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    for col in &table.columns {
        let list = PyList::new(py, col.values.iter().map(Option::as_deref))?;
        d.set_item(&col.name, list)?;
    }
    Ok(d)
}

fn table_to_rows<'py>(py: Python<'py>, table: &TableData) -> PyResult<Bound<'py, PyList>> {
    let keys: Vec<Bound<'py, PyString>> = table
        .columns
        .iter()
        .map(|c| PyString::intern(py, &c.name))
        .collect();
    let rows = PyList::empty(py);
    for r in 0..table.nrows {
        let d = PyDict::new(py);
        for (key, col) in keys.iter().zip(&table.columns) {
            let val = col.values.get(r).and_then(Option::as_deref);
            d.set_item(key, val)?;
        }
        rows.append(d)?;
    }
    Ok(rows)
}

fn check_orient(orient: &str) -> PyResult<bool> {
    match orient {
        "columns" => Ok(false),
        "rows" => Ok(true),
        _ => Err(PyValueError::new_err(format!(
            "invalid orient `{orient}`: expected 'columns' or 'rows'"
        ))),
    }
}

fn doc_to_dict<'py>(
    py: Python<'py>,
    doc: &DocumentData,
    as_rows: bool,
) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    let meta: Vec<(&str, &str)> = doc
        .metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    d.set_item("metadata", meta)?;
    let convert_tbl = |t: &TableData| -> PyResult<Bound<'py, PyAny>> {
        if as_rows {
            Ok(table_to_rows(py, t)?.into_any())
        } else {
            Ok(table_to_dict(py, t)?.into_any())
        }
    };
    d.set_item("sml", doc.sml.as_ref().map(convert_tbl).transpose()?)?;
    d.set_item("smf", doc.smf.as_ref().map(convert_tbl).transpose()?)?;
    d.set_item("sme", doc.sme.as_ref().map(convert_tbl).transpose()?)?;
    d.set_item("comments", &doc.comments)?;
    let findings: PyResult<Vec<Bound<'py, PyDict>>> =
        doc.findings.iter().map(|r| finding(py, r)).collect();
    d.set_item("findings", findings?)?;
    Ok(d)
}

enum OwnedColumn {
    Text(Vec<Option<String>>),
    Float64(Vec<Option<f64>>),
    Int64(Vec<Option<i64>>),
    DenseFloat64(Vec<f64>),
    DenseInt32(Vec<i32>),
}

impl OwnedColumn {
    fn as_column_values(&self) -> ColumnValues<'_> {
        match self {
            Self::Text(_) => ColumnValues::Text(&[]),
            Self::Float64(v) => ColumnValues::Float64(v),
            Self::Int64(v) => ColumnValues::Int64(v),
            Self::DenseFloat64(v) => ColumnValues::DenseFloat64(v),
            Self::DenseInt32(v) => ColumnValues::DenseInt32 {
                values: v,
                na_sentinel: None,
            },
        }
    }

    fn into_text_vec(self) -> PyResult<Vec<Option<String>>> {
        let text = |x: f64| {
            let mut buf = String::new();
            fmt_f64_decimal(x, &mut buf).map_err(|e| error(&e))?;
            Ok(buf)
        };
        match self {
            Self::Text(v) => Ok(v),
            Self::Float64(v) => v.into_iter().map(|o| o.map(text).transpose()).collect(),
            Self::Int64(v) => Ok(v.into_iter().map(|o| o.map(|x| x.to_string())).collect()),
            Self::DenseFloat64(v) => v.into_iter().map(|x| text(x).map(Some)).collect(),
            Self::DenseInt32(v) => Ok(v.into_iter().map(|x| Some(x.to_string())).collect()),
        }
    }
}

fn try_extract_buffer_column(val: &Bound<'_, PyAny>) -> PyResult<Option<OwnedColumn>> {
    // Fast path for 1D contiguous native-endian numpy.ndarray or array.array (zero unsafe, abi3-py39).
    let dtype_kind: Option<&str> = if let Ok(dtype) = val.getattr("dtype") {
        let ndim: usize = val.getattr("ndim").and_then(|n| n.extract()).unwrap_or(0);
        let c_contig: bool = val
            .getattr("flags")
            .and_then(|f| f.getattr("c_contiguous"))
            .and_then(|b| b.extract())
            .unwrap_or(false);
        if ndim == 1 && c_contig {
            let s: String = dtype.getattr("str")?.extract()?;
            if matches!(s.as_str(), "<f8" | "=f8" | "|f8") && cfg!(target_endian = "little") {
                Some("f8")
            } else if matches!(s.as_str(), "<i8" | "=i8" | "|i8") && cfg!(target_endian = "little")
            {
                Some("i8")
            } else if matches!(s.as_str(), "<i4" | "=i4" | "|i4") && cfg!(target_endian = "little")
            {
                Some("i4")
            } else {
                None
            }
        } else {
            None
        }
    } else if let Ok(tc) = val.getattr("typecode") {
        let s: String = tc.extract()?;
        match s.as_str() {
            "d" => Some("f8"),
            "q" => Some("i8"),
            "i" => Some("i4"),
            _ => None,
        }
    } else {
        None
    };
    let Some(kind) = dtype_kind else {
        return Ok(None);
    };
    let raw_obj = val.call_method0("tobytes")?;
    let raw_bytes = raw_obj.cast::<PyBytes>()?.as_bytes();
    match kind {
        "f8" => {
            let chunks = raw_bytes.as_chunks::<8>().0;
            let out = chunks.iter().map(|&arr| f64::from_ne_bytes(arr)).collect();
            Ok(Some(OwnedColumn::DenseFloat64(out)))
        }
        "i8" => {
            let chunks = raw_bytes.as_chunks::<8>().0;
            let out = chunks
                .iter()
                .map(|&arr| Some(i64::from_ne_bytes(arr)))
                .collect();
            Ok(Some(OwnedColumn::Int64(out)))
        }
        "i4" => {
            let chunks = raw_bytes.as_chunks::<4>().0;
            let out = chunks.iter().map(|&arr| i32::from_ne_bytes(arr)).collect();
            Ok(Some(OwnedColumn::DenseInt32(out)))
        }
        _ => Ok(None),
    }
}

fn extract_stream_column(val: &Bound<'_, PyAny>) -> PyResult<OwnedColumn> {
    if let Some(buf_col) = try_extract_buffer_column(val)? {
        return Ok(buf_col);
    }
    let list: Bound<'_, PyList> = if let Ok(l) = val.cast::<PyList>() {
        l.clone()
    } else {
        PyList::new(val.py(), val.try_iter()?.collect::<PyResult<Vec<_>>>()?)?
    };
    let n = list.len();
    let mut saw_str_or_other = false;
    let mut saw_float = false;
    let mut saw_int = false;
    for item in list.iter() {
        if item.is_none() {
            continue;
        }
        if item.is_instance_of::<PyString>() || item.is_instance_of::<pyo3::types::PyBool>() {
            saw_str_or_other = true;
            break;
        }
        if item.is_instance_of::<pyo3::types::PyFloat>() {
            saw_float = true;
        } else if item.is_instance_of::<pyo3::types::PyInt>() {
            saw_int = true;
        } else {
            saw_str_or_other = true;
            break;
        }
    }
    if !saw_str_or_other && saw_float {
        let mut out = Vec::with_capacity(n);
        for item in list.iter() {
            if item.is_none() {
                out.push(None);
            } else if item.is_instance_of::<pyo3::types::PyInt>() {
                if item
                    .extract::<i64>()
                    .is_ok_and(|v| v.unsigned_abs() <= (1_u64 << 53))
                {
                    out.push(Some(item.extract::<f64>()?));
                } else {
                    return extract_mixed_text_column(&list);
                }
            } else {
                out.push(Some(item.extract::<f64>()?));
            }
        }
        return Ok(OwnedColumn::Float64(out));
    }
    if !saw_str_or_other && saw_int {
        let mut out = Vec::with_capacity(n);
        for item in list.iter() {
            if item.is_none() {
                out.push(None);
            } else if let Ok(v) = item.extract::<i64>() {
                out.push(Some(v));
            } else {
                return extract_mixed_text_column(&list);
            }
        }
        return Ok(OwnedColumn::Int64(out));
    }
    extract_mixed_text_column(&list)
}

fn format_other_scalar(
    item: &Bound<'_, PyAny>,
    decimal_cls: &Bound<'_, PyAny>,
    real_cls: &Bound<'_, PyAny>,
    rational_cls: &Bound<'_, PyAny>,
    buf: &mut String,
) -> PyResult<String> {
    if item.is_instance(decimal_cls)? {
        if item.call_method0("is_nan")?.is_truthy()? {
            return Ok(String::from("NaN"));
        }
        if item.call_method0("is_infinite")?.is_truthy()? {
            return Err(PyValueError::new_err(
                "an infinite number cannot be written in mzTab-M",
            ));
        }
        return item.call_method1("__format__", ("f",))?.extract::<String>();
    }
    if item.is_instance(real_cls)? && !item.is_instance(rational_cls)? {
        buf.clear();
        fmt_f64_decimal(item.extract::<f64>()?, buf).map_err(|e| error(&e))?;
        return Ok(buf.clone());
    }
    item.str()?.extract::<String>()
}

fn extract_mixed_text_column(list: &Bound<'_, PyList>) -> PyResult<OwnedColumn> {
    let py = list.py();
    let mut out = Vec::with_capacity(list.len());
    let mut buf = String::new();
    let mut numeric_types: Option<(Bound<'_, PyAny>, Bound<'_, PyAny>, Bound<'_, PyAny>)> = None;
    for item in list.iter() {
        if item.is_none() {
            out.push(None);
        } else if let Ok(s) = item.cast::<PyString>() {
            out.push(Some(s.extract::<String>()?));
        } else if item.is_instance_of::<pyo3::types::PyFloat>() {
            buf.clear();
            fmt_f64_decimal(item.extract()?, &mut buf).map_err(|e| error(&e))?;
            out.push(Some(buf.clone()));
        } else if item.is_instance_of::<pyo3::types::PyInt>() {
            out.push(Some(item.str()?.extract::<String>()?));
        } else {
            let (dec_cls, real_cls, rat_cls) = if let Some(cached) = numeric_types.as_ref() {
                cached
            } else {
                let dec = py.import("decimal")?.getattr("Decimal")?;
                let numbers = py.import("numbers")?;
                let real = numbers.getattr("Real")?;
                let rational = numbers.getattr("Rational")?;
                numeric_types.insert((dec, real, rational))
            };
            out.push(Some(format_other_scalar(
                &item, dec_cls, real_cls, rat_cls, &mut buf,
            )?));
        }
    }
    Ok(OwnedColumn::Text(out))
}

type OwnedStreamTable = Vec<(String, OwnedColumn)>;

fn extract_stream_table(obj: Option<&Bound<'_, PyMapping>>) -> PyResult<Option<OwnedStreamTable>> {
    let Some(map) = obj else {
        return Ok(None);
    };
    let items = map.items()?;
    let mut cols = Vec::with_capacity(items.len());
    for pair in items.iter() {
        let (name, v): (String, Bound<'_, PyAny>) = pair.extract()?;
        let col = extract_stream_column(&v)?;
        cols.push((name, col));
    }
    Ok(Some(cols))
}

fn stream_one_table<W: fmt::Write>(
    writer: &mut DocumentStreamWriter<W>,
    table: &OwnedStreamTable,
    kind: u8,
) -> Result<(), Error> {
    let text_refs: Vec<Vec<Option<&str>>> = table
        .iter()
        .map(|(_, c)| match c {
            OwnedColumn::Text(v) => v.iter().map(Option::as_deref).collect(),
            _ => Vec::new(),
        })
        .collect();
    let columns: Vec<(&str, ColumnValues<'_>)> = table
        .iter()
        .zip(&text_refs)
        .map(|((name, col), refs)| {
            let cv = match col {
                OwnedColumn::Text(_) => ColumnValues::Text(refs.as_slice()),
                other => other.as_column_values(),
            };
            (name.as_str(), cv)
        })
        .collect();
    let input = StreamTableInput { columns };
    match kind {
        0 => writer.write_sml(&input),
        1 => writer.write_smf(&input),
        _ => writer.write_sme(&input),
    }
}

type OwnedTable = Vec<(String, Vec<Option<String>>)>;

fn extract_table(obj: Option<&Bound<'_, PyMapping>>) -> PyResult<Option<OwnedTable>> {
    let Some(stream) = extract_stream_table(obj)? else {
        return Ok(None);
    };
    stream
        .into_iter()
        .map(|(name, col)| Ok((name, col.into_text_vec()?)))
        .collect::<PyResult<OwnedTable>>()
        .map(Some)
}

fn as_table_input(owned: Option<&OwnedTable>) -> Option<TableInput<'_>> {
    owned.map(|cols| TableInput {
        columns: cols
            .iter()
            .map(|(name, vals)| (name.as_str(), vals.iter().map(Option::as_deref).collect()))
            .collect(),
    })
}

/// Validates a document and returns its findings, as dicts with `code`,
/// `severity`, `layer`, `line`, `column`, `cell`, `location`, `summary`,
/// `detail` and `spec`.
///
/// `vocabularies` are OBO texts (such as the contents of `psi-ms.obo`) or a
/// reusable [`Vocabularies`] object for the semantic layer; `layer` is the last
/// layer to run (`"syntax"`, `"structure"` or `"semantic"`); `severities` maps
/// codes to `"error"`, `"warning"`, `"info"` or `"off"`.
#[pyfunction]
#[pyo3(signature = (text, *, vocabularies = None, layer = "semantic", severities = None, format = None))]
fn validate<'py>(
    py: Python<'py>,
    text: &Bound<'py, PyAny>,
    vocabularies: Option<&Bound<'py, PyAny>>,
    layer: &str,
    severities: Option<&Bound<'py, PyMapping>>,
    format: Option<&str>,
) -> PyResult<Vec<Bound<'py, PyDict>>> {
    let bytes = bytes(text)?;
    let format = self::format(format, "", &bytes)?;
    let settings = parse_settings(layer, severities)?;
    let records = match vocabularies {
        Some(v) => {
            if let Ok(pre) = v.extract::<PyRef<'_, Vocabularies>>() {
                let vocab = std::sync::Arc::clone(&pre.inner);
                py.detach(|| mztab_m_api::check_with(&bytes, format, &vocab, &settings))
            } else {
                let obos = obo_texts(Some(v))?;
                let obo: Vec<&str> = obos.iter().map(String::as_str).collect();
                py.detach(|| mztab_m_api::check(&bytes, format, &obo, &settings))
            }
        }
        None => py.detach(|| mztab_m_api::check(&bytes, format, &[], &settings)),
    };
    records.iter().map(|r| finding(py, r)).collect()
}

/// Pre-parsed OBO 1.4 vocabularies reusable across multiple `validate` calls.
#[pyclass(frozen)]
struct Vocabularies {
    inner: std::sync::Arc<mztab_m_api::Vocabularies>,
}

#[pymethods]
impl Vocabularies {
    #[new]
    fn new(py: Python<'_>, vocabularies: &Bound<'_, PyAny>) -> PyResult<Self> {
        let obos = obo_texts(Some(vocabularies))?;
        let inner = py.detach(|| {
            let refs: Vec<&str> = obos.iter().map(String::as_str).collect();
            std::sync::Arc::new(mztab_m_api::Vocabularies::parse(&refs))
        });
        Ok(Self { inner })
    }

    fn __len__(&self) -> usize {
        self.inner.len()
    }

    #[getter]
    fn term_count(&self) -> usize {
        self.inner.term_count()
    }

    #[pyo3(signature = (text, *, layer = "semantic", severities = None, format = None))]
    fn validate<'py>(
        &self,
        py: Python<'py>,
        text: &Bound<'py, PyAny>,
        layer: &str,
        severities: Option<&Bound<'py, PyMapping>>,
        format: Option<&str>,
    ) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let bytes = bytes(text)?;
        let format = self::format(format, "", &bytes)?;
        let settings = parse_settings(layer, severities)?;
        let vocab = std::sync::Arc::clone(&self.inner);
        let records = py.detach(|| mztab_m_api::check_with(&bytes, format, &vocab, &settings));
        records.iter().map(|r| finding(py, r)).collect()
    }
}

/// Parses an mzTab-M document into structured columnar tables (or row dicts when
/// `orient="rows"`), metadata, comments, and findings. With `validate=False` the
/// findings are left empty; the data is the same.
#[pyfunction]
#[pyo3(signature = (text, *, format = None, validate = true, orient = "columns"))]
fn parse<'py>(
    py: Python<'py>,
    text: &Bound<'py, PyAny>,
    format: Option<&str>,
    validate: bool,
    orient: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let as_rows = check_orient(orient)?;
    let bytes = bytes(text)?;
    let format = self::format(format, "", &bytes)?;
    let doc = py.detach(|| mztab_m_api::parse_document_with_options(&bytes, format, validate));
    doc_to_dict(py, &doc, as_rows)
}

/// Reads and parses an mzTab-M file from disk into structured tables.
#[pyfunction]
#[pyo3(signature = (path, *, format = None, validate = true, orient = "columns"))]
fn read_file<'py>(
    py: Python<'py>,
    path: &str,
    format: Option<&str>,
    validate: bool,
    orient: &str,
) -> PyResult<Bound<'py, PyDict>> {
    let as_rows = check_orient(orient)?;
    let doc: DocumentData = py.detach(|| -> PyResult<DocumentData> {
        let bytes = std::fs::read(path).map_err(|e| PyOSError::new_err(e.to_string()))?;
        let fmt = Format::resolve(format, path, &bytes).map_err(|e| error(&e))?;
        Ok(mztab_m_api::parse_document_with_options(
            &bytes, fmt, validate,
        ))
    })?;
    doc_to_dict(py, &doc, as_rows)
}

/// Writes a structured mzTab-M document to a TSV or JSON string.
#[pyfunction]
#[pyo3(signature = (metadata, *, sml = None, smf = None, sme = None, comments = None, trailing_comments = None, format = "tsv", base = None))]
#[expect(
    clippy::too_many_arguments,
    reason = "Python keyword API mirrors DocumentInput"
)]
fn write(
    py: Python<'_>,
    metadata: &Bound<'_, PyAny>,
    sml: Option<&Bound<'_, PyMapping>>,
    smf: Option<&Bound<'_, PyMapping>>,
    sme: Option<&Bound<'_, PyMapping>>,
    comments: Option<Vec<String>>,
    trailing_comments: Option<Vec<String>>,
    format: &str,
    base: Option<&Bound<'_, PyAny>>,
) -> PyResult<String> {
    let metadata: Vec<(String, String)> = metadata.extract()?;
    let fmt = format.parse::<Format>().map_err(|e| error(&e))?;
    let comments_vec = comments.unwrap_or_default();
    let trailing_vec = trailing_comments.unwrap_or_default();
    if fmt == Format::Tsv && base.is_none() {
        let mut writer = DocumentStreamWriter::new(String::new());
        {
            let meta_refs: Vec<(&str, &str)> = metadata
                .iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            let comment_refs: Vec<&str> = comments_vec.iter().map(String::as_str).collect();
            writer
                .write_metadata(&meta_refs, &comment_refs)
                .map_err(|e| error(&e))?;
        }
        for (tbl_opt, kind) in [(sml, 0_u8), (smf, 1_u8), (sme, 2_u8)] {
            if let Some(owned) = extract_stream_table(tbl_opt)? {
                py.detach(|| stream_one_table(&mut writer, &owned, kind))
                    .map_err(|e| error(&e))?;
            }
        }
        let trailing_refs: Vec<&str> = trailing_vec.iter().map(String::as_str).collect();
        return writer.finish(&trailing_refs).map_err(|e| error(&e));
    }
    let summary_tbl = extract_table(sml)?;
    let feature_tbl = extract_table(smf)?;
    let evidence_tbl = extract_table(sme)?;
    let base_bytes = base.map(bytes).transpose()?;
    py.detach(|| {
        let meta_refs: Vec<(&str, &str)> = metadata
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let comment_refs: Vec<&str> = comments_vec.iter().map(String::as_str).collect();
        let trailing_refs: Vec<&str> = trailing_vec.iter().map(String::as_str).collect();
        let input = DocumentInput {
            metadata: &meta_refs,
            sml: as_table_input(summary_tbl.as_ref()),
            smf: as_table_input(feature_tbl.as_ref()),
            sme: as_table_input(evidence_tbl.as_ref()),
            comments: &comment_refs,
            trailing_comments: &trailing_refs,
        };
        mztab_m_api::write_document(&input, fmt, base_bytes.as_deref())
    })
    .map_err(|e| error(&e))
}

/// Streams a structured mzTab-M document directly to a file path on disk.
#[pyfunction]
#[pyo3(signature = (path, metadata, *, sml = None, smf = None, sme = None, comments = None, trailing_comments = None, format = "tsv", base = None))]
#[expect(
    clippy::too_many_arguments,
    reason = "Python keyword API mirrors DocumentInput"
)]
fn write_file(
    py: Python<'_>,
    path: &str,
    metadata: &Bound<'_, PyAny>,
    sml: Option<&Bound<'_, PyMapping>>,
    smf: Option<&Bound<'_, PyMapping>>,
    sme: Option<&Bound<'_, PyMapping>>,
    comments: Option<Vec<String>>,
    trailing_comments: Option<Vec<String>>,
    format: &str,
    base: Option<&Bound<'_, PyAny>>,
) -> PyResult<()> {
    let metadata: Vec<(String, String)> = metadata.extract()?;
    let fmt = format.parse::<Format>().map_err(|e| error(&e))?;
    let comments_vec = comments.unwrap_or_default();
    let trailing_vec = trailing_comments.unwrap_or_default();
    if fmt == Format::Tsv && base.is_none() {
        let file = std::fs::File::create(path).map_err(|e| PyOSError::new_err(e.to_string()))?;
        let mut sink = IoFmtWriter {
            inner: BufWriter::with_capacity(256 * 1024, file),
            io_err: None,
        };
        let stream_res: PyResult<()> = (|| {
            let mut writer = DocumentStreamWriter::new(&mut sink);
            {
                let meta_refs: Vec<(&str, &str)> = metadata
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                let comment_refs: Vec<&str> = comments_vec.iter().map(String::as_str).collect();
                writer
                    .write_metadata(&meta_refs, &comment_refs)
                    .map_err(|e| error(&e))?;
            }
            for (tbl_opt, kind) in [(sml, 0_u8), (smf, 1_u8), (sme, 2_u8)] {
                if let Some(owned) = extract_stream_table(tbl_opt)? {
                    py.detach(|| stream_one_table(&mut writer, &owned, kind))
                        .map_err(|e| error(&e))?;
                }
            }
            let trailing_refs: Vec<&str> = trailing_vec.iter().map(String::as_str).collect();
            writer.finish(&trailing_refs).map_err(|e| error(&e))?;
            Ok(())
        })();
        if let Err(e) = stream_res {
            if let Some(io_e) = sink.io_err.take() {
                return Err(PyOSError::new_err(io_e.to_string()));
            }
            return Err(e);
        }
        return sink
            .inner
            .flush()
            .map_err(|e| PyOSError::new_err(e.to_string()));
    }
    let summary_tbl = extract_table(sml)?;
    let feature_tbl = extract_table(smf)?;
    let evidence_tbl = extract_table(sme)?;
    let base_bytes = base.map(bytes).transpose()?;
    py.detach(|| -> PyResult<()> {
        let meta_refs: Vec<(&str, &str)> = metadata
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let comment_refs: Vec<&str> = comments_vec.iter().map(String::as_str).collect();
        let trailing_refs: Vec<&str> = trailing_vec.iter().map(String::as_str).collect();
        let input = DocumentInput {
            metadata: &meta_refs,
            sml: as_table_input(summary_tbl.as_ref()),
            smf: as_table_input(feature_tbl.as_ref()),
            sme: as_table_input(evidence_tbl.as_ref()),
            comments: &comment_refs,
            trailing_comments: &trailing_refs,
        };
        let file = std::fs::File::create(path).map_err(|e| PyOSError::new_err(e.to_string()))?;
        let mut writer = IoFmtWriter {
            inner: BufWriter::with_capacity(256 * 1024, file),
            io_err: None,
        };
        if let Err(e) =
            mztab_m_api::write_document_to(&input, fmt, base_bytes.as_deref(), &mut writer)
        {
            if let Some(io_e) = writer.io_err.take() {
                return Err(PyOSError::new_err(io_e.to_string()));
            }
            return Err(error(&e));
        }
        writer
            .inner
            .flush()
            .map_err(|e| PyOSError::new_err(e.to_string()))
    })
}

/// Parses an mzTab-M `[cv, acc, name, value]` parameter into a dict.
#[pyfunction]
fn parse_param<'py>(py: Python<'py>, text: &str) -> PyResult<Bound<'py, PyDict>> {
    let parts = mztab_m_api::parse_param(text).map_err(|e| error(&e))?;
    let d = PyDict::new(py);
    d.set_item("cv_label", parts.cv_label)?;
    d.set_item("accession", parts.accession)?;
    d.set_item("name", parts.name)?;
    d.set_item("value", parts.value)?;
    Ok(d)
}

/// Formats a CV or user parameter into canonical mzTab-M syntax.
#[pyfunction]
#[pyo3(signature = (name, *, cv_label = None, accession = None, value = None))]
fn format_param(
    name: &str,
    cv_label: Option<&str>,
    accession: Option<&str>,
    value: Option<&str>,
) -> PyResult<String> {
    mztab_m_api::format_param(cv_label, accession, name, value).map_err(|e| error(&e))
}

/// Converts a document to `"tsv"` or `"json"`. With `lossy`, what the
/// specification does not define is dropped instead of refused.
#[pyfunction]
#[pyo3(signature = (text, to, *, lossy = false, format = None))]
fn convert(
    py: Python<'_>,
    text: &Bound<'_, PyAny>,
    to: &str,
    lossy: bool,
    format: Option<&str>,
) -> PyResult<String> {
    let bytes = bytes(text)?;
    let from = self::format(format, "", &bytes)?;
    let to = to.parse::<Format>().map_err(|e| error(&e))?;
    py.detach(|| mztab_m_api::convert(&bytes, from, to, lossy))
        .map_err(|e| error(&e))
}

/// The canonical form of a document, in its own format.
#[pyfunction]
#[pyo3(signature = (text, *, format = None))]
fn canonical(py: Python<'_>, text: &Bound<'_, PyAny>, format: Option<&str>) -> PyResult<String> {
    let bytes = bytes(text)?;
    let format = self::format(format, "", &bytes)?;
    py.detach(|| mztab_m_api::canonical(&bytes, format))
        .map_err(|e| error(&e))
}

/// A summary of a document: version, profile, element counts, rows per
/// table and the reader's finding counts.
#[pyfunction]
#[pyo3(signature = (text, *, format = None))]
fn inspect<'py>(
    py: Python<'py>,
    text: &Bound<'py, PyAny>,
    format: Option<&str>,
) -> PyResult<Bound<'py, PyDict>> {
    let bytes = bytes(text)?;
    let format = self::format(format, "", &bytes)?;
    let facts = py.detach(|| mztab_m_api::inspect(&bytes, format));
    let d = PyDict::new(py);
    for (key, fact) in facts {
        match fact {
            Fact::Text(text) => d.set_item(key, text)?,
            Fact::Count(n) => d.set_item(key, n)?,
            Fact::Rows(n) => d.set_item(key, n)?,
        }
    }
    Ok(d)
}

/// The finding codes: dicts with `code`, `layer`, `requirement`,
/// `summary` and `spec`.
#[pyfunction]
fn codes(py: Python<'_>) -> PyResult<Vec<Bound<'_, PyDict>>> {
    mztab_m_api::codes()
        .into_iter()
        .map(|c| {
            let d = PyDict::new(py);
            d.set_item("code", c.code)?;
            d.set_item("layer", c.layer)?;
            d.set_item("requirement", c.requirement)?;
            d.set_item("summary", c.summary)?;
            d.set_item("spec", c.spec)?;
            Ok(d)
        })
        .collect()
}

/// Checks that an OBO text parses into terms (returns how many).
#[pyfunction]
fn vocabulary_size(py: Python<'_>, text: &str) -> usize {
    py.detach(|| mztab_m_api::vocabulary_size(text))
}

/// The `mztab_m._native` extension module.
#[pymodule]
#[pyo3(name = "_native")]
fn native(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<Vocabularies>()?;
    m.add_function(wrap_pyfunction!(validate, m)?)?;
    m.add_function(wrap_pyfunction!(parse, m)?)?;
    m.add_function(wrap_pyfunction!(read_file, m)?)?;
    m.add_function(wrap_pyfunction!(write, m)?)?;
    m.add_function(wrap_pyfunction!(write_file, m)?)?;
    m.add_function(wrap_pyfunction!(parse_param, m)?)?;
    m.add_function(wrap_pyfunction!(format_param, m)?)?;
    m.add_function(wrap_pyfunction!(convert, m)?)?;
    m.add_function(wrap_pyfunction!(canonical, m)?)?;
    m.add_function(wrap_pyfunction!(inspect, m)?)?;
    m.add_function(wrap_pyfunction!(codes, m)?)?;
    m.add_function(wrap_pyfunction!(vocabulary_size, m)?)?;
    m.add("SPEC_COMMIT", SPEC_COMMIT)?;
    m.add("SPEC_VERSION", SPEC_VERSION)?;
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    Ok(())
}
