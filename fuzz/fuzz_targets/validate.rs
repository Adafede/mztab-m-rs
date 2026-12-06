//! Structure and semantic validation never panic on arbitrary TSV/JSON inputs.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mztab_m::Location;
use mztab_m::cv::NoTerms;
use mztab_m::validate::{self, Config};
use mztab_m_obo::Ontology;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    let config = Config::default();
    let stripped = text.strip_suffix('\n').unwrap_or(text);
    let lines = if stripped.is_empty() {
        1
    } else {
        stripped.split('\n').count()
    };
    let findings = validate::all(text, &config, &NoTerms);
    for finding in &findings {
        let _ = finding.to_string();
        if let Location::Text { line, column, .. } = finding.location {
            assert!(
                line >= 1 && line as usize <= lines,
                "finding line out of range 1..={lines}: {finding}"
            );
            assert!(column >= 1, "column is 1-based: {finding}");
        }
    }

    let mid = text.floor_char_boundary(text.len() / 2);
    let (obo_src, doc_src) = text.split_at(mid);
    let obo = Ontology::parse(obo_src);
    let _ = validate::all(doc_src, &config, &obo);
    let jp = mztab_m::json::parse(doc_src);
    let _ = validate::structure(&jp.mztab, &config);
    let _ = validate::semantic(&jp.mztab, &config, &obo);
});
