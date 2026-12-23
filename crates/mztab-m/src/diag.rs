//! Findings: what the reader and the validators report.
//!
//! A [`Finding`](crate::Finding) pairs a stable [`Code`](crate::Code) with a
//! [`Severity`](crate::Severity), a precise [`Location`](crate::Location) and
//! structured [`Detail`](crate::Detail). Nothing is pre-formatted: the English
//! message is rendered by `Display` only when asked for.
//!
//! ```
//! use mztab_m::{Code, Detail, Finding, Location, Severity};
//!
//! let finding = Finding::new(Code::ParamSyntax, Location::text(12, 5), Detail::None);
//! assert_eq!(finding.severity, Severity::Error);
//! assert_eq!(finding.code.id(), "MZT-S002");
//! assert_eq!(finding.to_string(), "error[MZT-S002] line 12, column 5: invalid parameter");
//! ```
//!
//! A finding takes the severity of its code's requirement level unless a
//! rule set asks less: `MZT-T038` is an error for a 2.1 file and a warning
//! for a 2.0 file.
//!
//! # Codes are stable
//!
//! Codes are grouped by layer prefix (`MZT-S*` syntax, `MZT-T*` structure,
//! `MZT-X*` semantic). Every variant in [`Code::ALL`](crate::Code::ALL) keeps a
//! stable id that is never reused or renumbered; jmzTab-m codes appear only as
//! the [`Code::jmztab`](crate::Code::jmztab) mapping for differential testing
//! against jmzTab-m (DECISIONS J-17).

/// The path of a specification document: [`SpecDoc::path`](crate::SpecDoc::path) and the
/// generated docs of each [`Code`](crate::Code).
macro_rules! spec_path {
    (Format) => {
        "specification_documents/mzTab_format_specification_2_1-M.adoc"
    };
    (FieldReference) => {
        "specification_documents/mzTab_m_2_1_schema.adoc"
    };
}

pub(crate) mod code;
pub(crate) mod finding;
pub(crate) mod location;
pub(crate) mod severity;
