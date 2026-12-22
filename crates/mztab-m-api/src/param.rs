//! Structured parsing and canonical formatting of mzTab-M `[cv, acc, name, val]` parameters.

use alloc::string::{String, ToString as _};

use mztab_m::Param;

use super::Error;

/// The four fields of an mzTab-M parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParamParts {
    /// CV label (e.g. `MS`), or `None` for a user parameter.
    pub cv_label: Option<String>,
    /// CV accession (e.g. `MS:1001477`), or `None` for a user parameter.
    pub accession: Option<String>,
    /// Parameter name.
    pub name: String,
    /// Optional parameter value.
    pub value: Option<String>,
}

/// Parses an mzTab-M parameter string into its four structured fields.
///
/// # Errors
///
/// Returns [`Error::Param`] if `input` is not a valid mzTab-M parameter.
pub fn parse_param(input: &str) -> Result<ParamParts, Error> {
    let param = Param::parse(input).map_err(|e| Error::Param(e.to_string()))?;
    Ok(ParamParts {
        cv_label: param.label().map(|s| s.as_str().to_string()),
        accession: param.accession().map(|a| a.as_str().to_string()),
        name: param.name().as_str().to_string(),
        value: param.value().map(|v| v.as_str().to_string()),
    })
}

/// Formats a CV or user parameter into canonical mzTab-M syntax with spec-compliant quoting.
///
/// # Errors
///
/// Returns [`Error::Param`] if exactly one of `cv_label`/`accession` is
/// supplied, or if any field violates the mzTab-M parameter text grammar.
pub fn format_param(
    cv_label: Option<&str>,
    accession: Option<&str>,
    name: &str,
    value: Option<&str>,
) -> Result<String, Error> {
    let param = match (cv_label, accession) {
        (Some(label), Some(acc)) => {
            Param::cv(label, acc, name, value).map_err(|e| Error::Param(e.to_string()))?
        }
        (None, None) => Param::user(name, value).map_err(|e| Error::Param(e.to_string()))?,
        _ => {
            return Err(Error::Param(String::from(
                "CV parameter requires both cv_label and accession",
            )));
        }
    };
    Ok(param.to_string())
}
