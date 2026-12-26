#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{Code, Location, MzTab, Path, SourceLayout, json, parse};

#[cfg(not(target_arch = "wasm32"))]
use super::corpus_files;
use super::{BASE, BASE_JSON, FailAfter, PROGENESIS, pointer};

#[test]
fn the_base_document_round_trips_through_json() {
    let mut model = parse(BASE).mztab;
    model.layout = SourceLayout::default();
    let text = json::to_string(&model).expect("writable");
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var_os("BLESS").is_some() {
        let golden = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/full.json");
        std::fs::write(golden, format!("{text}\n")).expect("write golden");
        return;
    }
    assert_eq!(format!("{text}\n"), BASE_JSON, "golden JSON");
    let back = json::parse(&text);
    assert!(back.findings.is_empty(), "{:?}", back.findings);
    assert_eq!(back.mztab, model, "same model");
}

#[test]
fn a_nested_parameter_round_trips_through_tsv_and_json() {
    let line = "MTD\tms_run[1]-parameters\t[, , gradient, 30 min]";
    let nested = "[MS, MS:1000031, instrument model, [MS, MS:1001911, Q Exactive, ]]";
    let text = BASE.replace(line, &format!("{line}|{nested}"));
    assert_ne!(text, BASE, "the base has the line");
    let read = parse(&text);
    assert!(read.findings.is_empty(), "{:?}", read.findings);
    assert_eq!(
        mztab_m::to_string(&read.mztab).as_deref(),
        Ok(text.as_str())
    );

    let mut model = read.mztab;
    model.layout = SourceLayout::default();
    let json_text = json::to_string(&model).expect("writable");
    assert!(
        json_text.contains(concat!(
            r#"{"cv_label":"MS","cv_accession":"MS:1000031","name":"instrument model","#,
            r#""value":{"cv_label":"MS","cv_accession":"MS:1001911","name":"Q Exactive","value":null}}"#
        )),
        "{json_text}"
    );
    let back = json::parse(&json_text);
    assert!(back.findings.is_empty(), "{:?}", back.findings);
    assert_eq!(back.mztab, model, "same model");

    // Only the three `parameters` fields take a parameter as a value.
    let elsewhere = json_text.replace(r#""name":"operator","value":"A. L.""#, r#""name":"operator","value":{"cv_label":null,"cv_accession":null,"name":"n","value":null}"#);
    assert_ne!(elsewhere, json_text, "the base has the custom parameter");
    let refused = json::parse(&elsewhere);
    assert!(
        refused.findings.iter().any(|f| f.code == Code::JsonShape),
        "{:?}",
        refused.findings
    );
}

#[test]
fn jmztab_output_reads_and_is_a_fixed_point() {
    let first = json::parse(PROGENESIS);
    assert!(first.findings.is_empty(), "{:?}", first.findings);
    let model = first.mztab;
    assert_eq!(
        model.sml.as_ref().map(|t| t.rows.len()),
        Some(17),
        "SML rows"
    );
    let text = json::to_string(&model).expect("writable");
    let again = json::parse(&text);
    assert!(again.findings.is_empty(), "{:?}", again.findings);
    assert_eq!(again.mztab, model, "fixed point");
    let tsv = mztab_m::to_string(&model).expect("writable");
    let mut from_tsv = parse(&tsv).mztab;
    from_tsv.layout = SourceLayout::default();
    assert_eq!(from_tsv, model, "TSV agrees across full model");
}

#[cfg(not(target_arch = "wasm32"))]
mod corpus {
    use alloc::collections::BTreeMap;
    use core::fmt::Write as _;
    use std::path::Path;

    use mztab_m::{SourceLayout, json, parse_bytes};

    use super::corpus_files;

    /// Each table as column → cells, ignoring column order.
    fn by_column(tsv: &str) -> BTreeMap<String, Vec<String>> {
        let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut header: Vec<String> = Vec::new();
        for line in tsv.lines() {
            let cells: Vec<&str> = line.split('\t').collect();
            match cells.first().copied() {
                Some(prefix @ ("SMH" | "SFH" | "SEH")) => {
                    header = cells.iter().map(|c| format!("{prefix}:{c}")).collect();
                    for col in &header {
                        out.entry(col.clone()).or_default();
                    }
                }
                Some("SML" | "SMF" | "SME") => {
                    for (name, cell) in header.iter().zip(&cells) {
                        out.entry(name.clone())
                            .or_default()
                            .push((*cell).to_owned());
                    }
                }
                Some(_) | None => {
                    out.entry(String::from("<meta>"))
                        .or_default()
                        .push(line.to_owned());
                }
            }
        }
        if let Some(meta) = out.get_mut("<meta>") {
            meta.sort();
        }
        out
    }

    #[test]
    fn corpus_round_trips_through_json_as_recorded() {
        let (root, paths) = corpus_files::files();
        let mut report = String::new();
        for path in paths {
            let bytes = std::fs::read(&path).expect("readable");
            let mut model = parse_bytes(&bytes).mztab;
            model.layout = SourceLayout::default();
            let name = path.strip_prefix(&root).expect("under root").display();
            let outcome = match json::to_string(&model) {
                Err(e) => format!("refused: {e}"),
                Ok(text) => {
                    let parsed_back = json::parse(&text);
                    assert!(
                        !parsed_back.findings.iter().any(|f| matches!(
                            f.code,
                            crate::Code::JsonSyntax | crate::Code::JsonText
                        )),
                        "{name}: serialized JSON triggered findings: {:?}",
                        parsed_back.findings
                    );
                    let back = parsed_back.mztab;
                    let tsv = |m| mztab_m::to_string(m).expect("writable");
                    if back == model {
                        "same model".to_owned()
                    } else if back.metadata == model.metadata
                        && by_column(&tsv(&back)) == by_column(&tsv(&model))
                    {
                        "same up to column order".to_owned()
                    } else {
                        "DIFFERENT".to_owned()
                    }
                }
            };
            writeln!(report, "{name}: {outcome}").expect("writing to a String");
        }
        let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/json-corpus.txt");
        if std::env::var_os("BLESS").is_some() {
            std::fs::write(&golden, &report).expect("write golden");
            return;
        }
        let expected = std::fs::read_to_string(&golden).expect("read golden/json-corpus.txt");
        assert!(!report.contains("DIFFERENT"), "a file changed:\n{report}");
        assert!(
            expected == report,
            "outcomes changed; BLESS=1 if intended:\n{report}"
        );
    }
}

#[test]
fn findings_as_json() {
    use mztab_m::{Detail, Finding, Findings};
    let mut findings = Findings::new();
    let at = |l| Finding::new(Code::JsonShape, l, Detail::None);
    findings.push(at(Location::text(1, 2)));
    findings.push(at(Location::text(1, 2).with_cell(3)));
    findings.push(at(pointer("/a/0")));
    findings.push(at(Location::Model(Path::new().key("sml").index(1))));
    findings.push(Finding::new(
        Code::NumberSyntax,
        Location::Document,
        Detail::Expected("x"),
    ));
    let mut out = String::new();
    json::write_findings(&findings, &mut out).expect("written");
    assert!(
        out.starts_with("[{") && out.ends_with("}]") && out.matches("},{").count() == 4,
        "five objects, comma-separated: {out}"
    );
    for part in [
        r#""location":{"line":1,"column":2,"cell":null}"#,
        r#""location":{"line":1,"column":2,"cell":3}"#,
        r#""location":{"pointer":"/a/0"}"#,
        r#""location":{"path":"sml[1]"}"#,
        r#""location":null"#,
        r#""detail":null"#,
        r#""detail":"expected x""#,
        r#""jmztab":[1018,1019,1022,1033]"#,
    ] {
        assert!(out.contains(part), "{part} in {out}");
    }
    for n in 0.. {
        let mut failing = FailAfter(n);
        if json::write_findings(&findings, &mut failing).is_ok() {
            assert!(n > 0);
            break;
        }
    }
}

#[test]
fn comments_travel() {
    let source = format!("COM\tfirst\n{BASE}COM\tlast\n");
    let model = parse(&source).mztab;
    let text = json::to_string(&model).expect("writable");
    assert!(
        text.ends_with(r#""comment":[{"prefix":"COM","msg":"first","line_number":1},{"prefix":"COM","msg":"last","line_number":141}]}"#),
        "{}",
        text.get(text.len().saturating_sub(160)..).unwrap_or_default()
    );
    let back = json::parse(&text);
    assert!(back.findings.is_empty(), "{:?}", back.findings);
    let tsv = mztab_m::to_string(&back.mztab).expect("writable");
    assert_eq!(
        tsv.replace("COM\tfirst\nCOM\tlast\n", ""),
        BASE,
        "the same document, comments after the metadata"
    );
    assert!(tsv.contains("\nCOM\tfirst\nCOM\tlast\n\nSMH"), "{tsv}");
    let shapes =
        json::parse(r#"{"comment": [{"msg": null}, {"msg": 3}, {"msg": "a\nb"}, {"msg": "a\r"}]}"#);
    let codes: Vec<Code> = shapes.findings.iter().map(|f| f.code).collect();
    assert_eq!(
        codes,
        [Code::JsonShape, Code::JsonText, Code::JsonText],
        "bad comments"
    );
    assert_eq!(
        shapes.mztab.layout.lines.len(),
        1,
        "an empty comment is kept"
    );

    let cr_tsv = "COM\ta\rb\nMTD\tmzTab-version\t2.1.0-M\n";
    let cr_parsed = parse(cr_tsv);
    assert!(cr_parsed.findings.is_empty(), "{:?}", cr_parsed.findings);
    let cr_json = json::to_string(&cr_parsed.mztab).expect("interior CR comment writes to JSON");
    let cr_back = json::parse(&cr_json);
    assert!(cr_back.findings.is_empty(), "{:?}", cr_back.findings);
    assert_eq!(
        cr_back.mztab.comments().collect::<Vec<_>>(),
        vec!["COM\ta\rb"],
        "interior CR comment round-trips through JSON"
    );
}

#[test]
fn stripping_unknown_content() {
    let edited: String = BASE
        .lines()
        .map(|l| {
            let tail = if l.starts_with("SMH\t") || l.starts_with("SFH\t") || l.starts_with("SEH\t")
            {
                "\tbogus\n"
            } else if l.starts_with("SML\t") || l.starts_with("SMF\t") || l.starts_with("SME\t") {
                "\tx\textra\n"
            } else {
                "\n"
            };
            [l, tail].concat()
        })
        .collect::<String>()
        .replace("MTD\ttitle\t", "MTD\tnot-a-key\tx\nMTD\ttitle\t");
    let mut model = parse(&edited).mztab;
    let dropped = model.strip_unknown();
    assert_eq!(
        (dropped.metadata, dropped.columns, dropped.cells),
        (1, 3, 12),
        "one key, a column per table, two cells per row"
    );
    model.layout = SourceLayout::default();
    let mut base = parse(BASE).mztab;
    base.layout = SourceLayout::default();
    assert_eq!(model, base, "what remains is the base document");
}

#[test]
fn bare_spectra_ref_and_signed_charge_round_trip() {
    let input = r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"X","ms_run":[{"id":1,"location":"file:///a.mzML"},{"id":2,"location":"file:///b.mzML"}]},"smallMoleculeFeature":[{"smf_id":1,"exp_mass_to_charge":100.5,"charge":-2}],"smallMoleculeEvidence":[{"sme_id":1,"evidence_input_id":"1","exp_mass_to_charge":100.5,"charge":-1,"theoretical_mass_to_charge":100.5,"spectra_ref":[{"ms_run":1,"reference":null},{"ms_run":2},{"ms_run":1,"reference":"index=7"}],"identification_method":{"cv_label":null,"cv_accession":null,"name":"manual","value":null},"ms_level":{"cv_label":null,"cv_accession":null,"name":"ms2","value":null},"rank":1}]}"#;
    let parsed = json::parse(input);
    assert!(parsed.findings.is_empty(), "{:?}", parsed.findings);

    let tsv = mztab_m::to_canonical_string(&parsed.mztab, false).expect("canonical tsv");
    assert!(tsv.contains("\t-2\n"), "SMF signed charge: {tsv}");
    assert!(
        tsv.contains("\t-1\t100.5\tms_run[1]|ms_run[2]|ms_run[1]:index=7\t"),
        "SME bare and referenced spectra_ref: {tsv}"
    );

    let out_json = json::to_string(&parsed.mztab).expect("json out");
    assert!(
        out_json.contains(
            r#"[{"ms_run":1,"reference":null},{"ms_run":2,"reference":null},{"ms_run":1,"reference":"index=7"}]"#
        ),
        "bare spectra_ref writes reference:null: {out_json}"
    );
    let reparsed = json::parse(&out_json);
    assert!(reparsed.findings.is_empty(), "{:?}", reparsed.findings);
    assert_eq!(reparsed.mztab, parsed.mztab, "round-trips losslessly");

    let bad = json::parse(
        r#"{"smallMoleculeEvidence":[{"sme_id":1,"spectra_ref":[{"ms_run":1,"reference":42}]}]}"#,
    );
    assert!(
        bad.findings.iter().any(|f| f.code == Code::JsonShape
            && f.location == pointer("/smallMoleculeEvidence/0/spectra_ref/0")),
        "non-string spectra_ref reference triggers JsonShape: {:?}",
        bad.findings
    );
}

#[test]
fn json_tsv_roundtrip_nan_opt_and_comments() {
    let input = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "MTD\tmzTab-ID\tRT-1\n",
        "MTD\tms_run[1]-location\tfile:///a.mzML\n",
        "COM\tfirst comment\n",
        "\n",
        "SFH\tSMF_ID\texp_mass_to_charge\tcharge\tretention_time_in_seconds\topt_global_note\n",
        "SMF\t1\t100.25\t-1\tNaN\thello\n",
        "\n",
        "SEH\tSME_ID\texp_mass_to_charge\tcharge\tspectra_ref\trank\n",
        "SME\t1\t100.25\t-2\tms_run[1]\t1\n",
    );
    let parsed_tsv = parse(input);
    let json_text = json::to_string(&parsed_tsv.mztab).expect("to json");
    let parsed_json = json::parse(&json_text);
    assert!(
        parsed_json.findings.is_empty(),
        "{:?}",
        parsed_json.findings
    );
    let canonical_tsv = mztab_m::to_canonical_string(&parsed_json.mztab, true).expect("to tsv");
    assert_eq!(canonical_tsv, input, "TSV -> JSON -> TSV invariant");
    let json_from_json = json::to_string(&parsed_json.mztab).expect("to json again");
    let reparsed_json = json::parse(&json_from_json);
    assert!(
        reparsed_json.findings.is_empty(),
        "{:?}",
        reparsed_json.findings
    );
    assert_eq!(
        reparsed_json.mztab, parsed_json.mztab,
        "JSON -> model -> JSON invariant"
    );
}

#[test]
fn overhaul_regressions_indices_comments_dup_unknown_and_neg_zero() {
    use mztab_m::{
        Cell, ExtraLine, Ix, LineContent, LineEnding, Param, Raw, SourceLine, WriteError,
    };

    // P0: null padding before custom[2] param + custom[3] invalid must not shift indices.
    let mut m = MzTab::default();
    m.metadata.custom.insert(
        Ix::new(2).expect("nz"),
        Cell::Value(vec![Cell::Value(Param::parse("[, , p, ]").expect("param"))]),
    );
    m.metadata
        .custom
        .insert(Ix::new(3).expect("nz"), Cell::Invalid(Raw::new("bad")));
    let encoded = json::to_string(&m).expect("writable");
    let decoded = json::parse(&encoded);
    assert_eq!(
        decoded.findings.iter().map(|f| f.code).collect::<Vec<_>>(),
        [Code::ParamSyntax],
        "findings={:?}",
        decoded.findings
    );
    let keys: Vec<u32> = decoded.mztab.metadata.custom.keys().map(Ix::get).collect();
    assert_eq!(keys, [2, 3], "encoded={encoded}");
    assert!(matches!(
        decoded
            .mztab
            .metadata
            .custom
            .get(Ix::new(3).expect("nz"))
            .and_then(Cell::value)
            .map(Vec::as_slice),
        Some([Cell::Invalid(raw)]) if raw.as_str() == "bad"
    ));

    // P1: unwritable COM comments rejected by json::to_string.
    for bad in ["NOPE\ttext", "COM\ta\nb", "COM\ttrail\r"] {
        let mut doc = MzTab::default();
        doc.layout.lines.push(SourceLine {
            content: LineContent::Extra(ExtraLine::Comment(Raw::new(bad))),
            ending: LineEnding::Lf,
            verbatim: None,
        });
        assert!(
            matches!(
                json::to_string(&doc),
                Err(WriteError::Unwritable { line: 1, .. })
            ),
            "expected Unwritable at its line for {bad:?}"
        );
    }

    // Duplicate unknown JSON key reports JsonUnknownKey once and JsonShape on the duplicate.
    let dup = json::parse(r#"{"metadata":{"mystery":1,"mystery":2}}"#);
    assert_eq!(
        dup.findings
            .iter()
            .filter(|f| f.code == Code::JsonUnknownKey)
            .count(),
        1,
        "{:?}",
        dup.findings
    );
    assert_eq!(
        dup.findings
            .iter()
            .filter(|f| f.code == Code::JsonShape)
            .count(),
        1,
        "{:?}",
        dup.findings
    );

    // -0 on a u32 column normalizes consistently with -0.0 and -0e0.
    let neg_zero =
        json::parse(r#"{"smallMoleculeSummary":[{"sml_id":-0},{"sml_id":-0.0},{"sml_id":-0e0}]}"#);
    assert!(
        neg_zero.findings.is_empty(),
        "findings: {:?}",
        neg_zero.findings
    );
    let ids: Vec<Option<u32>> = neg_zero
        .mztab
        .sml
        .expect("sml")
        .rows
        .iter()
        .map(|r| r.sml_id.value().map(|id| id.0))
        .collect();
    assert_eq!(ids, [Some(0), Some(0), Some(0)]);
}

#[test]
fn json_parse_borrows_unescaped_text_and_owns_escaped() {
    let input = r#"{"metadata":{"mzTab-version":"2.1.0-M","title":"plain title","description":"escaped\"title"}}"#;
    let parsed = json::parse(input);
    let range = input.as_ptr() as usize..input.as_ptr() as usize + input.len();
    let title = parsed
        .mztab
        .metadata
        .title
        .as_ref()
        .and_then(|c| c.value())
        .expect("title")
        .as_str();
    assert!(
        range.contains(&(title.as_ptr() as usize)),
        "unescaped title should borrow from input"
    );
    let desc = parsed
        .mztab
        .metadata
        .description
        .as_ref()
        .and_then(|c| c.value())
        .expect("description")
        .as_str();
    assert_eq!(desc, "escaped\"title");
    assert!(
        !range.contains(&(desc.as_ptr() as usize)),
        "escaped description must be owned"
    );

    let bytes = input.as_bytes();
    let b_range = bytes.as_ptr() as usize..bytes.as_ptr() as usize + bytes.len();
    let b_parsed = json::parse_bytes(bytes);
    let b_title = b_parsed
        .mztab
        .metadata
        .title
        .as_ref()
        .and_then(|c| c.value())
        .expect("title")
        .as_str();
    assert!(
        b_range.contains(&(b_title.as_ptr() as usize)),
        "parse_bytes should borrow valid UTF-8 input"
    );
}
