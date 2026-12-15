//! The cross-binding parity cases (`bindings/parity/cases.tsv`), against
//! the facade itself. The Python and R suites read the same file and must
//! report the same results.
//!
//! Native targets only: the cases name files to read at run time.
#![cfg(not(target_arch = "wasm32"))]

extern crate alloc;

use alloc::collections::BTreeSet;
use std::path::Path;

use mztab_m_api::{Error, Format, Settings, check};

const CASES: &str = include_str!("../../../bindings/parity/cases.tsv");

/// Validates one case and returns its `findings`, `errors` and `codes`
/// columns as they appear in the file.
fn run(root: &Path, fields: &[&str]) -> Result<[String; 3], Error> {
    let [_, input, format, layer, severities, ..] = fields else {
        return Err(Error::Setting(fields.join("\t")));
    };
    let bytes = std::fs::read(root.join(input)).unwrap_or_default();
    let format = Format::resolve((!format.is_empty()).then_some(*format), "", &bytes)?;
    let overrides = severities
        .split_whitespace()
        .map(|s| {
            s.split_once('=')
                .ok_or_else(|| Error::Setting(s.to_owned()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let settings = Settings::parse(layer, overrides)?;
    let records = check(&bytes, format, &[], &settings);
    let errors = records.iter().filter(|r| r.severity == "error").count();
    let codes: BTreeSet<&str> = records.iter().map(|r| r.code).collect();
    Ok([
        records.len().to_string(),
        errors.to_string(),
        codes.into_iter().collect::<Vec<_>>().join(" "),
    ])
}

#[test]
fn facade_matches_the_parity_cases() -> Result<(), Error> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut cases = 0;
    for line in CASES.lines().skip(1).filter(|l| !l.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let expected = fields.get(5..8).map(<[&str]>::to_vec);
        let actual = run(&root, &fields)?;
        assert_eq!(
            expected,
            Some(actual.iter().map(String::as_str).collect()),
            "case `{}`",
            fields.first().copied().unwrap_or_default()
        );
        cases += 1;
    }
    assert!(cases >= 8, "the parity file lists its cases");
    Ok(())
}
