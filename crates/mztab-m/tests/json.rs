//! JSON (feature `json`): JSCH reading and writing, located findings, and
//! TSV ↔ JSON agreement on the corpus.

#![cfg(feature = "json")]
#![expect(clippy::expect_used, reason = "test helpers")]

#[cfg(not(target_arch = "wasm32"))]
extern crate alloc;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{Code, Column, Location, MzTab, Path, SourceLayout, json, parse};

const BASE: &str = include_str!("golden/full.canonical.mztab");
const BASE_JSON: &str = include_str!("golden/full.json");
const PROGENESIS: &str = include_str!(
    "../../../third_party/mzTab-M/examples/2.0/progenesis_2.4.6505.48857_MTBLS263.json"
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

/// Set `BLESS=1` to rewrite `tests/golden/full.json`.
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

#[test]
fn snake_case_dialect_is_rejected() {
    let parsed = json::parse(METABOSCAPE_HEAD);
    assert_eq!(codes(&parsed.findings), [Code::JsonDialect], "dialect");
    assert_eq!(parsed.mztab, MzTab::default(), "nothing read");
}

#[test]
fn syntax_errors_are_located() {
    let cases: &[(&str, u32, u32)] = &[
        ("", 1, 1),
        ("{\n  \"a\": nil}", 2, 8),
        ("[1,]", 1, 4),
        ("{\"a\" 1}", 1, 6),
        ("{\"a\":1 \"b\":2}", 1, 8),
        ("{ 1:2}", 1, 3),
        ("[1 2]", 1, 4),
        ("01", 1, 2),
        ("1.", 1, 1),
        ("1e", 1, 1),
        ("-", 1, 1),
        ("\"abc", 1, 5),
        ("\"a\u{1}\"", 1, 3),
        ("\"\\x\"", 1, 3),
        ("\"\\u12g4\"", 1, 4),
        ("\"\\ud800\"", 1, 8),
        ("\"\\ud800\\u0041\"", 1, 14),
        ("\"\\udc00\"", 1, 8),
        ("\"\\", 1, 3),
        ("{} x", 1, 4),
        ("nul", 1, 1),
    ];
    for (input, line, column) in cases {
        let parsed = json::parse(input);
        let found: Vec<(Code, Location)> = parsed
            .findings
            .iter()
            .map(|f| (f.code, f.location.clone()))
            .collect();
        assert_eq!(
            found,
            [(Code::JsonSyntax, Location::text(*line, *column))],
            "{input:?}"
        );
    }
    let deep = "[".repeat(200);
    assert_eq!(
        codes(&json::parse(&deep).findings),
        [Code::JsonSyntax],
        "too deep"
    );
}

#[test]
fn valid_json_edge_cases_read() {
    let accepted = [
        "\u{feff}{}",
        " {\"metadata\" : null , \"comment\":[]} ",
        "{\"metadata\":{\"title\":\"\\\"q\\\" \\\\ \\/ \\b\\f \\u00e9 \\ud83d\\ude00\"}}",
    ];
    let rejected_shapes = [
        "{\"metadata\":{\"title\":-0.5e-3}}",
        "{\"metadata\":{\"title\":true}}",
        "{\"metadata\":{\"title\":false}}",
        "[]",
    ];
    let first = json::parse(accepted[0]);
    assert!(first.findings.is_empty(), "BOM and empty object");
    let second = json::parse(accepted[1]);
    assert!(second.findings.is_empty(), "spaces, nulls");
    let escapes = json::parse(accepted[2]).mztab;
    let title = escapes
        .metadata
        .title
        .and_then(|t| t.value().map(|t| t.as_str().to_owned()));
    assert_eq!(
        title.as_deref(),
        Some("\"q\" \\ / \u{8}\u{c} é 😀"),
        "escapes"
    );
    for input in rejected_shapes {
        assert_eq!(
            codes(&json::parse(input).findings),
            [Code::JsonShape],
            "{input}"
        );
    }
}

#[test]
fn exponents_are_written_out() {
    let cases = [
        ("1.5e3", "1500".to_owned()),
        ("-1.5E-2", "-0.015".to_owned()),
        ("12e0", "12".to_owned()),
        ("0.5e1", "5".to_owned()),
        ("1e+2", "100".to_owned()),
        ("123.456e1", "1234.56".to_owned()),
        ("5e-1", "0.5".to_owned()),
        ("1e1000", format!("1{}", "0".repeat(1000))),
        ("1e-1001", format!("0.{}1", "0".repeat(1000))),
        ("1e-1002", "1e-1002".to_owned()),
        ("1e2000", "1e2000".to_owned()),
        (
            "1e99999999999999999999",
            "1e99999999999999999999".to_owned(),
        ),
    ];
    for (lexeme, plain) in cases {
        let input = format!(
            "{{\"metadata\":{{\"assay\":[{{\"id\":1,\"name\":\"a\"}}]}},\
             \"smallMoleculeFeature\":[{{\"smf_id\":1,\"exp_mass_to_charge\":{lexeme}}}]}}"
        );
        let model = json::parse(&input).mztab;
        let row = model
            .smf
            .as_ref()
            .and_then(|t| t.rows.first())
            .expect("a row");
        let written = row
            .exp_mass_to_charge
            .value()
            .map(|d| d.as_str().to_owned())
            .or_else(|| {
                row.exp_mass_to_charge
                    .invalid()
                    .map(|r| r.as_str().to_owned())
            });
        assert_eq!(written.as_deref(), Some(plain.as_str()), "{lexeme}");
    }
    let empty_param_val =
        json::parse(r#"{"metadata":{"quantification_method":{"name":"x","value":""}}}"#);
    assert!(
        empty_param_val.findings.is_empty(),
        "empty parameter value normalizes to None: {:?}",
        empty_param_val.findings
    );
}

#[test]
fn shapes_and_unknown_members_are_reported_at_their_pointer() {
    let input = r#"{
        "metadata": {
            "mzTab-version": "2.1.0-M",
            "title": ["x"],
            "quantification_method": {"cv_label": "MS", "name": "half"},
            "sample": [{"id": 0, "name": "s"}, {"id": "x"}, 3],
            "ms_run": [{"id": 1, "name": "ignored", "location": "file:///a", "instrument_ref": 2,
                        "scan_polarity": [{"id": 1, "cv_label": "MS", "cv_accession": "MS:1000130", "name": "positive scan", "value": null}],
                        "format": {"cv_label": "MS", "cv_accession": "MS:1", "name": "x", "value": {"nested": 1}},
                        "id_format": {"cv_label": null, "cv_accession": null, "name": true, "value": null},
                        "hash_method": {"cv_label": null, "cv_accession": null, "name": "a\"b", "value": null}}],
            "assay": [{"id": 1, "name": "a", "ms_run_ref": [1, true], "sample_ref": [1]}],
            "publication": [{"id": 1, "publication_items": [{"type": "pubmed", "accession": "1"}, {"type": 1}]}],
            "software": [{"id": 1, "parameter": {"name": "tool", "value": "1"}, "setting": ["a", 2, true]}],
            "colunit-small_molecule": ["x=[,,y,]", {"column_name": "c", "param": {"name": "u"}}, {"column_name": 1}, 5],
            "custom": ["[,,d,]", {"id": 3, "name": "c"}],
            "cv": [{"id": 1, "label": "MS", "extra": 1}],
            "description": "tab\there",
            "nope": 1
        },
        "smallMoleculeFeature": [
            {"smf_id": 1, "sme_id_refs": [1, {}], "charge": "x", "isotopomer": 1, "abundance_assay": [1, 2],
             "opt": [{"identifier": "global_note", "param": null, "value": "n"}], "bogus": 1},
            {"smf_id": 2, "late": 1, "opt": [{"identifier": "global_other", "value": "o"}]},
            3
        ],
        "smallMoleculeSummary": {},
        "smallMoleculeEvidence": [{"sme_id": 1, "spectra_ref": [{"ms_run": 1, "reference": "index=1"}, {"ms_run": "x"}]}],
        "extra": true
    }"#;
    let parsed = json::parse(input);
    let found: Vec<(Code, String)> = parsed
        .findings
        .iter()
        .map(|f| (f.code, f.location.to_string()))
        .collect();
    let expect = |code: Code, at: &str| {
        assert!(
            found
                .iter()
                .any(|(c, l)| *c == code && *l == pointer(at).to_string()),
            "{code} at {at} in {found:#?}"
        );
    };
    expect(Code::JsonUnknownKey, "/extra");
    expect(Code::JsonUnknownKey, "/metadata/nope");
    expect(Code::JsonUnknownKey, "/metadata/cv/0/extra");
    expect(Code::JsonShape, "/metadata/title");
    expect(Code::JsonShape, "/metadata/quantification_method");
    expect(Code::JsonShape, "/metadata/sample/0/id");
    expect(Code::JsonShape, "/metadata/sample/1/id");
    expect(Code::JsonShape, "/metadata/sample/2");
    expect(Code::JsonShape, "/metadata/ms_run/0/format");
    expect(Code::JsonShape, "/metadata/ms_run/0/id_format");
    expect(Code::JsonShape, "/metadata/ms_run/0/hash_method");
    expect(Code::JsonShape, "/metadata/assay/0/ms_run_ref/1");
    expect(Code::JsonShape, "/metadata/assay/0/sample_ref");
    expect(
        Code::JsonShape,
        "/metadata/publication/0/publication_items/1",
    );
    expect(Code::JsonShape, "/metadata/software/0/setting/1");
    expect(Code::JsonShape, "/metadata/software/0/setting/2");
    expect(Code::JsonShape, "/metadata/colunit-small_molecule/2");
    expect(Code::JsonShape, "/metadata/colunit-small_molecule/3");
    expect(Code::JsonText, "/metadata/description");
    expect(Code::JsonShape, "/smallMoleculeFeature/0/sme_id_refs/1");
    expect(Code::JsonShape, "/smallMoleculeFeature/0/isotopomer");
    expect(Code::JsonShape, "/smallMoleculeFeature/0/abundance_assay");
    expect(Code::JsonUnknownKey, "/smallMoleculeFeature/0/bogus");
    expect(Code::JsonUnknownKey, "/smallMoleculeFeature/1/late");
    expect(Code::JsonShape, "/smallMoleculeFeature/2");
    expect(Code::JsonShape, "/smallMoleculeSummary");
    expect(Code::JsonShape, "/smallMoleculeEvidence/0/spectra_ref/1");
    // The TSV reader's findings, relocated.
    expect(Code::NumberSyntax, "/smallMoleculeFeature/0/charge");
    assert_eq!(found.len(), 28, "exact finding count: {found:#?}");
    let model = &parsed.mztab;
    let run = model.metadata.ms_run.iter().next().map(|(_, r)| r);
    assert!(
        run.is_some_and(|r| r.scan_polarity.iter().count() == 1),
        "indexed parameters read"
    );
    assert_eq!(
        model.metadata.custom.iter().count(),
        2,
        "custom by id and position"
    );
    let smf = model.smf.as_ref().expect("SMF");
    assert!(
        smf.header
            .columns
            .iter()
            .any(|c| matches!(c, Column::Opt(o) if o.name.as_str() == "note")),
        "opt column from the first row"
    );
}

/// The header cells (after the prefix) of the table starting with `prefix`.
fn names(model: &MzTab<'_>, prefix: &str) -> Vec<String> {
    let text = mztab_m::to_string(model).expect("writable");
    text.lines()
        .find(|l| l.starts_with(prefix))
        .map_or_else(Vec::new, |l| {
            l.split('\t').skip(1).map(str::to_owned).collect()
        })
}

#[test]
fn empty_tables_get_the_full_header() {
    let input = r#"{"metadata": {"assay": [{"id": 1, "name": "a"}, {"id": 2, "name": "b"}],
        "id_confidence_measure": [{"id": 1, "cv_label": "MS", "cv_accession": "MS:1002890", "name": "fragmentation score", "value": null}]},
        "smallMoleculeEvidence": [], "smallMoleculeFeature": []}"#;
    let model = json::parse(input).mztab;
    let sme = names(&model, "SEH");
    assert_eq!(
        sme.get(16..18).map(<[String]>::to_vec),
        Some(vec![
            "id_confidence_measure[1]".to_owned(),
            "rank".to_owned()
        ]),
        "{sme:?}"
    );
    let smf = names(&model, "SFH");
    assert_eq!(
        smf.last().map(String::as_str),
        Some("abundance_assay[2]"),
        "{smf:?}"
    );
}

#[test]
fn what_json_cannot_carry_is_refused() {
    let unwritable = |text: &str| {
        let mut model = parse(text).mztab;
        model.layout = SourceLayout::default();
        matches!(
            json::to_string(&model),
            Err(mztab_m::WriteError::Unwritable { .. })
        )
    };
    let unknown_key = BASE.replace(
        "MTD\ttitle\t",
        "MTD\tinstrument[1]-analyzer\tx\nMTD\ttitle\t",
    );
    assert!(unwritable(&unknown_key), "unknown metadata key");
    let zero = BASE.replace(
        "MTD\ttitle\t",
        "MTD\tms_run[1]-scan_polarity[0]\tx\nMTD\ttitle\t",
    );
    assert!(unwritable(&zero), "index 0 is not a key (fuzz)");
    let unknown_column = BASE.replace("\topt_global_note", "\tnot_a_column");
    assert!(unwritable(&unknown_column), "unknown column");
    let extra_cell: String = BASE
        .lines()
        .map(|l| {
            if l.starts_with("SML\t1\t") {
                format!("{l}\textra\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    assert!(unwritable(&extra_cell), "row with an extra cell");
    let gap = BASE.replace("abundance_assay[1]", "abundance_assay[7]");
    assert!(unwritable(&gap), "abundance ids differ from the metadata");
    let mut failing = FailAfter(0);
    let model = parse(BASE).mztab;
    assert_eq!(
        json::write(&model, &mut failing),
        Err(mztab_m::WriteError::Fmt),
        "output failure"
    );
}

/// A `fmt::Write` that fails after `n` writes.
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

/// What the writer cannot put in JSON form travels as its TSV text.
#[test]
fn invalid_values_travel_as_strings() {
    let edits = BASE
        .replace("MTD\tquantification_method\t[MS, MS:1001834, LC-MS label-free quantitation analysis, ]", "MTD\tquantification_method\t[MS, MS:1001834")
        .replace("MTD\tsample_processing[1]\t[MSIO, MSIO:0000146, centrifugation, ]", "MTD\tsample_processing[1]\t[MSIO")
        .replace("MTD\tassay[1]-ms_run_ref\tms_run[1]", "MTD\tassay[1]-ms_run_ref\tms_run[x]")
        .replace("MTD\tms_run[1]-instrument_ref\tinstrument[1]", "MTD\tms_run[1]-instrument_ref\tbad")
        .replace("MTD\tpublication[1]\t", "MTD\tpublication[1]\tnocolon|");
    let mut model = parse(&edits).mztab;
    model.layout = SourceLayout::default();
    let text = json::to_string(&model).expect("writable");
    let back = json::parse(&text);
    assert_eq!(back.mztab, model, "same model, invalid cells included");
}

#[test]
fn table_row_text_errors_report_first_invalid_cell() {
    let mid_tab = json::parse(
        r#"{"smallMoleculeFeature": [
            {"smf_id": 1, "adduct_ion": "a\tb", "charge": 1, "opt": [{"identifier": "global_x", "value": "c\nd"}]},
            {"smf_id": 2, "adduct_ion": "a\r"}
        ]}"#,
    );
    let mid_locs: Vec<String> = mid_tab
        .findings
        .iter()
        .filter(|f| f.code == Code::JsonText)
        .map(|f| f.location.to_string())
        .collect();
    assert_eq!(
        mid_locs,
        ["/smallMoleculeFeature/0/adduct_ion"],
        "{mid_locs:?}"
    );
    let last_cr = json::parse(r#"{"smallMoleculeFeature": [{"smf_id": 1, "adduct_ion": "a\r"}]}"#);
    assert_eq!(
        last_cr
            .findings
            .iter()
            .filter(|f| f.code == Code::JsonText)
            .map(|f| f.location.to_string())
            .collect::<Vec<_>>(),
        ["/smallMoleculeFeature/0/adduct_ion"]
    );

    // An `opt` entry with a non-string/number/null `value` invokes the lazy path,
    // and an `opt` entry omitting `value` emits `null`.
    let opt_edges = json::parse(
        r#"{"smallMoleculeFeature": [{"smf_id": 1, "opt": [
            {"identifier": "global_bad", "value": true},
            {"identifier": "global_missing"}
        ]}]}"#,
    );
    assert!(
        opt_edges.findings.iter().any(|f| f.code == Code::JsonShape
            && f.location == pointer("/smallMoleculeFeature/0/opt/0/value")),
        "lazy opt value error path: {:?}",
        opt_edges.findings
    );
    let tsv = mztab_m::to_string(&opt_edges.mztab).expect("writable");
    assert!(
        tsv.contains("\tnull\tnull\n"),
        "missing opt value -> null: {tsv}"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[path = "support/corpus.rs"]
mod corpus_files;

/// TSV → JSON → model on every corpus file: the same model, the same up
/// to the order of columns (JSON groups each abundance kind in one array),
/// or refused with the reason. Set `BLESS=1` to rewrite
/// `tests/golden/json-corpus.txt`.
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

/// Every JSON form, given a value of the wrong kind.
#[test]
fn every_form_reports_the_wrong_kind() {
    let cases: &[(&str, &str)] = &[
        (r#"{"metadata": 1}"#, "/metadata"),
        (
            r#"{"metadata": {"quantification_method": 1}}"#,
            "/metadata/quantification_method",
        ),
        (
            r#"{"metadata": {"ms_run": [{"id": 1, "parameters": 1}]}}"#,
            "/metadata/ms_run/0/parameters",
        ),
        (
            r#"{"metadata": {"assay": [{"id": 1, "ms_run_ref": 1}]}}"#,
            "/metadata/assay/0/ms_run_ref",
        ),
        (
            r#"{"metadata": {"publication": [{"id": 1, "publication_items": 1}]}}"#,
            "/metadata/publication/0/publication_items",
        ),
        (
            r#"{"metadata": {"publication": [{"id": 1, "publication_items": [5]}]}}"#,
            "/metadata/publication/0/publication_items/0",
        ),
        (
            r#"{"smallMoleculeFeature": [1]}"#,
            "/smallMoleculeFeature/0",
        ),
        (
            r#"{"smallMoleculeFeature": [{"smf_id": true}]}"#,
            "/smallMoleculeFeature/0/smf_id",
        ),
        (
            r#"{"smallMoleculeFeature": [{"adduct_ion": true}]}"#,
            "/smallMoleculeFeature/0/adduct_ion",
        ),
        (
            r#"{"smallMoleculeFeature": [{"exp_mass_to_charge": true}]}"#,
            "/smallMoleculeFeature/0/exp_mass_to_charge",
        ),
        (
            r#"{"smallMoleculeFeature": [{"sme_id_refs": 5}]}"#,
            "/smallMoleculeFeature/0/sme_id_refs",
        ),
        (
            r#"{"smallMoleculeSummary": [{"database_identifier": 5}]}"#,
            "/smallMoleculeSummary/0/database_identifier",
        ),
        (
            r#"{"smallMoleculeSummary": [{"database_identifier": [true]}]}"#,
            "/smallMoleculeSummary/0/database_identifier/0",
        ),
        (
            r#"{"smallMoleculeSummary": [{"theoretical_neutral_mass": 5}]}"#,
            "/smallMoleculeSummary/0/theoretical_neutral_mass",
        ),
        (
            r#"{"smallMoleculeEvidence": [{"spectra_ref": 5}]}"#,
            "/smallMoleculeEvidence/0/spectra_ref",
        ),
        (
            r#"{"metadata": {"assay": [{"id": 1, "name": "a"}]}, "smallMoleculeFeature": [{"abundance_assay": 5}]}"#,
            "/smallMoleculeFeature/0/abundance_assay",
        ),
    ];
    for (input, at) in cases {
        let parsed = json::parse(input);
        assert!(
            parsed
                .findings
                .iter()
                .any(|f| f.code == Code::JsonShape && f.location == pointer(at)),
            "{input}: {:?}",
            parsed.findings
        );
    }
}

/// Lenient readings: numbers as text, nulls in arrays, odd `opt` members.
#[test]
fn lenient_forms_read() {
    let input = r#"{
        "metadata": {
            "software": [{"id": 1, "parameter": {"name": "tool", "value": 2}, "setting": [null, "a"]}],
            "sample": [{"id": 1, "species": [null]}],
            "description": "a\nb"
        },
        "smallMoleculeSummary": [
            {"sml_id": 1, "database_identifier": ["1", null, "x"], "opt": [{"identifier": "global_a", "value": "1"}]},
            {"sml_id": 2, "opt": 5},
            {"sml_id": 3, "opt": [{"identifier": "global_b", "value": "2"}]}
        ],
        "smallMoleculeFeature": [{"smf_id": 1, "opt": [{"identifier": 1, "value": "v"}]}]
    }"#;
    let parsed = json::parse(input);
    let text = mztab_m::to_string(&parsed.mztab).expect("writable");
    assert!(
        text.contains("MTD\tsoftware[1]\t[, , tool, 2]"),
        "numeric value: {text}"
    );
    assert!(
        text.contains("SML\t1\t") && text.contains("1|null|x"),
        "list items: {text}"
    );
    assert!(
        parsed.findings.iter().any(|f| f.code == Code::JsonText),
        "line feed in a string"
    );
    assert!(
        parsed
            .findings
            .iter()
            .any(|f| f.code == Code::JsonShape
                && f.location == pointer("/smallMoleculeSummary/1/opt")),
        "invalid opt container"
    );
    assert!(
        parsed.findings.iter().any(|f| {
            f.code == Code::JsonShape
                && f.location == pointer("/smallMoleculeFeature/0/opt/0/identifier")
        }),
        "non-string opt identifier"
    );
}

/// Items that are not parameter objects keep their index by position,
/// padded with `null` (found by fuzzing); too much padding is refused.
#[test]
fn indices_survive_without_ids() {
    let edits = BASE
        .replace(
            "MTD\tsoftware[1]-setting[1]\tMass tolerance = 5 ppm",
            "MTD\tsoftware[1]-setting[3]\tMass tolerance = 5 ppm\nMTD\tsoftware[1]-setting[4]\tRT tolerance = 10 s",
        )
        .replace(
            "MTD\tms_run[1]-scan_polarity[1]\t[MS, MS:1000130, positive scan, ]",
            "MTD\tms_run[1]-scan_polarity[2]\t[MS-broken",
        );
    let mut model = parse(&edits).mztab;
    model.layout = SourceLayout::default();
    let text = json::to_string(&model).expect("writable");
    assert!(
        text.contains(r#""setting":[null,null,"Mass tolerance = 5 ppm","RT tolerance = 10 s"]"#),
        "consecutive positioned strings: {text}"
    );
    assert!(
        text.contains(r#""scan_polarity":[null,"[MS-broken"]"#),
        "padded: {text}"
    );
    assert_eq!(json::parse(&text).mztab, model, "indices kept");
    let far = BASE.replace(
        "MTD\tsoftware[1]-setting[1]\t",
        "MTD\tsoftware[1]-setting[5000]\t",
    );
    let mut model = parse(&far).mztab;
    model.layout = SourceLayout::default();
    assert!(
        matches!(
            json::to_string(&model),
            Err(mztab_m::WriteError::Unwritable { .. })
        ),
        "too far apart"
    );
}

/// Repeated members are read once (found by fuzzing); a TSV header that
/// repeats a column has no JSON form.
#[test]
fn repeated_members_and_columns() {
    let parsed = json::parse(
        r#"{"metadata": {"title": "a", "title": "b"},
            "smallMoleculeFeature": [{"smf_id": 1, "smf_id": 2, "charge": 1,
              "opt": [{"identifier": "global_x", "value": "1"}, {"identifier": "global_x", "value": "2"}]}]}"#,
    );
    let shapes: Vec<String> = parsed
        .findings
        .iter()
        .filter(|f| f.code == Code::JsonShape)
        .map(|f| f.location.to_string())
        .collect();
    assert_eq!(
        shapes,
        [
            "/metadata/title",
            "/smallMoleculeFeature/0/smf_id",
            "/smallMoleculeFeature/0/opt/1/identifier",
        ],
        "{:?}",
        parsed.findings
    );
    let text = json::to_string(&parsed.mztab).expect("writable");
    assert_eq!(json::parse(&text).mztab, parsed.mztab, "stable");
    let sml_repeat = BASE.replace("SMH\tSML_ID\t", "SMH\tSML_ID\tSML_ID\t");
    let mut twice = parse(&sml_repeat).mztab;
    twice.layout = SourceLayout::default();
    assert!(
        matches!(
            json::to_string(&twice),
            Err(mztab_m::WriteError::Unwritable { .. })
        ),
        "repeated column"
    );
}

/// Carriage return handling, id padding, and positional abundance arrays.
#[test]
fn json_cr_id_padding_and_positional_array_edges() {
    // A carriage return may end any cell but the last of a line.
    let cr = json::parse(
        r#"{"metadata": {"title": "a\r"},
            "smallMoleculeFeature": [{"smf_id": 1, "adduct_ion": "x\r", "charge": 1}]}"#,
    );
    let text: Vec<String> = cr
        .findings
        .iter()
        .filter(|f| f.code == Code::JsonText)
        .map(|f| f.location.to_string())
        .collect();
    assert_eq!(text, ["/metadata/title"], "only the line's last cell");

    // `id` wins over position; `null` items only pad; strings in lists
    // are TSV text.
    let ids = json::parse(
        r#"{"metadata": {"custom": [null, {"id": 3, "name": "c"}],
            "ms_run": [{"id": 1, "parameters": [null, "[, , p, ]"]}]}}"#,
    );
    assert!(ids.findings.is_empty(), "{:?}", ids.findings);
    let tsv = mztab_m::to_string(&ids.mztab).expect("writable");
    assert!(tsv.contains("MTD\tcustom[3]\t[, , c, ]"), "{tsv}");
    assert!(
        tsv.contains("MTD\tms_run[1]-parameters\tnull|[, , p, ]"),
        "{tsv}"
    );

    // Arrays longer than the metadata's ids are indexed by position.
    let long = json::parse(
        r#"{"metadata": {"assay": [{"id": 4, "name": "a"}]},
            "smallMoleculeFeature": [{"smf_id": 1, "abundance_assay": [1, 2, 3]}]}"#,
    );
    let header = names(&long.mztab, "SFH");
    assert_eq!(
        header.get(1..),
        Some(
            &[
                "abundance_assay[4]".to_owned(),
                "abundance_assay[2]".to_owned(),
                "abundance_assay[3]".to_owned()
            ][..]
        ),
        "{header:?}"
    );

    // Messages say what was expected.
    let rendered = |input: &str| -> Vec<String> {
        json::parse(input)
            .findings
            .iter()
            .map(ToString::to_string)
            .collect()
    };
    assert!(
        rendered(r#"{"metadata": {"quantification_method": 1}}"#)
            .iter()
            .any(|m| m.ends_with("expected a parameter")),
        "metadata form"
    );
    assert!(
        rendered(r#"{"smallMoleculeFeature": [{"exp_mass_to_charge": true}]}"#)
            .iter()
            .any(|m| m.ends_with("expected a number")),
        "column form"
    );
    assert!(
        rendered(&"[".repeat(200))
            .iter()
            .any(|m| m.ends_with("nesting too deep")),
        "depth"
    );
    assert!(
        rendered(&format!("{}{}", "{\"a\":".repeat(130), "1"))
            .iter()
            .any(|m| m.ends_with("nesting too deep")),
        "object depth"
    );

    // Control characters are escaped; numeric-looking text stays text.
    let mut model = parse(BASE).mztab;
    model.layout = SourceLayout::default();
    model.metadata.title = Some(mztab_m::Cell::Value(
        mztab_m::Text::new("a\u{1}b").expect("a control character is text"),
    ));
    let edited = BASE.replace("\tGlucose|null\t", "\t123|null\t");
    let mut numeric = parse(&edited).mztab;
    numeric.layout = SourceLayout::default();
    // A carriage return mid-cell is not text, but TSV carries it.
    model.metadata.description = Some(mztab_m::Cell::Invalid(mztab_m::Raw::new("q\" \\ c\rd")));
    let text = json::to_string(&model).expect("writable");
    assert!(text.contains(r#""title":"a\u0001b""#), "escaped");
    assert!(
        text.contains(r#""description":"q\" \\ c\rd""#),
        "quote, backslash, carriage return: {text}"
    );
    assert_eq!(json::parse(&text).mztab, model, "control character");
    let text = json::to_string(&numeric).expect("writable");
    assert!(text.contains(r#""chemical_name":["123",null]"#), "{text}");

    // Padding up to the limit is written; one more is refused.
    for (index, writable) in [(1025, true), (1026, false)] {
        let edited = BASE.replace(
            "MTD\tsoftware[1]-setting[1]\t",
            &format!("MTD\tsoftware[1]-setting[{index}]\t"),
        );
        let mut model = parse(&edited).mztab;
        model.layout = SourceLayout::default();
        assert_eq!(json::to_string(&model).is_ok(), writable, "{index}");
    }
}

/// Findings as JSON: every kind of location, with and without detail, and
/// a failing output at every point.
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

/// `COM` lines travel as `comment` objects; read back, they follow the
/// metadata (D-075).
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
    let shapes = json::parse(r#"{"comment": [{"msg": null}, {"msg": 3}, {"msg": "a\nb"}]}"#);
    let codes: Vec<Code> = shapes.findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, [Code::JsonShape, Code::JsonText], "bad comments");
    assert_eq!(
        shapes.mztab.layout.lines.len(),
        1,
        "an empty comment is kept"
    );
}

/// `strip_unknown` drops what each table and the metadata could not place.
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
fn malformed_params_and_spectra_refs_fall_back_to_json_strings() {
    let input = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "MTD\tmzTab-ID\tX\n",
        "MTD\tsample_processing[1]\tnot-a-param\n",
        "MTD\tsample_processing[2]\tnot-a-param|also-bad\n",
        "SEH\tSME_ID\tspectra_ref\n",
        "SME\t1\tbad-ref\n",
    );
    let mut model = parse(input).mztab;
    model.layout = SourceLayout::default();
    let text = json::to_string(&model).expect("writable");
    assert!(
        text.contains(r#""sample_processing":"not-a-param""#)
            && text.contains(r#""sample_processing":"not-a-param|also-bad""#),
        "param list fallback: {text}"
    );
    assert!(
        text.contains(r#""spectra_ref":"bad-ref""#),
        "spectra_ref fallback: {text}"
    );
    let back = json::parse(&text);
    assert_eq!(back.mztab, model, "round-trips via fallback string");
}

#[test]
fn json_union_columns_and_row_validation() {
    let union = json::parse(
        r#"{"metadata": {"assay": [{"id": 1, "name": "a"}]},
            "smallMoleculeSummary": [
                {"sml_id": 1, "abundance_assay": null, "opt": null},
                {"sml_id": 2, "chemical_name": ["Caffeine"], "abundance_assay": [42.0],
                 "opt": [{"identifier": "global_tag", "value": "x"}]}
            ],
            "smallMoleculeFeature": [3, {"smf_id": 1}],
            "smallMoleculeEvidence": [3, 4]}"#,
    );
    assert_eq!(
        codes(&union.findings),
        [Code::JsonShape, Code::JsonShape, Code::JsonShape],
        "expected three non-object row findings: {:?}",
        union.findings
    );
    let sml_cols = names(&union.mztab, "SMH");
    assert!(
        sml_cols.contains(&"chemical_name".to_owned())
            && sml_cols.contains(&"abundance_assay[1]".to_owned())
            && sml_cols.contains(&"opt_global_tag".to_owned()),
        "union columns missing: {sml_cols:?}"
    );
    let sml = union.mztab.sml.as_ref().expect("SML");
    assert_eq!(sml.rows.len(), 2, "both SML rows kept");
    assert!(
        sml.rows
            .get(1)
            .is_some_and(|r| r.chemical_name.value().is_some()),
        "row 1 chemical_name kept"
    );
    let smf = union.mztab.smf.as_ref().expect("SMF");
    assert_eq!(smf.rows.len(), 1, "object row after non-object row kept");

    let row_checks = json::parse(
        r#"{"metadata": {"assay": [{"id": 1, "name": "a"}]},
            "smallMoleculeFeature": [
                {"smf_id": 1, "abundance_assay": [1.0],
                 "opt": [{"identifier": "a\nb", "value": "1"}, {"identifier": "global_ok", "value": "ok"}]},
                {"smf_id": 2, "abundance_assay": [1.0, 2.0], "opt": 5},
                {"smf_id": 3, "abundance_assay": "bad", "opt": [123, {"identifier": 1, "value": "v"}]}
            ]}"#,
    );
    let check_locs: Vec<(Code, String)> = row_checks
        .findings
        .iter()
        .map(|f| (f.code, f.location.to_string()))
        .collect();
    for (code, path) in [
        (Code::JsonText, "/smallMoleculeFeature/0/opt/0/identifier"),
        (Code::JsonShape, "/smallMoleculeFeature/1/abundance_assay"),
        (Code::JsonShape, "/smallMoleculeFeature/1/opt"),
        (Code::JsonShape, "/smallMoleculeFeature/2/abundance_assay"),
        (Code::JsonShape, "/smallMoleculeFeature/2/opt/0"),
        (Code::JsonShape, "/smallMoleculeFeature/2/opt/1/identifier"),
    ] {
        assert!(
            check_locs
                .iter()
                .any(|(c, l)| *c == code && l == &pointer(path).to_string()),
            "missing ({code}, {path}) in {check_locs:#?}"
        );
    }
    let cols = names(&row_checks.mztab, "SFH");
    assert!(
        cols.contains(&"opt_global_ok".to_owned()) && !cols.iter().any(|c| c.contains('\n')),
        "header kept without bad opt column: {cols:?}"
    );

    let bad_colunit =
        json::parse(r#"{"metadata": {"colunit-small_molecule": [{"column_name": "c"}]}}"#);
    assert!(
        bad_colunit.findings.iter().any(|f| {
            f.code == Code::JsonShape
                && f.location == pointer("/metadata/colunit-small_molecule/0/param")
        }),
        "missing colunit param: {:?}",
        bad_colunit.findings
    );
}

#[test]
fn json_numeric_coercion_and_integer_serialization() {
    for col in [
        "abundance_assay[0]",
        "abundance_assay[01]",
        "abundance_assay[+1]",
    ] {
        let bad_tsv = format!("SMH\tSML_ID\t{col}\nSML\t1\t1.0\n");
        let mut bad_col = parse(&bad_tsv).mztab;
        bad_col.layout = SourceLayout::default();
        assert!(
            matches!(
                json::to_string(&bad_col),
                Err(mztab_m::WriteError::Unwritable { .. })
            ),
            "non-canonical index {col} must be refused"
        );
    }

    let nums = json::parse(
        r#"{"metadata": {"ms_run": [{"id": 1.0, "location": "file:///a"}],
                         "sample": [{"id": 1e0, "name": "s"}],
                         "assay": [{"id": 1.50e1, "name": "a", "sample_ref": 1.0, "ms_run_ref": [1.0]}]},
            "smallMoleculeFeature": [{"smf_id": 1e1, "charge": -0, "exp_mass_to_charge": 0e10000, "retention_time_in_seconds": -0e9999999}],
            "smallMoleculeEvidence": [{"sme_id": 1.0, "spectra_ref": [{"ms_run": 1e0, "reference": "index=1"}]}]}"#,
    );
    assert!(
        nums.findings.is_empty(),
        "numeric coercion findings: {:?}",
        nums.findings
    );
    let smf_row = nums
        .mztab
        .smf
        .as_ref()
        .and_then(|t| t.rows.first())
        .expect("SMF row");
    assert_eq!(
        smf_row.smf_id.value().map(ToString::to_string).as_deref(),
        Some("10")
    );
    assert_eq!(smf_row.charge.value().copied(), Some(0));
    assert_eq!(
        smf_row
            .exp_mass_to_charge
            .value()
            .map(mztab_m::Decimal::as_str),
        Some("0")
    );
    assert_eq!(
        smf_row
            .retention_time_in_seconds
            .value()
            .map(mztab_m::Decimal::as_str),
        Some("-0")
    );
    let big_digits = format!(
        r#"{{"smallMoleculeFeature":[{{"smf_id":1,"exp_mass_to_charge":0.{}1e1100}}]}}"#,
        "0".repeat(1200)
    );
    let big = json::parse(&big_digits);
    let big_val = big
        .mztab
        .smf
        .as_ref()
        .and_then(|t| t.rows.first())
        .and_then(|r| r.exp_mass_to_charge.value())
        .map(|d| d.as_str().to_owned());
    assert_eq!(
        big_val.as_deref(),
        Some(format!("0.{}1", "0".repeat(100)).as_str()),
        "no padding needed inside digits"
    );

    let bad_ints = json::parse(
        r#"{"metadata": {"assay": [{"id": 1.5, "name": "a", "sample_ref": 1.5, "ms_run_ref": [1.5]}]},
            "smallMoleculeFeature": [{"smf_id": 1.5, "charge": 1e2000}],
            "smallMoleculeEvidence": [{"sme_id": 1, "spectra_ref": [{"ms_run": 1.5, "reference": "index=1"}]}]}"#,
    );
    assert!(
        bad_ints
            .findings
            .iter()
            .any(|f| f.code == Code::JsonShape && f.location == pointer("/metadata/assay/0/id")),
        "fractional id must fail: {:?}",
        bad_ints.findings
    );
}

#[test]
fn json_integer_round_trip_escapes_non_integers() {
    let mut non_int = parse(
        "SMH\tSML_ID\nSML\t1\n\n\
         SFH\tSMF_ID\tSME_ID_REFS\tcharge\n\
         SMF\t1\t1.5\t1.0\n\
         SMF\t2\t1\t1e2\n",
    )
    .mztab;
    non_int.layout = SourceLayout::default();
    let non_int_json = json::to_string(&non_int).expect("writable");
    assert!(
        non_int_json.contains(r#""sme_id_refs":["1.5"]"#)
            && non_int_json.contains(r#""charge":"1.0""#)
            && non_int_json.contains(r#""charge":"1e2""#),
        "non-integer invalid integers must serialize as JSON strings: {non_int_json}"
    );
    assert_eq!(json::parse(&non_int_json).mztab, non_int, "round-trips");

    if let Some(smf) = non_int.smf.as_mut()
        && let Some(row) = smf.rows.get_mut(1)
    {
        row.charge = mztab_m::Cell::Invalid(mztab_m::Raw::new("-0"));
    }
    let neg_zero_json = json::to_string(&non_int).expect("writable");
    assert!(
        neg_zero_json.contains(r#""charge":"-0""#),
        "-0 invalid integer must serialize as JSON string: {neg_zero_json}"
    );
}

#[test]
fn json_writer_quotes_non_json_numbers() {
    let mut doc = parse(
        "SFH\tSMF_ID\texp_mass_to_charge\tcharge\n\
         SMF\t1\t+1.5\tabc\n\
         SMF\t2\t.5\t1\n\
         SMF\t3\t01.5\t1\n",
    )
    .mztab;
    doc.layout = SourceLayout::default();
    let encoded = json::to_string(&doc).expect("writable");
    assert!(
        encoded.contains(r#""exp_mass_to_charge":"+1.5""#)
            && encoded.contains(r#""exp_mass_to_charge":".5""#)
            && encoded.contains(r#""exp_mass_to_charge":"01.5""#)
            && encoded.contains(r#""charge":"abc""#),
        "non-JSON numbers must serialize as JSON strings: {encoded}"
    );
    let reparsed = json::parse(&encoded);
    assert_eq!(reparsed.mztab, doc, "non-JSON numbers round-trip");
}

#[test]
fn json_metadata_lists_comments_and_ids() {
    let empty_meta = json::parse(
        r#"{"metadata": {"ms_run": [{"id": 1, "location": "file:///a"}],
                         "assay": [{"id": 1, "ms_run_ref": []}],
                         "publication": [{"id": 1, "publication_items": []}],
                         "protocol": [{"id": 1, "parameters": []}]},
            "smallMoleculeSummary": [{"sml_id": 1, "database_identifier": []}]}"#,
    );
    assert!(empty_meta.findings.is_empty(), "{:?}", empty_meta.findings);
    let empty_tsv = mztab_m::to_string(&empty_meta.mztab).expect("writable");
    assert!(
        !empty_tsv.contains("MTD\tassay[1]-ms_run_ref")
            && !empty_tsv.contains("MTD\tpublication[1]")
            && !empty_tsv.contains("MTD\tprotocol[1]-parameters"),
        "empty metadata arrays omitted: {empty_tsv}"
    );
    assert!(
        empty_meta
            .mztab
            .sml
            .as_ref()
            .and_then(|t| t.rows.first())
            .is_some_and(|r| r.database_identifier.is_null()),
        "table [] still becomes Cell::Null"
    );

    let list_bad = json::parse(
        r#"{"metadata": {"publication": [{"id": 1, "publication_items": [{"type": "doi", "accession": "1|2"}]}],
                         "protocol": [{"id": 1, "parameters": ["null"]}]},
            "smallMoleculeSummary": [{"sml_id": 1, "database_identifier": ["a|b"], "chemical_formula": ["null"]}],
            "smallMoleculeEvidence": [{"sme_id": 1, "spectra_ref": [{"ms_run": 1, "reference": "x|y"}]}]}"#,
    );
    let list_text_locs: Vec<String> = list_bad
        .findings
        .iter()
        .filter(|f| f.code == Code::JsonText)
        .map(|f| f.location.to_string())
        .collect();
    for p in [
        "/metadata/publication/0/publication_items/0",
        "/metadata/protocol/0/parameters/0",
        "/smallMoleculeSummary/0/database_identifier/0",
        "/smallMoleculeSummary/0/chemical_formula/0",
        "/smallMoleculeEvidence/0/spectra_ref/0",
    ] {
        assert!(
            list_text_locs.contains(&pointer(p).to_string()),
            "missing JsonText at {p} in {list_text_locs:?}"
        );
    }

    let sv_param = json::parse(
        r#"{"metadata": {"study_variable": [{"id": 1, "name": {"cv_label": "NCIT", "cv_accession": "NCIT:C20197", "name": "Male"}},
                                            {"id": 2, "name": true}]}}"#,
    );
    assert_eq!(
        codes(&sv_param.findings),
        [Code::JsonShape],
        "{:?}",
        sv_param.findings
    );
    let sv_name = sv_param
        .mztab
        .metadata
        .study_variable
        .iter()
        .next()
        .and_then(|(_, sv)| sv.name.as_ref())
        .and_then(|c| c.value().map(|t| t.as_str().to_owned()));
    assert_eq!(sv_name.as_deref(), Some("[NCIT, NCIT:C20197, Male, ]"));

    let num_fields = json::parse(
        r#"{"metadata": {"quantification_method": {"cv_label": 1, "cv_accession": "MS:1", "name": "x"},
                         "small_molecule-quantification_unit": {"name": 1}}}"#,
    );
    let num_shapes: Vec<String> = num_fields
        .findings
        .iter()
        .filter(|f| f.code == Code::JsonShape)
        .map(|f| f.location.to_string())
        .collect();
    assert!(
        num_shapes.contains(&pointer("/metadata/quantification_method").to_string())
            && num_shapes
                .contains(&pointer("/metadata/small_molecule-quantification_unit").to_string()),
        "{num_shapes:?}"
    );
}

#[test]
fn json_comments_and_sorted_ids() {
    let bad_comments = json::parse(
        r#"{"comment": [
            123,
            true,
            {"prefix": "BAD", "msg": "x", "line_number": 0, "extra": 1},
            {"prefix": "BAD", "msg": "bad prefix only", "line_number": 1},
            {"prefix": "COM", "msg": "bad line only", "line_number": 0},
            {"prefix": null, "msg": "null optional fields", "line_number": null}
        ]}"#,
    );
    assert_eq!(
        bad_comments.mztab.layout.lines.len(),
        1,
        "only the valid comment with null optional fields becomes a COM line"
    );
    for (code, path) in [
        (Code::JsonShape, "/comment/0"),
        (Code::JsonShape, "/comment/1"),
        (Code::JsonShape, "/comment/2/prefix"),
        (Code::JsonShape, "/comment/2/line_number"),
        (Code::JsonUnknownKey, "/comment/2/extra"),
        (Code::JsonShape, "/comment/3/prefix"),
        (Code::JsonShape, "/comment/4/line_number"),
    ] {
        assert!(
            bad_comments
                .findings
                .iter()
                .any(|f| f.code == code && f.location == pointer(path)),
            "{code:?} at {path} in {:?}",
            bad_comments.findings
        );
    }
    assert_eq!(
        bad_comments.findings.len(),
        7,
        "exact finding count: {:?}",
        bad_comments.findings
    );
    let non_array_comment = json::parse(r#"{"comment": 5}"#);
    assert_eq!(
        codes(&non_array_comment.findings),
        [Code::JsonShape],
        "non-array comment"
    );
    let snake_with_comment = json::parse(r#"{"comment": [123], "small_molecule_summary": []}"#);
    assert_eq!(
        codes(&snake_with_comment.findings),
        [Code::JsonDialect],
        "comments() must not run after SNAKE_DIALECT"
    );

    let sorted_ids = json::parse(
        r#"{"metadata": {"assay": [{"id": 2, "name": "b"}, {"id": 1, "name": "a"}, {"id": 2, "name": "dup"}]},
            "smallMoleculeFeature": [{"smf_id": 1, "abundance_assay": [10.0, 20.0]}]}"#,
    );
    let sfh = names(&sorted_ids.mztab, "SFH");
    assert_eq!(
        sfh,
        ["SMF_ID", "abundance_assay[1]", "abundance_assay[2]"],
        "ids sorted & deduped: {sfh:?}"
    );
}

#[test]
fn parse_bytes_reports_invalid_utf8_at_line_and_column() {
    let valid = json::parse_bytes(br#"{"metadata":{"mzTab-version":"2.1.0-M"}}"#);
    assert!(valid.findings.is_empty(), "{:?}", valid.findings);

    let single = json::parse_bytes(b"{\"a\":\"\xff\"}");
    assert_eq!(
        single
            .findings
            .iter()
            .next()
            .map(|f| (&f.code, &f.location)),
        Some((&Code::Utf8, &Location::text(1, 7))),
        "single-line UTF-8 finding: {:?}",
        single.findings
    );

    let multi = json::parse_bytes(b"{\"a\":\n\"\xff\"}");
    assert_eq!(
        multi.findings.iter().next().map(|f| (&f.code, &f.location)),
        Some((&Code::Utf8, &Location::text(2, 2))),
        "multiline UTF-8 finding: {:?}",
        multi.findings
    );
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

fn assert_model_unwritable(m: &MzTab<'_>) {
    assert!(
        matches!(
            json::to_string(m),
            Err(mztab_m::WriteError::Unwritable { .. })
        ),
        "expected model to be rejected as Unwritable"
    );
}

#[test]
fn empty_and_edge_cells_serialize_cleanly() {
    use mztab_m::{Contact, ContactId};

    let mut empty = MzTab::default();
    empty
        .metadata
        .contact
        .insert(ContactId::new(1).expect("nz"), Contact::default());
    let json_text = json::to_string(&empty).expect("empty writable");
    assert!(json_text.contains(r#""contact":null"#), "{json_text}");
    assert!(json_text.contains(r#""mzTab-version":null"#), "{json_text}");

    let tsv = concat!(
        "MTD\tmzTab-version\tnull\n",
        "MTD\tmzTab-profile\tM+S\n",
        "MTD\tquantification_method\tnull\n",
        "MTD\tpublication[1]\tnull\n",
        "MTD\tpublication[2]\tbad\n",
        "MTD\tprotocol[1]-parameters\tnull\n",
        "MTD\tprotocol[2]-parameters\t\n",
        "MTD\tprotocol[3]-parameters\tnull|bad\n",
        "MTD\tsample_processing[1]\tnull\n",
        "MTD\tsample_processing[2]\tnull|bad\n",
        "MTD\tsoftware[1]\t[, , tool, 1]\n",
        "MTD\tassay[1]-sample_ref\tnull\n",
        "MTD\tms_run[1]-instrument_ref\tnull\n",
        "MTD\tassay[1]-ms_run_ref\tnull\n",
        "MTD\tassay[2]-ms_run_ref\tbad\n",
        "MTD\tassay[3]-ms_run_ref\tms_run[1]|null\n",
        "MTD\turi[1]\tnull\n",
        "MTD\turi[2]\t\n",
        "MTD\tcustom[1]\tnull\n",
        "MTD\tcustom[2]\tnull|bad\n",
        "\n",
        "SMH\tSML_ID\tSMF_ID_REFS\tdatabase_identifier\ttheoretical_neutral_mass\tbest_id_confidence_measure\tabundance_assay[1]\tabundance_assay[2]\tabundance_assay[3]\topt_global_n\n",
        "SML\t1\t1|null\tbad\tbad\t[bad\t1.0\n",
        "\n",
        "SFH\tSMF_ID\tSME_ID_REFS\tisotopomer\tcharge\n",
        "SMF\t1\tbad\t[bad\t99999999999999\n",
        "\n",
        "SEH\tSME_ID\tspectra_ref\trank\n",
        "SME\t1\tnull\t1\n",
        "SME\t2\tms_run[1]|null\t1\n",
        "SME\t3\tbad\t1\n",
    );
    let model = parse(tsv).mztab;
    let out = json::to_string(&model).expect("writable");
    assert!(out.contains(r#""mzTab-version":"null""#), "{out}");
    assert!(out.contains(r#""quantification_method":"null""#), "{out}");
    assert!(out.contains(r#""smf_id_refs":[1,null]"#), "{out}");
    assert!(out.contains(r#""charge":99999999999999"#), "{out}");
    assert!(
        out.contains(r#""abundance_assay":[1.0,null,null]"#),
        "{out}"
    );
    assert!(
        out.contains(r#""opt":[{"identifier":"global_n","param":null,"value":null}]"#),
        "{out}"
    );
    let parsed_out = json::parse(&out);
    assert!(
        !parsed_out
            .findings
            .iter()
            .any(|f| f.code == Code::JsonSyntax),
        "edge cells serialized cleanly: {:?}",
        parsed_out.findings
    );
    assert_eq!(
        parsed_out
            .mztab
            .smf
            .and_then(|t| t.rows.into_iter().next())
            .and_then(|r| r.charge.invalid().map(|r| r.as_str().to_owned())),
        Some("99999999999999".to_owned()),
        "large SMF charge preserved as Invalid raw decimal after round-trip"
    );
    assert_eq!(
        parsed_out
            .mztab
            .sml
            .and_then(|t| t.rows.into_iter().next())
            .map(|r| r.abundance.len()),
        Some(3),
        "all 3 assay abundance columns round-trip"
    );
}

fn build_metadata_edge_model() -> MzTab<'static> {
    use mztab_m::{
        AbundanceColumn, AssayId, Cell, Header, Ix, MsRunId, ProtocolId, PublicationId, Raw,
        SmfColumn, SmlColumn, SoftwareId, StudyVariableId, Table, Text,
    };

    let mut p2 = MzTab::default();
    p2.metadata.version = Some(Cell::Invalid(Raw::new("bad_ver")));
    p2.metadata
        .software
        .get_or_insert_default(SoftwareId::new(1).expect("nz"))
        .param = Some(Cell::Null);
    p2.metadata
        .protocol
        .get_or_insert_default(ProtocolId::new(1).expect("nz"))
        .type_ = Some(Cell::Null);
    p2.metadata
        .assay
        .get_or_insert_default(AssayId::new(1).expect("nz"))
        .ms_run_ref = Some(Cell::Value(vec![
        Cell::Null,
        Cell::Value(MsRunId::new(1).expect("nz")),
        Cell::Invalid(Raw::new("bad")),
    ]));
    let assay2 = p2
        .metadata
        .assay
        .get_or_insert_default(AssayId::new(2).expect("nz"));
    assay2.sample_ref = Some(Cell::Invalid(Raw::new("bad_sample")));
    assay2.ms_run_ref = Some(Cell::Invalid(Raw::new("bad_ref")));
    p2.metadata.publication.insert(
        PublicationId::new(1).expect("nz"),
        Cell::Invalid(Raw::new("bad_pub")),
    );
    p2.metadata.colunit_small_molecule.push(Cell::Null);
    let run1 = p2
        .metadata
        .ms_run
        .get_or_insert_default(MsRunId::new(1).expect("nz"));
    run1.location = Some(Cell::Value(Text::new("file:///a").expect("text")));
    run1.fragmentation_method
        .insert(Ix::new(1).expect("nz"), Cell::Invalid(Raw::new("bad_frag")));
    p2.metadata
        .ms_run
        .get_or_insert_default(MsRunId::new(2).expect("nz"))
        .usi_identifier = Some(Cell::Value(
        Text::new("mzspec:PXD000001:a:scan:1").expect("text"),
    ));
    p2.metadata
        .study_variable
        .get_or_insert_default(StudyVariableId::new(1).expect("nz"))
        .name = Some(Cell::Value(Text::new("sv1").expect("text")));
    p2.sml = Some(Table {
        header: Header {
            columns: {
                let mut cols: Vec<_> = SmlColumn::ALL.iter().copied().map(Column::Stable).collect();
                cols.push(Column::Abundance(AbundanceColumn::Assay(
                    AssayId::new(1).expect("nz"),
                )));
                cols.push(Column::Abundance(AbundanceColumn::Assay(
                    AssayId::new(2).expect("nz"),
                )));
                cols.push(Column::Abundance(AbundanceColumn::StudyVariable(
                    StudyVariableId::new(1).expect("nz"),
                )));
                cols.push(Column::Abundance(AbundanceColumn::VariationStudyVariable(
                    StudyVariableId::new(1).expect("nz"),
                )));
                cols
            },
        },
        rows: vec![],
    });
    p2.smf = Some(Table {
        header: Header {
            columns: {
                let mut cols: Vec<_> = SmfColumn::ALL.iter().copied().map(Column::Stable).collect();
                cols.push(Column::Abundance(AbundanceColumn::Assay(
                    AssayId::new(1).expect("nz"),
                )));
                cols.push(Column::Abundance(AbundanceColumn::Assay(
                    AssayId::new(2).expect("nz"),
                )));
                cols
            },
        },
        rows: vec![],
    });
    p2
}

#[test]
fn metadata_edge_cells_and_empty_smf_serialize_cleanly() {
    use mztab_m::MsRunId;

    let p2 = build_metadata_edge_model();
    let p2_out = json::to_string(&p2).expect("writable");
    assert!(p2_out.contains(r#""setting":null"#), "{p2_out}");
    assert!(
        p2_out.contains(r#""ms_run_ref":"null|ms_run[1]|bad""#),
        "{p2_out}"
    );
    let p2_back = json::parse(&p2_out);
    assert!(
        !p2_back.findings.iter().any(|f| f.code == Code::JsonSyntax),
        "metadata edge JSON parses without JsonSyntax: {:?}",
        p2_back.findings
    );
    assert!(
        p2_back
            .mztab
            .sml
            .as_ref()
            .is_some_and(|t| t.rows.is_empty()),
        "empty SML table preserves header"
    );
    assert!(
        p2_back
            .mztab
            .smf
            .as_ref()
            .is_some_and(|t| t.rows.is_empty()),
        "empty SMF table preserves header"
    );
    assert_eq!(
        p2_back
            .mztab
            .metadata
            .ms_run
            .get(MsRunId::new(2).expect("nz"))
            .and_then(|r| r.usi_identifier.as_ref())
            .and_then(|c| c.value())
            .map(mztab_m::Text::as_str),
        Some("mzspec:PXD000001:a:scan:1"),
        "ms_run[2]-usi_identifier survives JSON round-trip"
    );
}

#[test]
fn invalid_table_cells_serialize_cleanly() {
    use mztab_m::{Cell, Raw, SmeId, Text};

    let mut table_invalids = parse(
        "MTD\tms_run[1]-location\tfile:///a\n\
         SMH\tSML_ID\tchemical_formula\tdatabase_identifier\tchemical_name\ttheoretical_neutral_mass\n\
         SML\t1\tnull\tnull\tnull\tnull\n\
         SFH\tSMF_ID\tadduct_ion\tSME_ID_REFS\n\
         SMF\t1\tnull\tnull\n\
         SMF\t2\tnull\tnull\n\
         SEH\tSME_ID\tspectra_ref\n\
         SME\t1\tnull\n",
    )
    .mztab;
    let small_mol_row = table_invalids
        .sml
        .as_mut()
        .expect("sml")
        .rows
        .first_mut()
        .expect("sml row");
    small_mol_row.chemical_formula = Cell::Invalid(Raw::new(" bad_cf"));
    small_mol_row.database_identifier = Cell::Invalid(Raw::new("bad_db"));
    small_mol_row.chemical_name = Cell::Value(vec![
        Cell::Null,
        Cell::Invalid(Raw::new("bad_cn")),
        Cell::Value(Text::new("ok_cn").expect("text")),
    ]);
    small_mol_row.theoretical_neutral_mass = Cell::Invalid(Raw::new("bad_mass"));
    let smf_rows = &mut table_invalids.smf.as_mut().expect("smf").rows;
    let feature_row = smf_rows.first_mut().expect("smf row 1");
    feature_row.adduct_ion = Cell::Invalid(Raw::new(" bad_adduct"));
    feature_row.sme_id_refs = Cell::Invalid(Raw::new("bad_sme_refs"));
    smf_rows.get_mut(1).expect("smf row 2").sme_id_refs = Cell::Value(vec![
        Cell::Null,
        Cell::Value(SmeId(1)),
        Cell::Invalid(Raw::new("bad_sme")),
    ]);
    table_invalids
        .sme
        .as_mut()
        .expect("sme")
        .rows
        .first_mut()
        .expect("sme row")
        .spectra_ref = Cell::Invalid(Raw::new("bad_spectra_ref"));
    let invalids_json = json::to_string(&table_invalids).expect("invalids writable");
    assert!(
        invalids_json.contains(r#""spectra_ref":"bad_spectra_ref""#),
        "{invalids_json}"
    );
    let invalids_back = json::parse(&invalids_json);
    assert!(
        !invalids_back
            .findings
            .iter()
            .any(|f| matches!(f.code, Code::JsonSyntax | Code::JsonText)),
        "invalid table cells parse cleanly from JSON: {:?}",
        invalids_back.findings
    );
    let back_sml = invalids_back.mztab.sml.expect("sml");
    assert_eq!(
        back_sml
            .rows
            .first()
            .and_then(|r| r.theoretical_neutral_mass.value())
            .and_then(|list| list.first())
            .and_then(Cell::invalid)
            .map(Raw::as_str),
        Some("bad_mass"),
        "invalid theoretical_neutral_mass list item preserved through JSON"
    );
    assert_eq!(
        back_sml
            .rows
            .first()
            .and_then(|r| r.database_identifier.value())
            .and_then(|list| list.first())
            .and_then(Cell::value)
            .map(Text::as_str),
        Some("bad_db"),
        "raw string database_identifier round-trips cleanly"
    );
    assert_eq!(
        invalids_back
            .mztab
            .sme
            .expect("sme")
            .rows
            .first()
            .and_then(|r| r.spectra_ref.value())
            .and_then(|list| list.first())
            .and_then(Cell::invalid)
            .map(Raw::as_str),
        Some("bad_spectra_ref"),
        "invalid spectra_ref list item preserved through JSON"
    );
}

#[test]
fn unwritable_sme_unknown_column_is_refused() {
    use mztab_m::{Header, Raw, SmeColumn, Table};

    let sme_unknown = MzTab {
        sme: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmeColumn::SmeId),
                    Column::Unknown(Raw::new("bogus")),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    assert_model_unwritable(&sme_unknown);
}

#[test]
fn unwritable_metadata_models_are_refused() {
    use mztab_m::{AssayId, Cell, ColUnit, IndexMap, Param, PublicationId, Raw, Text};

    let mut m = MzTab::default();
    for bad in ["a\tb", "a\r", " null "] {
        m.metadata.title = Some(Cell::Invalid(Raw::new(bad)));
        assert_model_unwritable(&m);
    }

    m.metadata.title = None;
    m.metadata.colunit_small_molecule.push(Cell::Value(ColUnit {
        column: Text::new("a=b").expect("text"),
        param: Param::parse("[, , u, ]").expect("param"),
    }));
    assert_model_unwritable(&m);

    m.metadata.colunit_small_molecule.clear();
    for list in [vec![], vec![Cell::Null], vec![Cell::Invalid(Raw::new(" "))]] {
        m.metadata
            .publication
            .insert(PublicationId::new(1).expect("nz"), Cell::Value(list));
        assert_model_unwritable(&m);
    }

    m.metadata.publication = IndexMap::default();
    m.metadata
        .assay
        .get_or_insert_default(AssayId::new(1).expect("nz"))
        .parameters = Some(Cell::Value(vec![
        Cell::Invalid(Raw::new("[open")),
        Cell::Invalid(Raw::new("x")),
    ]));
    assert_model_unwritable(&m);
}

#[test]
fn unwritable_table_models_are_refused() {
    use mztab_m::{
        Cell, Header, MsRunId, OptColumn, OptName, OptTarget, PartText, SmfColumn, SmlColumn,
        SmlId, SmlRow, SpectraRef, Table, Text,
    };

    let row_pipe = MzTab {
        sml: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmlColumn::SmlId),
                    Column::Stable(SmlColumn::ChemicalName),
                ],
            },
            rows: vec![SmlRow {
                sml_id: Cell::Value(SmlId(1)),
                smf_id_refs: Cell::Null,
                database_identifier: Cell::Null,
                chemical_formula: Cell::Null,
                smiles: Cell::Null,
                inchi: Cell::Null,
                chemical_name: Cell::Value(vec![Cell::Value(Text::new("a|b").expect("text"))]),
                uri: Cell::Null,
                theoretical_neutral_mass: Cell::Null,
                adduct_ions: Cell::Null,
                reliability: Cell::Null,
                best_id_confidence_measure: Cell::Null,
                best_id_confidence_value: Cell::Null,
                abundance: vec![],
                opt: vec![],
                unknown: vec![],
                extra: vec![],
            }],
        }),
        ..MzTab::default()
    };
    assert_model_unwritable(&row_pipe);

    let smf = MzTab {
        smf: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmfColumn::SmfId),
                    Column::Opt(OptColumn {
                        target: OptTarget::Global,
                        name: OptName::new("x").expect("opt name"),
                    }),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    assert_model_unwritable(&smf);

    let mut sme = parse(
        "MTD\tid_confidence_measure[1]\t[, , s, ]\n\
         SEH\tSME_ID\tspectra_ref\tid_confidence_measure[1]\topt_global_x\n\
         SME\t1\tnull\n",
    )
    .mztab;
    let sme_row = sme
        .sme
        .as_mut()
        .expect("sme")
        .rows
        .first_mut()
        .expect("row");
    sme_row.spectra_ref = Cell::Value(vec![Cell::Value(SpectraRef {
        ms_run: MsRunId::new(1).expect("nz"),
        reference: Some(PartText::new("a|b").expect("part text")),
    })]);
    sme_row.id_confidence.clear();
    sme_row.opt.clear();
    assert_model_unwritable(&sme);
}

#[test]
fn short_sme_row_pads_missing_arrays_and_skips_opt() {
    let mut sme_short = parse(
        "MTD\tid_confidence_measure[1]\t[, , s, ]\n\
         SEH\tSME_ID\tid_confidence_measure[1]\topt_global_x\n\
         SME\t1\n",
    )
    .mztab;
    let short_row = sme_short
        .sme
        .as_mut()
        .expect("sme")
        .rows
        .first_mut()
        .expect("row");
    short_row.id_confidence.clear();
    short_row.opt.clear();
    let sme_short_json = json::to_string(&sme_short).expect("short row writable");
    assert!(
        sme_short_json.contains(r#""id_confidence_measure":[null]"#),
        "{sme_short_json}"
    );
}

#[test]
fn latched_fmt_error_stops_writing_and_returns_fmt() {
    struct FailWriter {
        calls: usize,
    }
    impl core::fmt::Write for FailWriter {
        fn write_str(&mut self, _s: &str) -> core::fmt::Result {
            self.calls += 1;
            Err(core::fmt::Error)
        }
    }
    let mut sink = FailWriter { calls: 0 };
    let res = json::write(&MzTab::default(), &mut sink);
    assert_eq!(res, Err(mztab_m::WriteError::Fmt));
    assert_eq!(sink.calls, 1);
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

#[test]
fn json_writer_skips_inactive_elements_and_pads_custom() {
    use mztab_m::{Assay, AssayId, Cell, Ix, MsRunId, Param, Raw, StudyVariable, StudyVariableId};

    let mut m = MzTab::default();
    // Empty Assay and StudyVariable must be skipped; fragmentation_method-only MsRun is emitted.
    m.metadata
        .assay
        .insert(AssayId::new(1).expect("nz"), Assay::default());
    m.metadata.study_variable.insert(
        StudyVariableId::new(1).expect("nz"),
        StudyVariable::default(),
    );
    m.metadata
        .ms_run
        .get_or_insert_default(MsRunId::new(1).expect("nz"))
        .fragmentation_method
        .insert(
            Ix::new(1).expect("nz"),
            Cell::Value(vec![Cell::Value(
                Param::parse("[, , CID, ]").expect("param"),
            )]),
        );
    // Non-last list item ending in `\r` is writable (`ends_line` only applies to last item).
    m.metadata
        .assay
        .get_or_insert_default(AssayId::new(1).expect("nz"))
        .parameters = Some(Cell::Value(vec![
        Cell::Invalid(Raw::new("bad\r")),
        Cell::Value(Param::parse("[, , p, ]").expect("param")),
    ]));
    // custom[1] param followed by custom[3] invalid leaves a single null slot at index 2.
    m.metadata.custom.insert(
        Ix::new(1).expect("nz"),
        Cell::Value(vec![Cell::Value(Param::parse("[, , a, ]").expect("param"))]),
    );
    m.metadata
        .custom
        .insert(Ix::new(3).expect("nz"), Cell::Invalid(Raw::new("bad")));
    let out = json::to_string(&m).expect("writable");
    assert!(out.contains(r#""assay":[{"id":1"#), "{out}");
    assert!(out.contains(r#""study_variable":null"#), "{out}");
    assert!(out.contains(r#""ms_run":[{"id":1"#), "{out}");
    assert!(
        out.contains(
            r#""custom":[{"id":1,"cv_label":null,"cv_accession":null,"name":"a","value":null},null,"bad"]"#
        ),
        "{out}"
    );

    let mut empty_run = MzTab::default();
    empty_run
        .metadata
        .ms_run
        .get_or_insert_default(MsRunId::new(1).expect("nz"));
    empty_run
        .metadata
        .assay
        .insert(AssayId::new(1).expect("nz"), Assay::default());
    empty_run.metadata.study_variable.insert(
        StudyVariableId::new(1).expect("nz"),
        StudyVariable::default(),
    );
    let empty_json = json::to_string(&empty_run).expect("writable");
    assert!(empty_json.contains(r#""ms_run":null"#), "{empty_json}");
    assert!(empty_json.contains(r#""assay":null"#), "{empty_json}");
    assert!(
        empty_json.contains(r#""study_variable":null"#),
        "{empty_json}"
    );
}

#[test]
fn json_writer_emits_assay_for_each_single_field() {
    use mztab_m::{Assay, AssayId, Cell, Ix, MsRunId, Param, ProtocolId, SampleId, Text};

    let assay_cases: [(&str, Assay<'_>); 7] = [
        (
            "name",
            Assay {
                name: Some(Cell::Value(Text::new("a").expect("text"))),
                ..Assay::default()
            },
        ),
        ("custom", {
            let mut assay = Assay::default();
            assay.custom.insert(
                Ix::new(1).expect("nz"),
                Cell::Value(vec![Cell::Value(Param::parse("[, , c, ]").expect("param"))]),
            );
            assay
        }),
        (
            "external_uri",
            Assay {
                external_uri: Some(Cell::Value(Text::new("https://example.org").expect("text"))),
                ..Assay::default()
            },
        ),
        (
            "sample_ref",
            Assay {
                sample_ref: Some(Cell::Value(SampleId::new(1).expect("nz"))),
                ..Assay::default()
            },
        ),
        (
            "ms_run_ref",
            Assay {
                ms_run_ref: Some(Cell::Value(vec![Cell::Value(MsRunId::new(1).expect("nz"))])),
                ..Assay::default()
            },
        ),
        (
            "protocol_refs",
            Assay {
                protocol_refs: Some(Cell::Value(vec![Cell::Value(
                    ProtocolId::new(1).expect("nz"),
                )])),
                ..Assay::default()
            },
        ),
        (
            "parameters",
            Assay {
                parameters: Some(Cell::Value(vec![Cell::Value(
                    Param::parse("[, , p, ]").expect("param"),
                )])),
                ..Assay::default()
            },
        ),
    ];

    for (label, assay) in assay_cases {
        let mut m = MzTab::default();
        m.metadata.assay.insert(AssayId::new(1).expect("nz"), assay);
        let out = json::to_string(&m).expect("writable");
        assert!(out.contains(r#""assay":[{"id":1"#), "{label}: {out}");
    }
}

#[test]
fn json_writer_emits_study_variable_for_each_single_field() {
    use mztab_m::{AssayId, Cell, MsRunId, Param, StudyVariable, StudyVariableId, Text};

    let sv_cases: [(&str, StudyVariable<'_>); 7] = [
        (
            "name",
            StudyVariable {
                name: Some(Cell::Value(Text::new("sv").expect("text"))),
                ..StudyVariable::default()
            },
        ),
        (
            "assay_refs",
            StudyVariable {
                assay_refs: Some(Cell::Value(vec![Cell::Value(AssayId::new(1).expect("nz"))])),
                ..StudyVariable::default()
            },
        ),
        (
            "ms_run_refs",
            StudyVariable {
                ms_run_refs: Some(Cell::Value(vec![Cell::Value(MsRunId::new(1).expect("nz"))])),
                ..StudyVariable::default()
            },
        ),
        (
            "description",
            StudyVariable {
                description: Some(Cell::Value(Text::new("desc").expect("text"))),
                ..StudyVariable::default()
            },
        ),
        (
            "average_function",
            StudyVariable {
                average_function: Some(Cell::Value(Param::parse("[, , avg, ]").expect("param"))),
                ..StudyVariable::default()
            },
        ),
        (
            "variation_function",
            StudyVariable {
                variation_function: Some(Cell::Value(Param::parse("[, , var, ]").expect("param"))),
                ..StudyVariable::default()
            },
        ),
        (
            "factors",
            StudyVariable {
                factors: Some(Cell::Value(vec![Cell::Value(
                    Param::parse("[, , fac, ]").expect("param"),
                )])),
                ..StudyVariable::default()
            },
        ),
    ];

    for (label, sv) in sv_cases {
        let mut m = MzTab::default();
        m.metadata
            .study_variable
            .insert(StudyVariableId::new(1).expect("nz"), sv);
        let out = json::to_string(&m).expect("writable");
        assert!(
            out.contains(r#""study_variable":[{"id":1"#),
            "{label}: {out}"
        );
    }
}

#[test]
fn json_writer_enforces_padding_limit_and_invalid_text_rules() {
    use mztab_m::{Cell, Ix, Param, Raw};

    let mut p_ok1 = MzTab::default();
    p_ok1.metadata.custom.insert(
        Ix::new(1).expect("nz"),
        Cell::Value(vec![Cell::Value(Param::parse("[, , a, ]").expect("param"))]),
    );
    p_ok1.metadata.custom.insert(
        Ix::new(1027).expect("nz"),
        Cell::Value(vec![Cell::Value(Param::parse("[, , b, ]").expect("param"))]),
    );
    assert!(
        json::to_string(&p_ok1).is_ok(),
        "valid single-param items skip null padding beyond MAX_PADDING"
    );

    p_ok1.metadata.custom = mztab_m::IndexMap::default();
    p_ok1.metadata.custom.insert(
        Ix::new(1).expect("nz"),
        Cell::Value(vec![Cell::Value(Param::parse("[, , a, ]").expect("param"))]),
    );
    p_ok1
        .metadata
        .custom
        .insert(Ix::new(1026).expect("nz"), Cell::Invalid(Raw::new("bad")));
    assert!(
        json::to_string(&p_ok1).is_ok(),
        "param at 1 advances len to 1 so 1026 needs 1024 nulls"
    );

    p_ok1.metadata.custom = mztab_m::IndexMap::default();
    p_ok1
        .metadata
        .custom
        .insert(Ix::new(1).expect("nz"), Cell::Invalid(Raw::new("bad1")));
    p_ok1
        .metadata
        .custom
        .insert(Ix::new(1027).expect("nz"), Cell::Invalid(Raw::new("bad2")));
    assert_unwritable_eq(&p_ok1, 2, "indices too far apart to place in a JSON array");

    let mut p_zero = MzTab::default();
    p_zero
        .metadata
        .custom
        .insert(Ix::new(1).expect("nz"), Cell::Invalid(Raw::new("bad1")));
    p_zero
        .metadata
        .custom
        .insert(Ix::new(1026).expect("nz"), Cell::Invalid(Raw::new("bad2")));
    let p_zero_json = json::to_string(&p_zero).expect("writable");
    assert!(
        p_zero_json.contains(r#""custom":["bad1",null,"#),
        "invalid at 1 advances len to 1 so 1026 needs 1024 nulls: {p_zero_json}"
    );

    p_zero
        .metadata
        .custom
        .insert(Ix::new(1).expect("nz"), Cell::Invalid(Raw::new("a\tb")));
    assert_unwritable_eq(&p_zero, 1, "raw text with a tab or line break");
}

#[test]
fn json_writer_rejects_invalid_row_cells_and_extra_cells() {
    use mztab_m::{Cell, Header, Raw, SmeColumn, SmfColumn, SmfId, SmfRow, Table};

    let sme_unknown = MzTab {
        sme: Some(Table {
            header: Header {
                columns: vec![
                    Column::Unknown(Raw::new("col\r")),
                    Column::Stable(SmeColumn::SmeId),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    assert_unwritable_eq(&sme_unknown, 1, "column has no JSON form");

    let mut smf_tab = parse(
        "MTD\tassay[1]-external_uri\tfile:///a\n\
         SFH\tSMF_ID\tadduct_ion\tabundance_assay[1]\topt_global_x\n\
         SMF\t1\t[M+H]+\t1.0\tok\n",
    )
    .mztab;
    let row = smf_tab
        .smf
        .as_mut()
        .expect("smf")
        .rows
        .first_mut()
        .expect("row");
    row.adduct_ion = Cell::Invalid(Raw::new("bad\tb"));
    assert_unwritable_eq(&smf_tab, 4, "raw text with a tab or line break");

    let row = smf_tab
        .smf
        .as_mut()
        .expect("smf")
        .rows
        .first_mut()
        .expect("row");
    row.adduct_ion = Cell::Null;
    row.abundance = vec![Cell::Invalid(Raw::new("bad\tnum"))];
    assert_unwritable_eq(&smf_tab, 4, "raw text with a tab or line break");

    let row = smf_tab
        .smf
        .as_mut()
        .expect("smf")
        .rows
        .first_mut()
        .expect("row");
    row.abundance = vec![];
    row.opt = vec![Cell::Invalid(Raw::new("bad\topt"))];
    assert_unwritable_eq(&smf_tab, 4, "raw text with a tab or line break");

    // Non-last column invalid ending with `\r` is writable; extra cells delay ends-line check.
    let mut ends_check = MzTab {
        smf: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmfColumn::SmfId),
                    Column::Stable(SmfColumn::AdductIon),
                ],
            },
            rows: vec![SmfRow {
                smf_id: Cell::Invalid(Raw::new("1\r")),
                sme_id_refs: Cell::Null,
                sme_id_ref_ambiguity_code: Cell::Null,
                adduct_ion: Cell::Null,
                isotopomer: Cell::Null,
                exp_mass_to_charge: Cell::Null,
                charge: Cell::Null,
                retention_time_in_seconds: Cell::Null,
                retention_time_in_seconds_start: Cell::Null,
                retention_time_in_seconds_end: Cell::Null,
                abundance: vec![],
                opt: vec![],
                unknown: vec![],
                extra: vec![],
            }],
        }),
        ..MzTab::default()
    };
    assert!(
        json::to_string(&ends_check).is_ok(),
        "non-last invalid ending in CR must be writable"
    );

    let r0 = ends_check
        .smf
        .as_mut()
        .expect("smf")
        .rows
        .first_mut()
        .expect("row");
    r0.smf_id = Cell::Value(SmfId(1));
    r0.adduct_ion = Cell::Invalid(Raw::new("x\r"));
    r0.extra = vec![Raw::new("e1\r"), Raw::new("e2")];
    assert_unwritable_eq(
        &ends_check,
        2,
        "row has another number of cells than its header",
    );
}

#[test]
fn json_reader_accepts_empty_table_arrays() {
    let empty_doc = json::parse(
        r#"{"metadata": {"assay": [{"id": 1}], "study_variable": [{"id": 1}], "id_confidence_measure": [{"id": 1}]}, "smallMoleculeSummary": [], "smallMoleculeEvidence": []}"#,
    );
    assert!(
        empty_doc
            .mztab
            .sml
            .as_ref()
            .is_some_and(|t| t.rows.is_empty())
            && empty_doc
                .mztab
                .sme
                .as_ref()
                .is_some_and(|t| t.rows.is_empty()),
        "empty SML and SME with metadata IDs: {:?}",
        empty_doc.findings
    );
    let empty_bare = json::parse(r#"{"metadata": {}, "smallMoleculeSummary": []}"#);
    assert!(
        empty_bare
            .mztab
            .sml
            .as_ref()
            .is_some_and(|t| t.rows.is_empty()),
        "empty SML without metadata IDs: {:?}",
        empty_bare.findings
    );
}

#[test]
fn json_reader_handles_malformed_metadata_edges() {
    let meta_doc = json::parse(
        r#"{
  "metadata": {
    "mzTab-version": "2.1.0-M",
    "ms_run": [
      {"id": 1, "instrument_ref": 0, "scan_polarity": [5]}
    ],
    "software": [
      {"id": 1, "setting": 42},
      {"id": 2, "setting": [42]}
    ],
    "study_variable": [
      {"id": 1, "name": {"name": 123}},
      {"id": 2, "name": {"name": "sv2"}}
    ],
    "protocol": [
      {"id": 1, "parameters": ["bad\tparam"]},
      {"id": 2, "parameters": ["a|b", {"name": "ok"}, null, "c"]},
      {"id": 3, "parameters": [{}, 5, {"name": "ok", "value": ""}, {"cv_label": "", "cv_accession": "MS:1", "name": "ok"}, {"cv_label": "MS", "cv_accession": "", "name": "ok"}]}
    ],
    "assay": [
      {"id": 1, "ms_run_ref": ["bad\tref"]},
      {"id": 2, "ms_run_ref": ["null"]},
      {"id": 3, "ms_run_ref": ["ms_run[1]|ms_run[2]"]},
      {"id": 4, "ms_run_ref": [null, "ms_run[1]", 0]}
    ],
    "publication": [
      {"id": 1, "publication_items": [null, "pubmed:1", {"type": "pubmed", "accession": "a|b"}, {"type": "pubmed"}]},
      {"id": 2, "publication_items": [null, "bogus:1", {"type": "doi", "accession": ""}]}
    ],
    "colunit-small_molecule": [
      {"column_name": "c", "param": 5},
      {"column_name": "bad\tcol", "param": {"name": "u"}},
      {"column_name": "a=b", "param": {"name": "u"}},
      {"column_name": " col ", "param": {"name": "u"}},
      {"column_name": "null", "param": {"name": "u"}},
      {"column_name": "a\rb", "param": {"name": "u"}}
    ]
  }
}"#,
    );
    assert!(
        meta_doc
            .findings
            .iter()
            .any(|f| f.code == Code::JsonText
                && f.location == pointer("/metadata/assay/1/ms_run_ref/0")),
        "single null ref emits JsonText at item pointer: {:?}",
        meta_doc.findings
    );
    assert!(
        meta_doc.findings.iter().any(|f| f.code == Code::ValueSyntax
            && f.location == pointer("/metadata/publication/1/publication_items/1")),
        "bad pub qualifier emits ValueSyntax: {:?}",
        meta_doc.findings
    );
    assert!(
        meta_doc
            .findings
            .iter()
            .any(|f| f.code == Code::CellWhitespace
                && f.location == pointer("/metadata/colunit-small_molecule/3")),
        "padded colunit column_name emits CellWhitespace: {:?}",
        meta_doc.findings
    );
    assert!(
        meta_doc.mztab.metadata.colunit_small_molecule.len() >= 2,
        "valid + invalid ColUnits collected"
    );

    let sv_group_doc = json::parse(
        r#"{"metadata": {"study_variable_group": [{"id": 1, "study_variable_refs": [null, 1]}], "assay": [{"id": 1, "protocol_refs": [null, 0, "bad"]}], "study_variable": [{"id": 1, "assay_refs": [null, 0, "bad"]}]}}"#,
    );
    assert!(
        json::to_string(&sv_group_doc.mztab).is_ok_and(|s| s.contains("study_variable_refs")),
        "study_variable_group with only study_variable_refs serializes cleanly"
    );
    let sv_group_bad = json::parse(
        r#"{"metadata": {"study_variable_group": [{"id": 1, "study_variable_refs": [null, 0, "bad"]}]}}"#,
    );
    assert!(
        sv_group_bad
            .findings
            .iter()
            .any(|f| f.code == Code::ValueSyntax),
        "bad study_variable_refs emits ValueSyntax: {:?}",
        sv_group_bad.findings
    );
}

#[test]
fn json_reader_formats_zero_refs_and_null_software_settings() {
    use mztab_m::{AssayId, Cell, MsRunId, Raw, StudyVariableGroupId, StudyVariableId};

    let doc = json::parse(
        r#"{
  "metadata": {
    "software": [{"id": 1, "setting": [null, "fast"]}],
    "ms_run": [{"id": 1, "instrument_ref": 0}],
    "assay": [{"id": 1, "sample_ref": 0, "ms_run_ref": [0], "protocol_refs": [0]}],
    "study_variable": [{"id": 1, "assay_refs": [0]}],
    "study_variable_group": [{"id": 1, "study_variable_refs": [0]}]
  }
}"#,
    );
    assert!(
        !doc.findings.iter().any(|f| f.code == Code::JsonShape),
        "null item in software setting must not trigger JsonShape: {:?}",
        doc.findings
    );
    let ms1 = doc
        .mztab
        .metadata
        .ms_run
        .get(MsRunId::new(1).expect("id"))
        .expect("ms_run[1]");
    assert_eq!(
        ms1.instrument_ref,
        Some(Cell::Invalid(Raw::new("instrument[0]"))),
        "instrument_ref 0 formats instrument[0]"
    );
    let a1 = doc
        .mztab
        .metadata
        .assay
        .get(AssayId::new(1).expect("id"))
        .expect("assay[1]");
    assert_eq!(
        a1.sample_ref,
        Some(Cell::Invalid(Raw::new("sample[0]"))),
        "sample_ref 0 formats sample[0]"
    );
    assert_eq!(
        a1.ms_run_ref,
        Some(Cell::Value(vec![Cell::Invalid(Raw::new("ms_run[0]"))])),
        "ms_run_ref [0] formats ms_run[0]"
    );
    assert_eq!(
        a1.protocol_refs,
        Some(Cell::Value(vec![Cell::Invalid(Raw::new("protocol[0]"))])),
        "protocol_refs [0] formats protocol[0]"
    );
    let sv1 = doc
        .mztab
        .metadata
        .study_variable
        .get(StudyVariableId::new(1).expect("id"))
        .expect("sv[1]");
    assert_eq!(
        sv1.assay_refs,
        Some(Cell::Value(vec![Cell::Invalid(Raw::new("assay[0]"))])),
        "assay_refs [0] formats assay[0]"
    );
    let group1 = doc
        .mztab
        .metadata
        .study_variable_group
        .get(StudyVariableGroupId::new(1).expect("id"))
        .expect("svg[1]");
    assert_eq!(
        group1.study_variable_refs,
        Some(Cell::Value(vec![Cell::Invalid(Raw::new(
            "study_variable[0]"
        ))])),
        "study_variable_refs [0] formats study_variable[0]"
    );
}

#[test]
fn json_reader_handles_trailing_cr_and_null_list_boundaries() {
    use mztab_m::{AssayId, Cell, MsRunId};

    let sml_last_res_rows = json::parse(
        r#"{
  "metadata": {
    "protocol": [
      {"id": 1, "parameters": ["[,,a,]", "[,,b,]"]},
      {"id": 2, "parameters": ["ok\r", "[,,ok,]"]},
      {"id": 3, "parameters": ["[,,ok,]", "bad\r"]},
      {"id": 4, "parameters": ["null", {"name": "ok"}]},
      {"id": 5, "parameters": ["[,,a", "b,]"]},
      {"id": 6, "parameters": ["a|b", {"name": "c"}, null]}
    ],
    "assay": [
      {"id": 1, "ms_run_ref": ["ms_run[1]\r", "ms_run[2]"]},
      {"id": 2, "ms_run_ref": ["ms_run[1]", "ms_run[2]\r"]},
      {"id": 3, "ms_run_ref": ["null", "ms_run[1]"]}
    ]
  },
  "smallMoleculeSummary": [
    {"sml_id": 1, "chemical_formula": ["null", "H2O"]},
    {"sml_id": 2, "adduct_ions": ["[M+H]1+\r", "[M+Na]1+"]},
    {"sml_id": 3, "adduct_ions": ["[M+H]1+", "[M+Na]1+\r"]}
  ]
}"#,
    );
    let m2 = &sml_last_res_rows.mztab.metadata;
    assert!(
        sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/metadata/protocol/2/parameters/1")
        }) && !sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/metadata/protocol/1/parameters/0")
        }),
        "protocol trailing CR only rejected on last item: {:?}",
        sml_last_res_rows.findings
    );
    assert!(
        !sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/metadata/protocol/3/parameters/0")
        }),
        "multi-item null in parameters must not trigger JsonText: {:?}",
        sml_last_res_rows.findings
    );
    let p4 = m2
        .protocol
        .get(mztab_m::ProtocolId::new(5).expect("id"))
        .and_then(|p| p.parameters.as_ref())
        .and_then(|c| c.value())
        .expect("p5 params");
    assert_eq!(p4.len(), 1, "unclosed bracket across params joins cleanly");
    let p6 = m2
        .protocol
        .get(mztab_m::ProtocolId::new(6).expect("id"))
        .and_then(|p| p.parameters.as_ref())
        .and_then(|c| c.value())
        .expect("p6 params");
    assert_eq!(
        p6.len(),
        4,
        "joined pipe params include all 3 elements split cleanly: {p6:?}"
    );
    assert!(
        sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/metadata/assay/1/ms_run_ref/1")
        }) && !sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/metadata/assay/0/ms_run_ref/0")
        }),
        "assay refs trailing CR only rejected on last item: {:?}",
        sml_last_res_rows.findings
    );
    let a3 = m2
        .assay
        .get(AssayId::new(3).expect("id"))
        .and_then(|a| a.ms_run_ref.as_ref())
        .and_then(|c| c.value())
        .expect("a3 refs");
    assert_eq!(
        a3,
        &vec![Cell::Null, Cell::Value(MsRunId::new(1).expect("id"))],
        "multi-item null in ms_run_ref parses as Cell::Null"
    );
    assert!(
        sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/smallMoleculeSummary/2/adduct_ions")
        }) && !sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/smallMoleculeSummary/1/adduct_ions")
        }) && !sml_last_res_rows.findings.iter().any(|f| {
            f.code == Code::JsonText
                && f.location == pointer("/smallMoleculeSummary/0/chemical_formula/0")
        }),
        "row list boundary CR and multi-item null checks: {:?}",
        sml_last_res_rows.findings
    );
}

#[test]
fn json_reader_handles_sme_spectra_ref_cr_and_null_text() {
    let sme_cr_doc = json::parse(
        r#"{
  "smallMoleculeEvidence": [
    {"sme_id": 1, "spectra_ref": [{"ms_run": 1, "reference": "scan=1\r"}, {"ms_run": 1, "reference": "scan=2"}]},
    {"sme_id": 2, "spectra_ref": [{"ms_run": 1, "reference": "scan=1"}, {"ms_run": 1, "reference": "scan=2\r"}]},
    {"sme_id": 3, "spectra_ref": [{"ms_run": 1, "reference": "null"}]}
  ]
}"#,
    );
    assert!(
        sme_cr_doc.findings.iter().any(|f| {
            f.code == Code::JsonText
                && f.location == pointer("/smallMoleculeEvidence/1/spectra_ref")
        }) && !sme_cr_doc.findings.iter().any(|f| {
            f.code == Code::JsonText
                && f.location == pointer("/smallMoleculeEvidence/0/spectra_ref")
        }) && !sme_cr_doc.findings.iter().any(|f| {
            f.code == Code::TextCell
                && f.location == pointer("/smallMoleculeEvidence/2/spectra_ref/0")
        }),
        "spectra_ref trailing CR and valid null reference checks: {:?}",
        sme_cr_doc.findings
    );
    let sme_null_refs = sme_cr_doc
        .mztab
        .sme
        .as_ref()
        .expect("sme")
        .rows
        .iter()
        .find(|row| row.sme_id.value().is_some_and(|id| id.0 == 3))
        .expect("sme_id 3 row")
        .spectra_ref
        .value()
        .expect("refs");
    assert_eq!(
        sme_null_refs
            .first()
            .expect("first spectra ref")
            .value()
            .expect("spectra ref")
            .reference
            .as_ref()
            .map(mztab_m::PartText::as_str),
        Some("null"),
        "ms_run[1]:null parses with PartText(\"null\")"
    );

    let join_and_cr = json::parse(
        r#"{
  "metadata": {
    "protocol": [{"id": 7, "parameters": ["[,,a", "b"]}]
  },
  "smallMoleculeSummary": [
    {"sml_id": 1, "adduct_ions": ["[M+H]1+\r", "[M+Na]1+"]}
  ]
}"#,
    );
    let p7 = join_and_cr
        .mztab
        .metadata
        .protocol
        .get(mztab_m::ProtocolId::new(7).expect("id"))
        .and_then(|p| p.parameters.as_ref())
        .and_then(|c| c.value())
        .expect("p7 params");
    assert_eq!(p7.len(), 1, "unclosed param across last item joins: {p7:?}");
    assert!(
        join_and_cr.findings.iter().any(|f| {
            f.code == Code::TextCell
                && f.location == pointer("/smallMoleculeSummary/0/adduct_ions/0")
        }) && join_and_cr
            .mztab
            .sml
            .expect("sml")
            .rows
            .first()
            .expect("row 0")
            .adduct_ions
            .value()
            .is_some(),
        "non-last item trailing CR in last column keeps row with TextCell: {:?}",
        join_and_cr.findings
    );
}

#[test]
fn json_table_slots_populate_abundance_opt_and_unknown_cells() {
    use mztab_m::{Cell, Raw};

    let empty = json::parse(r#"{"smallMoleculeSummary": [{"sml_id": 1}]}"#);
    let sml_zero = empty.mztab.sml.expect("sml");
    let r_zero = sml_zero.rows.first().expect("row");
    assert!(r_zero.abundance.is_empty(), "no abundance slots");
    assert!(r_zero.opt.is_empty(), "no opt slots");
    assert!(r_zero.unknown.is_empty(), "no unknown slots");

    let doc = json::parse(
        r#"{
  "metadata": {"assay": [{"id": 2}]},
  "smallMoleculeSummary": [{
    "sml_id": 1,
    "abundance_assay": [1, 2],
    "abundance_study_variable": [3, 4],
    "opt": [
      {"identifier": "global_a", "value": "1"},
      {"identifier": "global_b", "value": "2"},
      {"identifier": "global_c", "value": "3"},
      {"identifier": "bad_1", "value": "x"},
      {"identifier": "bad_2", "value": "y"}
    ]
  }]
}"#,
    );
    let sml_three = doc.mztab.sml.expect("sml");
    let r_three = sml_three.rows.first().expect("row");
    assert_eq!(
        r_three.abundance.len(),
        3,
        "assay[2] + study_variable[1..=2] produce 3 abundance slots: {:?}",
        r_three.abundance
    );
    assert_eq!(
        r_three
            .abundance
            .get(1)
            .and_then(Cell::value)
            .map(mztab_m::Decimal::as_str),
        Some("3")
    );
    assert_eq!(r_three.opt.len(), 3, "three valid opt columns populated");
    assert_eq!(
        r_three.unknown,
        vec![Raw::new("2"), Raw::new("x"), Raw::new("y")],
        "excess abundance item and two invalid opt identifiers placed in unknown slots"
    );
}

#[test]
fn json_reader_handles_sml_table_edges() {
    let tables_doc = json::parse(
        r#"{
  "metadata": {
    "assay": [{"id": 2}]
  },
  "smallMoleculeSummary": [
    {
      "sml_id": 1,
      "smf_id_refs": "1|2",
      "chemical_formula": "C6H12O6|C2H6O",
      "theoretical_neutral_mass": "180.0|46.0",
      "best_id_confidence_measure": "[MS, MS:1002890, score, ]",
      "abundance_assay": [1.0, 2.0],
      "opt": [{"identifier": "global$bad", "value": "v"}]
    },
    {
      "sml_id": 2,
      "smf_id_refs": [1, null],
      "opt": [{"identifier": "global$bad", "value": 99}]
    },
    {
      "sml_id": 3,
      "abundance_assay": [1.0, {}],
      "opt": [{"identifier": "global$bad", "value": {}}]
    },
    {
      "sml_id": 4,
      "opt": [{"identifier": "global$bad", "value": null}]
    },
    {
      "sml_id": 5,
      "opt": [{"identifier": "global$bad", "value": "bad\topt"}]
    },
    {
      "sml_id": 6,
      "abundance_assay": [1.0, "bad\tdup"]
    },
    {
      "sml_id": 7,
      "database_identifier": ["ok", "bad\tid"]
    },
    {
      "sml_id": 8,
      "theoretical_neutral_mass": [{}]
    }
  ]
}"#,
    );
    assert!(
        tables_doc
            .findings
            .iter()
            .any(|f| f.code == Code::DuplicateColumn
                && f.location == pointer("/smallMoleculeSummary")),
        "duplicate assay ID produces DuplicateColumn on SML: {:?}",
        tables_doc.findings
    );
    assert!(
        tables_doc.findings.iter().any(|f| f.code == Code::JsonText
            && f.location == pointer("/smallMoleculeSummary/5/abundance_assay/1")),
        "DupArray bad char points to item pointer: {:?}",
        tables_doc.findings
    );
    assert!(
        tables_doc.findings.iter().any(|f| f.code == Code::JsonText
            && f.location == pointer("/smallMoleculeSummary/4/opt/0/value")),
        "InvalidOpt bad char points to opt value: {:?}",
        tables_doc.findings
    );
    assert!(
        tables_doc.findings.iter().any(|f| f.code == Code::JsonText
            && f.location == pointer("/smallMoleculeSummary/6/database_identifier")),
        "inner tab in list item discards row at column pointer: {:?}",
        tables_doc.findings
    );
}

#[test]
fn json_reader_handles_smf_table_edges() {
    let tables_doc = json::parse(
        r#"{
  "smallMoleculeFeature": [
    {
      "smf_id": 1,
      "charge": null,
      "sme_id_ref_ambiguity_code": "1",
      "opt": [{"identifier": "global$bad", "value": "x"}]
    },
    {
      "smf_id": 2,
      "sme_id_ref_ambiguity_code": {},
      "opt": [{"identifier": "global$bad", "value": "bad\tsmf"}]
    },
    {
      "smf_id": 3,
      "sme_id_ref_ambiguity_code": 1.5
    },
    {
      "smf_id": 4
    }
  ]
}"#,
    );
    assert!(
        tables_doc.findings.iter().any(
            |f| f.code == Code::UnknownColumn && f.location == pointer("/smallMoleculeFeature")
        ),
        "invalid opt identifier emits UnknownColumn on SMF: {:?}",
        tables_doc.findings
    );
    assert!(
        tables_doc.findings.iter().any(|f| f.code == Code::JsonText
            && f.location == pointer("/smallMoleculeFeature/1/opt/0/value")),
        "bad tab in SMF opt discards row 2 before committing cell findings: {:?}",
        tables_doc.findings
    );
    assert!(
        tables_doc
            .findings
            .iter()
            .any(|f| f.code == Code::ValueSyntax
                && f.location == pointer("/smallMoleculeFeature/2/sme_id_ref_ambiguity_code")),
        "fractional ambiguity code emits ValueSyntax: {:?}",
        tables_doc.findings
    );
    let smf_rows = &tables_doc.mztab.smf.expect("smf").rows;
    assert_eq!(
        smf_rows.len(),
        3,
        "row 2 with inner tab in opt is discarded, keeping rows 1, 3, 4"
    );
    assert_eq!(
        smf_rows.first().expect("smf 0").charge,
        mztab_m::Cell::Null,
        "row 1 null charge parses cleanly"
    );
    assert_eq!(
        smf_rows.first().expect("smf 0").sme_id_ref_ambiguity_code,
        mztab_m::Cell::Value(mztab_m::AmbiguityCode::AmbiguousIdentification),
        "row 1 string ambiguity code \"1\" parses cleanly"
    );
    assert_eq!(
        smf_rows.get(1).and_then(|r| r.smf_id.value().copied()),
        Some(mztab_m::SmfId(3)),
        "row 3 with fractional ambiguity code stays present"
    );
    assert_eq!(
        smf_rows.get(2).and_then(|r| r.smf_id.value().copied()),
        Some(mztab_m::SmfId(4)),
        "row 4 preserved cleanly"
    );
}

#[test]
fn json_reader_preserves_null_param_and_invalid_opt_cells() {
    let tables_doc = json::parse(
        r#"{
  "smallMoleculeSummary": [
    {
      "sml_id": 1,
      "smf_id_refs": "1|2",
      "best_id_confidence_measure": "[MS, MS:1002890, score, ]",
      "opt": [{"identifier": "global$bad", "value": "v"}]
    },
    {
      "sml_id": 2,
      "smf_id_refs": [1, null],
      "opt": [{"identifier": "global$bad", "value": 99}]
    },
    {
      "sml_id": 4,
      "opt": [{"identifier": "global$bad", "value": null}]
    }
  ],
  "smallMoleculeFeature": [
    {"smf_id": 1, "charge": null},
    {"smf_id": 2, "charge": -0.0}
  ]
}"#,
    );
    let sml = tables_doc.mztab.sml.expect("sml");
    let r0 = sml.rows.first().expect("row 0");
    let r1 = sml.rows.get(1).expect("row 1");
    let r2 = sml.rows.get(2).expect("row 2");
    assert_eq!(
        r0.best_id_confidence_measure,
        mztab_m::Cell::Value(mztab_m::Param::parse("[MS, MS:1002890, score, ]").expect("param")),
        "string best_id_confidence_measure parses as Param"
    );
    assert_eq!(
        r1.smf_id_refs,
        mztab_m::Cell::Value(vec![
            mztab_m::Cell::Value(mztab_m::SmfId(1)),
            mztab_m::Cell::Null
        ]),
        "null item in multi-item smf_id_refs keeps Cell::Null"
    );
    assert_eq!(
        r1.unknown,
        vec![mztab_m::Raw::new("99")],
        "number in InvalidOpt preserves decimal lexeme"
    );
    assert_eq!(
        r2.unknown,
        vec![mztab_m::Raw::new("null")],
        "null in InvalidOpt preserves Raw(null)"
    );
    assert!(
        !tables_doc.findings.iter().any(|f| {
            f.code == Code::JsonShape
                && (f.location == pointer("/smallMoleculeSummary/1/smf_id_refs/0")
                    || f.location == pointer("/smallMoleculeSummary/2/opt/0/value")
                    || f.location == pointer("/smallMoleculeFeature/0/charge"))
        }),
        "null list/int/raw cells must not emit JsonShape: {:?}",
        tables_doc.findings
    );
    let smf = tables_doc.mztab.smf.expect("smf");
    assert_eq!(
        smf.rows.first().expect("smf 0").charge,
        mztab_m::Cell::Null,
        "null charge parses as Cell::Null"
    );
    assert_eq!(
        smf.rows.get(1).expect("smf 1").charge,
        mztab_m::Cell::Value(0),
        "negative zero float charge normalizes to 0"
    );
}

#[test]
fn json_reader_handles_sme_spectra_ref_and_opt_edges() {
    let sme_doc = json::parse(
        r#"{
  "smallMoleculeEvidence": [
    {
      "sme_id": 1,
      "id_confidence_measure": [0.9],
      "opt": [{"identifier": "global_ok", "value": "ok"}, {"identifier": "global$bad", "value": "y"}]
    },
    {
      "sme_id": 2,
      "spectra_ref": [
        null,
        "ms_run[1]:scan=1",
        {"ms_run": 1},
        {"ms_run": 1, "reference": " padded "},
        {"ms_run": 0, "reference": "ref"},
        {"ms_run": 0}
      ]
    },
    {
      "sme_id": 3,
      "spectra_ref": [{"ms_run": 1, "reference": "bad\tref"}]
    },
    {
      "sme_id": 4,
      "opt": [{"identifier": "global$bad", "value": "bad\tsme"}]
    }
  ]
}"#,
    );
    assert!(
        sme_doc
            .findings
            .iter()
            .any(|f| f.code == Code::CellWhitespace
                && f.location == pointer("/smallMoleculeEvidence/1/spectra_ref/3")),
        "padded spectra_ref reference reports CellWhitespace: {:?}",
        sme_doc.findings
    );
    assert!(
        sme_doc.findings.iter().any(|f| f.code == Code::JsonText
            && f.location == pointer("/smallMoleculeEvidence/2/spectra_ref")),
        "tab in spectra_ref reference discards row: {:?}",
        sme_doc.findings
    );
    assert!(
        sme_doc.findings.iter().any(|f| f.code == Code::JsonText
            && f.location == pointer("/smallMoleculeEvidence/3/opt/0/value")),
        "tab in InvalidOpt discards row: {:?}",
        sme_doc.findings
    );
    let sme = sme_doc.mztab.sme.expect("sme");
    let refs = sme
        .rows
        .get(1)
        .expect("sme 1")
        .spectra_ref
        .value()
        .expect("spectra_ref");
    assert_eq!(
        refs.first().expect("item 0"),
        &mztab_m::Cell::Null,
        "null spectra_ref item becomes Cell::Null"
    );
    assert!(
        refs.get(1).expect("item 1").value().is_some(),
        "string spectra_ref item parses cleanly"
    );
}

#[test]
fn json_opt_column_grammar_and_direct_writer_edges() {
    let doc = json::parse(
        r#"{
  "metadata": {
    "mzTab-version": "2.1.0-M",
    "mzTab-ID": "OPT-1"
  },
  "smallMoleculeSummary": [
    {
      "sml_id": 1,
      "opt": [
        {"identifier": "global_null", "param": null, "value": "ok"},
        {"identifier": "assay[1]_A-z:0[1]", "param": null, "value": "ok"},
        {"identifier": "global_bad$char", "param": null, "value": "bad"},
        {"identifier": "global_a b", "param": null, "value": "bad"},
        {"identifier": "global_", "param": null, "value": "empty"}
      ]
    }
  ]
}"#,
    );
    assert_eq!(
        doc.findings
            .iter()
            .filter(|f| f.code == Code::UnknownColumn)
            .count(),
        3,
        "three invalid opt_ identifiers report UnknownColumn: {:?}",
        doc.findings
    );
    let cols = &doc.mztab.sml.expect("sml").header.columns;
    assert!(
        cols.iter()
            .any(|c| matches!(c, Column::Opt(o) if o.name.as_str() == "null")),
        "global_null becomes OptColumn"
    );
    assert!(
        cols.iter()
            .any(|c| matches!(c, Column::Opt(o) if o.name.as_str() == "A-z:0[1]")),
        "allowed characters become OptColumn"
    );

    // Tab characters inside `abundance_assay` and a valid `opt` entry emit JsonText at exact pointer.
    let bad_arr =
        json::parse(r#"{"smallMoleculeSummary": [{"sml_id": 1, "abundance_assay": ["1\t2"]}]}"#);
    assert!(
        bad_arr.findings.iter().any(|f| {
            f.code == Code::JsonText
                && f.location == pointer("/smallMoleculeSummary/0/abundance_assay/0")
        }),
        "tab in abundance_assay reports JsonText at /0/abundance_assay/0: {:?}",
        bad_arr.findings
    );
    let bad_opt_val = json::parse(
        r#"{"smallMoleculeSummary": [{"sml_id": 1, "opt": [{"identifier": "global_note", "value": "a\tb"}]}]}"#,
    );
    assert!(
        bad_opt_val.findings.iter().any(|f| {
            f.code == Code::JsonText && f.location == pointer("/smallMoleculeSummary/0/opt/0/value")
        }),
        "tab in opt value reports JsonText at /0/opt/0/value: {:?}",
        bad_opt_val.findings
    );

    // Description-only sample stays active during direct JSON metadata writing.
    let desc_sample = parse("MTD\tsample[1]-description\tonly desc\n").mztab;
    let desc_json = json::to_string(&desc_sample).expect("writable");
    assert!(
        desc_json.contains(r#""description":"only desc""#),
        "description-only sample serialized: {desc_json}"
    );

    // String-carried ambiguity code parses cleanly without falling into shape error.
    let amb = json::parse(
        r#"{"smallMoleculeFeature": [{"smf_id": 1, "sme_id_ref_ambiguity_code": "2"}]}"#,
    );
    assert!(
        amb.findings.is_empty(),
        "string ambiguity code parses cleanly: {:?}",
        amb.findings
    );
    assert_eq!(
        amb.mztab
            .smf
            .and_then(|t| t.rows.into_iter().next())
            .and_then(|r| r.sme_id_ref_ambiguity_code.value().map(ToString::to_string))
            .as_deref(),
        Some("2"),
        "string ambiguity code value preserved"
    );
}

#[test]
fn json_single_item_lists_and_colunit_spectra() {
    // Single-item arrays [null], [""], ["   "], [" null "] emit JsonText and stay writable.
    let bad_lists = json::parse(
        r#"{
  "metadata": {
    "publication": [{"id": 1, "publication_items": ["   "]}],
    "sample_processing": [{"id": 1, "sample_processing": [" null "]}],
    "assay": [{"id": 1, "name": "a", "ms_run_ref": [null]}]
  },
  "smallMoleculeSummary": [
    {"sml_id": 1, "smf_id_refs": [null], "chemical_formula": [""], "smiles": ["   "], "inchi": [" null "]}
  ],
  "smallMoleculeEvidence": [
    {"sme_id": 1, "spectra_ref": [null]}
  ]
}"#,
    );
    for ptr in [
        "/metadata/publication/0/publication_items/0",
        "/metadata/sample_processing/0/sample_processing/0",
        "/metadata/assay/0/ms_run_ref/0",
        "/smallMoleculeSummary/0/smf_id_refs/0",
        "/smallMoleculeSummary/0/chemical_formula/0",
        "/smallMoleculeSummary/0/smiles/0",
        "/smallMoleculeSummary/0/inchi/0",
        "/smallMoleculeEvidence/0/spectra_ref/0",
    ] {
        assert!(
            bad_lists
                .findings
                .iter()
                .any(|f| f.code == Code::JsonText && f.location == pointer(ptr)),
            "expected JsonText at {ptr}: {:?}",
            bad_lists.findings
        );
    }

    // colunit "null" column emits TextCell, trailing space emits CellWhitespace.
    let colunit = json::parse(
        r#"{
  "metadata": {
    "colunit-small_molecule": [
      {"column_name": "null", "param": {"name": "u"}},
      {"column_name": "mass ", "param": {"name": "u"}}
    ]
  }
}"#,
    );
    assert!(
        colunit.findings.iter().any(|f| {
            f.code == Code::TextCell && f.location == pointer("/metadata/colunit-small_molecule/0")
        }),
        "colunit null column emits TextCell: {:?}",
        colunit.findings
    );
    assert!(
        colunit.findings.iter().any(|f| {
            f.code == Code::CellWhitespace
                && f.location == pointer("/metadata/colunit-small_molecule/1")
        }),
        "colunit trailing space emits CellWhitespace: {:?}",
        colunit.findings
    );
}

#[test]
fn json_spectra_ref_spaces_and_number_in_string_fields() {
    // spectra_ref object preserves leading space in reference, trims trailing space.
    let sr = json::parse(
        r#"{
  "smallMoleculeEvidence": [
    {"sme_id": 1, "spectra_ref": [{"ms_run": 1, "reference": " scan=1"}]}
  ]
}"#,
    );
    let sr_ref = sr
        .mztab
        .sme
        .as_ref()
        .expect("sme")
        .rows
        .first()
        .expect("row")
        .spectra_ref
        .value()
        .expect("refs")
        .first()
        .expect("item")
        .value()
        .expect("sr")
        .reference
        .as_ref()
        .map(mztab_m::PartText::as_str);
    assert_eq!(
        sr_ref,
        Some(" scan=1"),
        "leading space after colon is preserved: {:?}",
        sr.findings
    );

    // Value::Number rejected on strictly string JSCH fields with JsonShape.
    let num_in_str = json::parse(
        r#"{
  "metadata": {"title": 42},
  "smallMoleculeSummary": [{"sml_id": 1, "database_identifier": [1, "x"]}],
  "smallMoleculeFeature": [{"smf_id": 1, "adduct_ion": 9}]
}"#,
    );
    for ptr in [
        "/metadata/title",
        "/smallMoleculeSummary/0/database_identifier/0",
        "/smallMoleculeFeature/0/adduct_ion",
    ] {
        assert!(
            num_in_str
                .findings
                .iter()
                .any(|f| f.code == Code::JsonShape && f.location == pointer(ptr)),
            "expected JsonShape for number in string field at {ptr}: {:?}",
            num_in_str.findings
        );
    }
}

#[test]
fn json_nested_unknown_keys_prefixes_and_dup_opt_rejected() {
    // Nested JSCH unknown keys, metadata/row prefix mismatches, duplicate row opt identifier, ID collision.
    let doc = json::parse(
        r#"{
  "metadata": {
    "prefix": "BAD",
    "quantification_method": {"name": "q", "extra_p": 1},
    "publication": [{"id": 1, "publication_items": [{"type": "doi", "accession": "10.1/x", "extra_pub": 1}]}],
    "assay": [{"id": 2, "name": "two"}, {"id": 0, "name": "bad_id"}],
    "colunit-small_molecule": [{"column_name": "x", "param": {"name": "u"}, "extra_cu": 1}]
  },
  "smallMoleculeSummary": [
    {
      "prefix": "WRONG",
      "header_prefix": "WRONGH",
      "sml_id": 1,
      "opt": [
        {"identifier": "global_a", "value": "1", "extra_opt": 1},
        {"identifier": "global_a", "value": "2"}
      ]
    }
  ],
  "smallMoleculeEvidence": [
    {"sme_id": 1, "spectra_ref": [{"ms_run": 1, "reference": "scan=1", "extra_sr": 1}]}
  ]
}"#,
    );
    for ptr in [
        "/metadata/prefix",
        "/smallMoleculeSummary/0/prefix",
        "/smallMoleculeSummary/0/header_prefix",
        "/smallMoleculeSummary/0/opt/1/identifier",
    ] {
        assert!(
            doc.findings
                .iter()
                .any(|f| f.code == Code::JsonShape && f.location == pointer(ptr)),
            "expected JsonShape at {ptr}: {:?}",
            doc.findings
        );
    }
    for ptr in [
        "/metadata/quantification_method/extra_p",
        "/metadata/publication/0/publication_items/0/extra_pub",
        "/metadata/colunit-small_molecule/0/extra_cu",
        "/smallMoleculeSummary/0/opt/0/extra_opt",
        "/smallMoleculeEvidence/0/spectra_ref/0/extra_sr",
    ] {
        assert!(
            doc.findings
                .iter()
                .any(|f| f.code == Code::JsonUnknownKey && f.location == pointer(ptr)),
            "expected JsonUnknownKey at {ptr}: {:?}",
            doc.findings
        );
    }
    assert!(
        doc.mztab.metadata.assay.len() == 2,
        "invalid id fallback must not collide with explicit id 2"
    );
}

#[test]
fn json_bom_zero_exponent_and_write_latch_edges() {
    // BOM offset parity in parse_bytes.
    let bom_err = json::parse_bytes(b"\xef\xbb\xbf\xff");
    let utf8 = bom_err
        .findings
        .iter()
        .find(|f| f.code == Code::Utf8)
        .expect("Utf8 finding");
    assert_eq!(
        utf8.location,
        Location::text(1, 1),
        "BOM stripped before Utf8 column"
    );

    // Zero mantissa with huge exponent stays 0/-0 even on i64 exponent overflow.
    let zero_exp = json::parse(
        r#"{"smallMoleculeFeature":[{"smf_id":1,"exp_mass_to_charge":0.0e99999999999999999999,"retention_time_in_seconds":-0.0e99999999999999999999}]}"#,
    );
    let smf_row = zero_exp
        .mztab
        .smf
        .as_ref()
        .expect("smf")
        .rows
        .first()
        .expect("row");
    assert_eq!(
        smf_row
            .exp_mass_to_charge
            .value()
            .map(mztab_m::Decimal::as_str),
        Some("0")
    );
    assert_eq!(
        smf_row
            .retention_time_in_seconds
            .value()
            .map(mztab_m::Decimal::as_str),
        Some("-0")
    );

    // Verify JsonWriter propagates formatting failure at every write boundary.
    let small = parse(concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "MTD\tquantification_method\t[MS, MS:1, q, ]\n",
        "MTD\tassay[1]\ta\n",
        "MTD\tassay[1]-ms_run_ref\tms_run[1]\n",
        "SMH\tSML_ID\topt_global_note\n",
        "SML\t1\tv\n",
        "SEH\tSME_ID\tspectra_ref\n",
        "SME\t1\tms_run[1]:scan=1\n",
    ))
    .mztab;
    for n in 0.. {
        let mut failing = FailAfter(n);
        if json::write(&small, &mut failing).is_ok() {
            assert!(n > 0);
            break;
        }
    }
}

#[test]
fn json_writer_covers_invalid_colunit_smf_abundance_and_raw_errors() {
    use mztab_m::{
        AbundanceColumn, Cell, Header, Raw, SmfColumn, SmfId, SmfRow, StudyVariableId, Table,
    };

    let mut invalid_cu = MzTab::default();
    invalid_cu
        .metadata
        .colunit_small_molecule
        .push(Cell::Invalid(Raw::new("bad_cu")));
    let cu_json = json::to_string(&invalid_cu).expect("invalid colunit raw string serializes");
    assert!(
        cu_json.contains(r#""colunit-small_molecule":["bad_cu"]"#),
        "{cu_json}"
    );

    let bad_smf_col = MzTab {
        smf: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmfColumn::SmfId),
                    Column::Abundance(AbundanceColumn::StudyVariable(
                        StudyVariableId::new(1).expect("nz"),
                    )),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    assert_model_unwritable(&bad_smf_col);

    let mut bad_meta_key = MzTab::default();
    bad_meta_key
        .metadata
        .unknown
        .push((Raw::new("a\tb"), Raw::new("v")));
    let mut bad_meta_val = MzTab::default();
    bad_meta_val
        .metadata
        .unknown
        .push((Raw::new("k"), Raw::new("a\tb")));
    let bad_hdr_raw = MzTab {
        smf: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmfColumn::SmfId),
                    Column::Unknown(Raw::new("a\tb")),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    let bad_extra_raw = MzTab {
        smf: Some(Table {
            header: Header {
                columns: vec![Column::Stable(SmfColumn::SmfId)],
            },
            rows: vec![SmfRow {
                smf_id: Cell::Value(SmfId(1)),
                sme_id_refs: Cell::Null,
                sme_id_ref_ambiguity_code: Cell::Null,
                adduct_ion: Cell::Null,
                isotopomer: Cell::Null,
                exp_mass_to_charge: Cell::Null,
                charge: Cell::Null,
                retention_time_in_seconds: Cell::Null,
                retention_time_in_seconds_start: Cell::Null,
                retention_time_in_seconds_end: Cell::Null,
                abundance: vec![],
                opt: vec![],
                unknown: vec![],
                extra: vec![Raw::new("x\ty")],
            }],
        }),
        ..MzTab::default()
    };
    for bad in [&bad_meta_key, &bad_meta_val, &bad_hdr_raw, &bad_extra_raw] {
        assert!(
            matches!(
                json::to_string(bad),
                Err(mztab_m::WriteError::Unwritable {
                    reason: "raw text with a tab or line break",
                    ..
                })
            ),
            "expected tab/line-break Unwritable error for {bad:?}"
        );
    }
}

#[test]
fn json_bad_row_strings_emit_json_text_in_typed_cells() {
    let inputs = [
        r#"{"smallMoleculeSummary":[{"sml_id":1,"best_id_confidence_measure":"a\tb"}]}"#,
        r#"{"smallMoleculeSummary":[{"sml_id":1,"smf_id_refs":"a\tb"}]}"#,
        r#"{"smallMoleculeFeature":[{"smf_id":1,"sme_id_ref_ambiguity_code":"a\tb"}]}"#,
        r#"{"smallMoleculeFeature":[{"smf_id":1,"charge":"a\tb"}]}"#,
    ];
    for input in inputs {
        let parsed = json::parse(input);
        assert!(
            parsed.findings.iter().any(|f| f.code == Code::JsonText),
            "{input}: expected JsonText in {:?}",
            parsed.findings
        );
    }
    let bad_charge = json::parse(r#"{"smallMoleculeFeature":[{"smf_id":1,"charge":true}]}"#);
    assert!(
        bad_charge
            .findings
            .iter()
            .any(|f| f.code == Code::JsonShape),
        "expected JsonShape in {:?}",
        bad_charge.findings
    );

    let str_decimal_list = json::parse(
        r#"{"smallMoleculeSummary":[{"sml_id":1,"theoretical_neutral_mass":["100.5"]}]}"#,
    );
    assert!(
        str_decimal_list.findings.is_empty(),
        "string element in decimal list decodes cleanly: {:?}",
        str_decimal_list.findings
    );
    let masses = str_decimal_list
        .mztab
        .sml
        .as_ref()
        .and_then(|t| t.rows.first())
        .and_then(|r| r.theoretical_neutral_mass.value())
        .expect("mass list");
    assert_eq!(
        masses
            .iter()
            .map(|c| c.value().map(mztab_m::Decimal::as_str))
            .collect::<Vec<_>>(),
        [Some("100.5")]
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
            matches!(json::to_string(&doc), Err(WriteError::Unwritable { .. })),
            "expected Unwritable for {bad:?}"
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
