//! The native part of the `mztab_m` Python package: thin wrappers over
//! `mztab-m-api`. Everything is plain data on the Python side: findings are
//! dicts, documents are strings.

use mztab_m_api::{Error, Fact, Format, Record, SPEC_COMMIT, SPEC_VERSION, Settings};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyByteArray, PyBytes, PyDict, PyMapping, PyString};

/// A Python `ValueError` for a bad argument or an unwritable document.
fn error(e: &Error) -> PyErr {
    PyValueError::new_err(e.to_string())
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
fn format(given: Option<&str>, bytes: &[u8]) -> PyResult<Format> {
    Format::resolve(given, "", bytes).map_err(|e| error(&e))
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
    let format = self::format(format, &bytes)?;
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
        let format = self::format(format, &bytes)?;
        let settings = parse_settings(layer, severities)?;
        let vocab = std::sync::Arc::clone(&self.inner);
        let records = py.detach(|| mztab_m_api::check_with(&bytes, format, &vocab, &settings));
        records.iter().map(|r| finding(py, r)).collect()
    }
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
    let from = self::format(format, &bytes)?;
    let to = to.parse::<Format>().map_err(|e| error(&e))?;
    py.detach(|| mztab_m_api::convert(&bytes, from, to, lossy))
        .map_err(|e| error(&e))
}

/// The canonical form of a document, in its own format.
#[pyfunction]
#[pyo3(signature = (text, *, format = None))]
fn canonical(py: Python<'_>, text: &Bound<'_, PyAny>, format: Option<&str>) -> PyResult<String> {
    let bytes = bytes(text)?;
    let format = self::format(format, &bytes)?;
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
    let format = self::format(format, &bytes)?;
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
