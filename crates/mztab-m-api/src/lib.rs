#![doc = include_str!("../README.md")]
#![no_std]

extern crate alloc;

mod format;
mod ops;
mod report;
mod settings;

pub use mztab_m::{
    Findings, Layer, MzTab, Parsed, SPEC_COMMIT, SPEC_VERSION, Severity, Stripped, WriteError,
    validate::Config,
};

pub use format::{Error, Format};
pub use ops::{
    canonical, check, convert, inspect, read, read_borrowed, validate, validate_json,
    vocabulary_size, write,
};
pub use report::{CodeRecord, Fact, Record, codes, facts, facts_json, findings_json};
pub use settings::Settings;
