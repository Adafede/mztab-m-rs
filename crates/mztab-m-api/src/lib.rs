#![doc = include_str!("../README.md")]
#![no_std]

extern crate alloc;

mod doc;
mod format;
mod ops;
mod param;
mod report;
mod settings;

pub use mztab_m::{
    Findings, Layer, MzTab, Parsed, SPEC_COMMIT, SPEC_VERSION, Severity, Stripped, WriteError,
    validate::Config,
};

pub use doc::{
    ColumnData, ColumnValues, DocumentData, DocumentInput, DocumentStreamWriter, StreamTableInput,
    TableData, TableInput, fmt_f64_decimal, parse_document, parse_document_with_options,
    write_document, write_document_to,
};
pub use format::{Error, Format};
pub use ops::{
    Vocabularies, canonical, check, check_with, convert, inspect, read, read_borrowed, validate,
    validate_json, validate_json_with, validate_with, vocabulary_size, write,
};
pub use param::{ParamParts, format_param, parse_param};
pub use report::{
    CodeRecord, Fact, Record, batch_findings_json, codes, facts, facts_json, findings_json,
};
pub use settings::Settings;
