//! Optional `opt_{identifier}_{name}` column header types and grammar.

use alloc::borrow::Cow;
use alloc::string::String;
use core::fmt;

use crate::id::{AssayId, MsRunId, StudyVariableId};

/// What an `opt_` column refers to: `opt_{identifier}_…`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OptTarget {
    /// `global`: the value relates to all replicates.
    Global,
    /// `assay[n]`.
    Assay(AssayId),
    /// `study_variable[n]`.
    StudyVariable(StudyVariableId),
    /// `ms_run[n]`.
    MsRun(MsRunId),
}

impl fmt::Display for OptTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Global => f.write_str("global"),
            Self::Assay(id) => id.fmt(f),
            Self::StudyVariable(id) => id.fmt(f),
            Self::MsRun(id) => id.fmt(f),
        }
    }
}

/// Why a string cannot be an [`OptName`].
///
/// The specification restricts `opt_` column suffixes to ASCII letters, digits,
/// `_`, `-`, `[`, `]`, and `:`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptNameError {
    /// The suffix is empty (`opt_global_` with nothing after `_`).
    Empty,
    /// The suffix contains a character outside `[A-Za-z0-9_\-\[\]:]`.
    InvalidChar {
        /// Byte offset of the first offending byte.
        offset: usize,
    },
}

impl fmt::Display for OptNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("opt column name is empty"),
            Self::InvalidChar { offset } => {
                write!(f, "invalid character in opt column name at byte {offset}")
            }
        }
    }
}

impl core::error::Error for OptNameError {}

/// Validated suffix of an [`OptColumn`] after `opt_{target}_`.
///
/// Non-empty, containing only ASCII characters `[A-Za-z0-9_\-\[\]:]`. Unlike
/// [`crate::Text`], literal `"null"` is valid (e.g. `opt_global_null`, SPEC
/// `adding-optional-columns`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OptName<'a>(Cow<'a, str>);

fn check_opt_name(text: &str) -> Result<(), OptNameError> {
    if text.is_empty() {
        return Err(OptNameError::Empty);
    }
    if let Some(offset) = text
        .bytes()
        .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'[' | b']' | b':')))
    {
        return Err(OptNameError::InvalidChar { offset });
    }
    Ok(())
}

impl<'a> OptName<'a> {
    /// Validates a borrowed `opt_` column name suffix.
    ///
    /// # Errors
    ///
    /// Returns [`OptNameError`] if `text` is empty or contains a character
    /// outside `[A-Za-z0-9_\-\[\]:]`.
    pub fn new(text: &'a str) -> Result<Self, OptNameError> {
        check_opt_name(text)?;
        Ok(Self(Cow::Borrowed(text)))
    }

    /// Validates an owned `opt_` column name suffix.
    ///
    /// # Errors
    ///
    /// As [`OptName::new`].
    pub fn owned(text: String) -> Result<OptName<'static>, OptNameError> {
        check_opt_name(&text)?;
        Ok(OptName(Cow::Owned(text)))
    }

    /// The column name suffix.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn into_cow(self) -> Cow<'a, str> {
        self.0
    }

    pub(crate) const fn from_cow_unchecked(text: Cow<'a, str>) -> Self {
        Self(text)
    }
}

impl fmt::Display for OptName<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An `opt_{identifier}_{name}` column.
///
/// `name` is everything after the identifier's trailing `_`. For a
/// CV-typed column it reads `cv_{accession}_{parameter_name}`; splitting it
/// is left to the validator, because accessions may themselves contain `_`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OptColumn<'a> {
    /// What the column refers to.
    pub target: OptTarget,
    /// The rest of the column name.
    pub name: OptName<'a>,
}

impl fmt::Display for OptColumn<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "opt_{}_{}", self.target, self.name)
    }
}
