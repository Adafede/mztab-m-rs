//! The demo's functions, natively and on wasm32.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m_wasm::{convert, validate};

const BASE: &str = include_str!("../../mztab-m/tests/golden/full.canonical.mztab");
const BASE_JSON: &str = include_str!("../../mztab-m/tests/golden/full.json");

#[test]
fn validates_tsv_and_json() {
    assert_eq!(
        validate(BASE.as_bytes(), Vec::new(), None),
        "[]",
        "the base document is valid"
    );
    assert_eq!(
        validate(BASE_JSON.as_bytes(), Vec::new(), None),
        "[]",
        "and so is its JSON"
    );
    assert!(
        validate(b"not-json", Vec::new(), Some("bad.json".to_owned())).contains("MZT-S014"),
        "filename `.json` sniffs JSON even when invalid"
    );
    assert!(
        validate(b"\xff\n", Vec::new(), None).contains("MZT-S008"),
        "raw invalid UTF-8 bytes emit MZT-S008"
    );
    let bad = BASE.replace("\t2.1.0-M\n", "\t2.1\n");
    let findings = validate(bad.as_bytes(), Vec::new(), None);
    assert!(
        findings.starts_with("[{\"code\":\"MZT-S006\""),
        "{findings}"
    );
    assert!(!findings.contains("MZT-T028"), "reported once");
    let obo = "[Term]\nid: MS:1\nname: x\n";
    assert!(
        validate(BASE.as_bytes(), vec![obo.to_owned()], None).contains("MZT-X004"),
        "MS terms unknown to this vocabulary"
    );
}

#[test]
fn validates_multiple_vocabularies_separately() {
    let ms = "ontology: ms\n\n[Term]\nid: MS:1\nname: x\n";
    let uo = "ontology: uo\n\n[Term]\nid: UO:1\nname: y\n";
    let doc = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tcustom[1]\t[UO, UO:999, bad, ]\n";
    let findings = validate(doc, vec![ms.to_owned(), uo.to_owned()], None);
    assert!(
        findings.contains("MZT-X004") && findings.contains("UO:999"),
        "second vocabulary must keep its own ontology header: {findings}"
    );
}

#[test]
fn converts_both_ways() {
    assert_eq!(
        convert(BASE.as_bytes(), "json", None, false).as_deref(),
        Ok(BASE_JSON.trim_end()),
        "to JSON"
    );
    assert_eq!(
        convert(BASE_JSON.as_bytes(), "tsv", None, false).as_deref(),
        Ok(BASE),
        "to TSV"
    );
    let unknown = BASE.replace("MTD\ttitle\t", "MTD\tx[0]\ty\nMTD\ttitle\t");
    assert!(
        convert(unknown.as_bytes(), "json", None, false).is_err_and(|e| e.contains("no JSON form")),
        "unwritable without lossy"
    );
    assert_eq!(
        convert(unknown.as_bytes(), "json", None, true).as_deref(),
        Ok(BASE_JSON.trim_end()),
        "lossy conversion drops unknown keys"
    );
    assert!(
        convert(BASE.as_bytes(), "xml", None, false).is_err_and(|e| e.contains("unknown format")),
        "unknown target format"
    );
}

#[test]
fn validates_zero_charge_and_bare_spectra_ref() {
    let zero_charge = BASE.replace(
        "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t1\t",
        "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t0\t",
    );
    assert!(
        validate(zero_charge.as_bytes(), Vec::new(), None).contains("MZT-T040"),
        "zero charge triggers MZT-T040"
    );

    let signed_and_bare = BASE
        .replace(
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t1\t",
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t-1\t",
        )
        .replace(
            "ms_run[1]:controllerType=0 controllerNumber=1 scan=200",
            "ms_run[1]",
        );
    assert_eq!(validate(signed_and_bare.as_bytes(), Vec::new(), None), "[]");
    let json = convert(signed_and_bare.as_bytes(), "json", None, false).expect("to json");
    assert_eq!(
        convert(json.as_bytes(), "tsv", Some("study.json".to_owned()), false).as_deref(),
        Ok(signed_and_bare.as_str()),
        "bare spectra_ref and signed charge round-trip"
    );
}

#[test]
fn reusable_vocabularies_validate() {
    let vocab = mztab_m_wasm::Vocabularies::new(vec![
        "ontology: ms\n\n[Term]\nid: MS:1\nname: x\nsynonym: \"alt\" EXACT []\n".to_owned(),
    ]);
    assert_eq!(vocab.len(), 1);
    assert!(!vocab.is_empty());
    assert_eq!(vocab.term_count(), 1);
    let two = mztab_m_wasm::Vocabularies::new(vec![
        "ontology: ms\n\n[Term]\nid: MS:1\nname: x\n\n[Term]\nid: MS:2\nname: y\n".to_owned(),
        "ontology: uo\n\n[Term]\nid: UO:1\nname: z\n".to_owned(),
    ]);
    assert_eq!((two.len(), two.term_count()), (2, 3));
    let none = mztab_m_wasm::Vocabularies::new(Vec::new());
    assert!(none.is_empty());
    assert_eq!((none.len(), none.term_count()), (0, 0));
    let ok = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tcustom[1]\t[MS, MS:1, alt, ]\n";
    let bad = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tcustom[1]\t[MS, MS:999, nope, ]\n";
    assert!(!vocab.validate(ok, None).contains("MZT-X005"));
    assert!(vocab.validate(bad, None).contains("MZT-X004"));
}
