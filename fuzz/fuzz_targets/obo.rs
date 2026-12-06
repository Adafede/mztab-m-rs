//! OBO parsing and strict ancestor queries never panic or loop forever.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mztab_m::cv::TermLookup;
use mztab_m_obo::Ontology;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = core::str::from_utf8(data) else {
        return;
    };
    let onto = Ontology::parse(text);
    let mut ids: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("id:"))
        .map(|rest| rest.split('!').next().unwrap_or(rest).trim())
        .filter(|id| !id.is_empty())
        .take(32)
        .collect();
    if ids.is_empty() {
        ids.extend(text.lines().map(str::trim).filter(|id| !id.is_empty()).take(16));
    }
    for &id in &ids {
        let _ = onto.term(id);
        assert!(!onto.is_descendant(id, id), "irreflexive is_descendant");
    }
    for &a in &ids {
        for &b in &ids {
            if onto.is_descendant(a, b) {
                assert!(
                    !onto.is_descendant(b, a),
                    "antisymmetric is_descendant: {a} vs {b}"
                );
            }
        }
    }
});
