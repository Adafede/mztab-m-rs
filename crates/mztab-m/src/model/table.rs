//! Generic [`Table`], [`Header`], [`Column`] definitions, and row IDs.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::id::{AssayId, IdConfidenceMeasureId, MsRunId, StudyVariableId};
use crate::value::text::Raw;

/// A table: its header and its rows.
///
/// `S` is the table's stable-column enum and `R` its row type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table<'a, S, R> {
    /// The header line, in source order.
    pub header: Header<'a, S>,
    /// The rows, in source order.
    pub rows: Vec<R>,
}

impl<S, R> Default for Table<'_, S, R> {
    /// A table with no columns and no rows.
    fn default() -> Self {
        Self {
            header: Header {
                columns: Vec::new(),
            },
            rows: Vec::new(),
        }
    }
}

/// A table header: the ordered list of columns after the line prefix.
///
/// Source order is kept (DECISIONS D-010). A row stores its stable columns
/// by name, and every other column in the vector of its kind, in the order
/// those columns appear here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header<'a, S> {
    /// The columns, in source order.
    pub columns: Vec<Column<'a, S>>,
}

/// One column of a header.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Column<'a, S> {
    /// A column defined by the field reference, such as `SML_ID`.
    Stable(S),
    /// An `abundance_*` column.
    Abundance(AbundanceColumn),
    /// SME `id_confidence_measure[n]`.
    IdConfidence(IdConfidenceMeasureId),
    /// An `opt_` column.
    Opt(OptColumn<'a>),
    /// A column this crate does not recognise, kept as written.
    Unknown(Raw<'a>),
}

impl<S: fmt::Display> fmt::Display for Column<'_, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Stable(s) => s.fmt(f),
            Self::Abundance(a) => a.fmt(f),
            Self::IdConfidence(i) => i.fmt(f),
            Self::Opt(o) => o.fmt(f),
            Self::Unknown(raw) => f.write_str(raw.as_str()),
        }
    }
}

/// The kind of an `abundance_*` column and the element it refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AbundanceColumn {
    /// `abundance_assay[n]` (SML and SMF).
    Assay(AssayId),
    /// `abundance_study_variable[n]` (SML).
    StudyVariable(StudyVariableId),
    /// `abundance_variation_study_variable[n]` (SML).
    VariationStudyVariable(StudyVariableId),
}

impl fmt::Display for AbundanceColumn {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Assay(id) => write!(f, "abundance_{id}"),
            Self::StudyVariable(id) => write!(f, "abundance_{id}"),
            Self::VariationStudyVariable(id) => write!(f, "abundance_variation_{id}"),
        }
    }
}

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
/// [`Text`], literal `"null"` is valid (e.g. `opt_global_null`, SPEC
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

macro_rules! stable_columns {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $col:literal,)+ }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $($(#[$vdoc])* #[doc = concat!("`", $col, "`.")] $variant,)+
        }

        impl $name {
            /// The stable columns in canonical order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The column label as written in the header. Case-sensitive.
            #[must_use]
            pub const fn label(self) -> &'static str {
                match self { $(Self::$variant => $col,)+ }
            }

            /// The column with this label, if it is a stable column.
            #[must_use]
            pub fn from_label(label: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|c| c.label() == label)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.label())
            }
        }
    };
}

stable_columns! {
    /// The stable columns of the small molecule summary.
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::SmlColumn;
    ///
    /// assert_eq!(SmlColumn::from_label("SMF_ID_REFS"), Some(SmlColumn::SmfIdRefs));
    /// assert_eq!(SmlColumn::ALL.first().map(|c| c.label()), Some("SML_ID"));
    /// assert_eq!(SmlColumn::from_label("sml_id"), None);
    /// ```
    SmlColumn {
        SmlId = "SML_ID",
        SmfIdRefs = "SMF_ID_REFS",
        DatabaseIdentifier = "database_identifier",
        ChemicalFormula = "chemical_formula",
        Smiles = "smiles",
        Inchi = "inchi",
        ChemicalName = "chemical_name",
        Uri = "uri",
        TheoreticalNeutralMass = "theoretical_neutral_mass",
        AdductIons = "adduct_ions",
        Reliability = "reliability",
        BestIdConfidenceMeasure = "best_id_confidence_measure",
        BestIdConfidenceValue = "best_id_confidence_value",
    }
}

stable_columns! {
    /// The stable columns of the small molecule feature table.
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::SmfColumn;
    ///
    /// assert_eq!(SmfColumn::Charge.to_string(), "charge");
    /// ```
    SmfColumn {
        SmfId = "SMF_ID",
        SmeIdRefs = "SME_ID_REFS",
        SmeIdRefAmbiguityCode = "SME_ID_REF_ambiguity_code",
        AdductIon = "adduct_ion",
        Isotopomer = "isotopomer",
        ExpMassToCharge = "exp_mass_to_charge",
        Charge = "charge",
        RetentionTimeInSeconds = "retention_time_in_seconds",
        RetentionTimeInSecondsStart = "retention_time_in_seconds_start",
        RetentionTimeInSecondsEnd = "retention_time_in_seconds_end",
    }
}

stable_columns! {
    /// The stable columns of the small molecule evidence table.
    ///
    /// SME's `id_confidence_measure[n]` columns are not stable columns:
    /// they are [`Column::IdConfidence`].
    ///
    /// # Examples
    ///
    /// ```
    /// use mztab_m::SmeColumn;
    ///
    /// assert_eq!(SmeColumn::ALL.last(), Some(&SmeColumn::Rank));
    /// ```
    SmeColumn {
        SmeId = "SME_ID",
        EvidenceInputId = "evidence_input_id",
        DatabaseIdentifier = "database_identifier",
        ChemicalFormula = "chemical_formula",
        Smiles = "smiles",
        Inchi = "inchi",
        ChemicalName = "chemical_name",
        Uri = "uri",
        DerivatizedForm = "derivatized_form",
        AdductIon = "adduct_ion",
        ExpMassToCharge = "exp_mass_to_charge",
        Charge = "charge",
        TheoreticalMassToCharge = "theoretical_mass_to_charge",
        SpectraRef = "spectra_ref",
        IdentificationMethod = "identification_method",
        MsLevel = "ms_level",
        Rank = "rank",
    }
}

macro_rules! row_ids {
    ($($(#[$doc:meta])* $name:ident;)+) => {$(
        $(#[$doc])*
        ///
        /// The field reference types it as an integer; this crate reads it as
        /// a non-negative 32-bit integer.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }
    )+};
}

row_ids! {
    /// An `SML_ID`.
    SmlId;
    /// An `SMF_ID`, also used in `SMF_ID_REFS`.
    SmfId;
    /// An `SME_ID`, also used in `SME_ID_REFS`.
    SmeId;
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use super::{
        AbundanceColumn, Column, OptColumn, OptName, OptNameError, OptTarget, SmeColumn, SmfColumn,
        SmlColumn, SmlId,
    };
    use crate::id::{AssayId, IdConfidenceMeasureId, MsRunId, StudyVariableId};
    use crate::value::text::Raw;
    use alloc::string::{String, ToString as _};

    #[test]
    fn stable_columns_round_trip_labels() {
        for c in SmlColumn::ALL {
            assert_eq!(SmlColumn::from_label(c.label()), Some(*c), "{c}");
        }
        for c in SmfColumn::ALL {
            assert_eq!(SmfColumn::from_label(&c.to_string()), Some(*c), "{c}");
        }
        for c in SmeColumn::ALL {
            assert_eq!(SmeColumn::from_label(c.label()), Some(*c), "{c}");
        }
        assert_eq!(
            (
                SmlColumn::ALL.len(),
                SmfColumn::ALL.len(),
                SmeColumn::ALL.len()
            ),
            (13, 10, 17),
            "FREF counts"
        );
        assert_eq!(
            SmeColumn::from_label("id_confidence_measure[1]"),
            None,
            "not stable"
        );
    }

    #[test]
    fn column_display() {
        let assay = AssayId::new(1).expect("valid fixture");
        let sv = StudyVariableId::new(2).expect("valid fixture");
        let run = MsRunId::new(3).expect("valid fixture");
        assert_eq!(
            AbundanceColumn::Assay(assay).to_string(),
            "abundance_assay[1]",
            "assay"
        );
        assert_eq!(
            AbundanceColumn::StudyVariable(sv).to_string(),
            "abundance_study_variable[2]",
            "sv"
        );
        assert_eq!(
            AbundanceColumn::VariationStudyVariable(sv).to_string(),
            "abundance_variation_study_variable[2]",
            "variation"
        );
        let name = OptName::new("cv_MS:1002217_decoy_peptide").expect("valid opt name");
        let null_name = OptName::owned(String::from("null")).expect("null is a valid opt name");
        assert_eq!(null_name.to_string(), "null", "opt name display");
        assert_eq!(OptName::new(""), Err(OptNameError::Empty), "empty");
        assert_eq!(
            OptName::owned(String::from("a$b")),
            Err(OptNameError::InvalidChar { offset: 1 }),
            "invalid char"
        );
        assert_eq!(
            OptNameError::Empty.to_string(),
            "opt column name is empty",
            "empty display"
        );
        assert_eq!(
            OptNameError::InvalidChar { offset: 2 }.to_string(),
            "invalid character in opt column name at byte 2",
            "invalid char display"
        );
        let targets = [
            (OptTarget::Global, "opt_global_"),
            (OptTarget::Assay(assay), "opt_assay[1]_"),
            (OptTarget::StudyVariable(sv), "opt_study_variable[2]_"),
            (OptTarget::MsRun(run), "opt_ms_run[3]_"),
        ];
        for (target, prefix) in targets {
            let col = OptColumn {
                target,
                name: name.clone(),
            };
            assert_eq!(
                col.to_string(),
                [prefix, name.as_str()].concat(),
                "{prefix}"
            );
        }
        assert_eq!(SmlId(4).to_string(), "4", "row id");
        let id_conf = IdConfidenceMeasureId::new(4).expect("valid fixture");
        assert_eq!(
            Column::Stable(SmlColumn::SmlId).to_string(),
            "SML_ID",
            "stable column display"
        );
        assert_eq!(
            Column::<SmlColumn>::Abundance(AbundanceColumn::Assay(assay)).to_string(),
            "abundance_assay[1]",
            "abundance column display"
        );
        assert_eq!(
            Column::<SmeColumn>::IdConfidence(id_conf).to_string(),
            "id_confidence_measure[4]",
            "id_confidence column display"
        );
        assert_eq!(
            Column::<SmlColumn>::Opt(OptColumn {
                target: OptTarget::Global,
                name,
            })
            .to_string(),
            "opt_global_cv_MS:1002217_decoy_peptide",
            "opt column display"
        );
        assert_eq!(
            Column::<SmlColumn>::Unknown(Raw::new("custom_col")).to_string(),
            "custom_col",
            "unknown column display"
        );
    }
}
