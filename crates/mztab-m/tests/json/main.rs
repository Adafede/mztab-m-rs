//! JSON (feature `json`): JSCH reading and writing, located findings, and
//! TSV ↔ JSON agreement on the corpus.

#![cfg(feature = "json")]
#![expect(clippy::expect_used, reason = "test helpers")]

#[cfg(not(target_arch = "wasm32"))]
extern crate alloc;

#[cfg(not(target_arch = "wasm32"))]
#[path = "../support/corpus.rs"]
mod corpus_files;

mod read_meta;
mod read_tables;
mod roundtrip;
mod write;

use mztab_m::{Code, Location, MzTab, Path, json};

const BASE: &str = include_str!("../golden/full.canonical.mztab");
const BASE_JSON: &str = include_str!("../golden/full.json");
const PROGENESIS: &str = include_str!(
    "../../../../third_party/mzTab-M/examples/2.0/progenesis_2.4.6505.48857_MTBLS263.json"
);
const METABOSCAPE_HEAD: &str =
    r#"{"comment": null, "metadata": null, "small_molecule_summary": []}"#;

fn codes(findings: &mztab_m::Findings) -> Vec<Code> {
    findings.iter().map(|f| f.code).collect()
}

fn pointer(text: &str) -> Location {
    let mut path = Path::new();
    for segment in text.split('/').skip(1) {
        path = match segment.parse::<u32>() {
            Ok(n) => path.index(n),
            Err(_) => path.key(segment.to_owned()),
        };
    }
    Location::Json(path)
}

fn names(model: &MzTab<'_>, prefix: &str) -> Vec<String> {
    let text = mztab_m::to_string(model).expect("writable");
    text.lines()
        .find(|l| l.starts_with(prefix))
        .map_or_else(Vec::new, |l| {
            l.split('\t').skip(1).map(str::to_owned).collect()
        })
}

struct FailAfter(usize);

impl core::fmt::Write for FailAfter {
    fn write_str(&mut self, _: &str) -> core::fmt::Result {
        if self.0 == 0 {
            return Err(core::fmt::Error);
        }
        self.0 -= 1;
        Ok(())
    }
}

fn assert_model_unwritable(m: &MzTab<'_>) {
    assert!(
        matches!(
            json::to_string(m),
            Err(mztab_m::WriteError::Unwritable { .. })
        ),
        "expected model to be rejected as Unwritable"
    );
}

fn assert_unwritable_eq(m: &MzTab<'_>, expected_line: u32, expected_reason: &'static str) {
    assert_eq!(
        json::to_string(m),
        Err(mztab_m::WriteError::Unwritable {
            line: expected_line,
            reason: expected_reason,
        }),
        "expected exact Unwritable error"
    );
}
