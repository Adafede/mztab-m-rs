#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{Code, Column, Location, MzTab, SourceLayout, json, parse};

use super::{BASE, FailAfter, METABOSCAPE_HEAD, codes, names, pointer};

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

#[test]
fn the_first_of_a_repeated_parameter_member_is_read() {
    let parsed = json::parse(
        r#"{"metadata": {"quantification_method": {
            "cv_label": "MS", "cv_label": "UO",
            "cv_accession": "MS:1001834", "cv_accession": "UO:0000001",
            "name": "LC-MS label-free quantitation analysis", "name": "length unit",
            "value": "a", "value": "b"}}}"#,
    );
    let tsv = mztab_m::to_string(&parsed.mztab).expect("writable");
    assert_eq!(
        tsv,
        "MTD\tquantification_method\t[MS, MS:1001834, LC-MS label-free quantitation analysis, a]\n"
    );
}

#[test]
fn the_first_of_a_repeated_spectra_reference_member_is_read() {
    let parsed = json::parse(
        r#"{"smallMoleculeEvidence": [{"sme_id": 1, "spectra_ref": [{
            "ms_run": 1, "ms_run": 2,
            "reference": "scan=1", "reference": "scan=2"}]}]}"#,
    );
    let tsv = mztab_m::to_string(&parsed.mztab).expect("writable");
    assert_eq!(tsv, "SEH\tSME_ID\tspectra_ref\nSME\t1\tms_run[1]:scan=1\n");
}

#[test]
fn every_kind_of_repeated_row_member_is_reported_once() {
    let parsed = json::parse(
        r#"{"smallMoleculeSummary": [{
            "prefix": "SML", "prefix": "SML",
            "header_prefix": "SMH", "header_prefix": "SMH",
            "comment": [], "comment": [],
            "sml_id": 1,
            "reliability": "2", "reliability": "3",
            "abundance_assay": [1.0],
            "abundance_study_variable": [1.0], "abundance_study_variable": [2.0],
            "opt": [], "opt": [],
            "made_up": 1, "also_made_up": 2, "made_up": 3}]}"#,
    );
    let repeated: Vec<String> = parsed
        .findings
        .iter()
        .filter(|f| format!("{:?}", f.detail).contains("a member only once"))
        .map(|f| f.location.to_string())
        .collect();
    assert_eq!(
        repeated,
        [
            "/smallMoleculeSummary/0/prefix",
            "/smallMoleculeSummary/0/header_prefix",
            "/smallMoleculeSummary/0/comment",
            "/smallMoleculeSummary/0/reliability",
            "/smallMoleculeSummary/0/abundance_study_variable",
            "/smallMoleculeSummary/0/opt",
            "/smallMoleculeSummary/0/made_up",
        ],
        "{:?}",
        parsed.findings
    );
    let row = parsed.mztab.sml.as_ref().and_then(|t| t.rows.first());
    assert_eq!(
        row.and_then(|r| r.reliability.value())
            .map(ToString::to_string),
        Some(String::from("2")),
        "the first is read"
    );
}

#[test]
fn optional_columns_come_from_the_first_identifier_of_each_opt_entry() {
    let parsed = json::parse(
        r#"{"smallMoleculeSummary": [{
            "sml_id": 1,
            "made_up": [{"identifier": "global_ghost"}],
            "opt": [{"identifier": "global_a", "param": {"name": "n"},
                     "identifier": "global_b", "value": "1"}]}]}"#,
    );
    let columns: Vec<String> = parsed
        .mztab
        .sml
        .iter()
        .flat_map(|t| &t.header.columns)
        .map(ToString::to_string)
        .collect();
    assert_eq!(columns, ["SML_ID", "opt_global_a"], "{:?}", parsed.findings);
}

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

#[test]
fn a_plain_parameter_list_takes_null_and_text_items() {
    let plain = json::parse(
        r#"{"metadata": {"sample_processing": [
            {"id": 1, "sample_processing": [null, "[, , p, ]"]}]}}"#,
    );
    assert!(plain.findings.is_empty(), "{:?}", plain.findings);
    let tsv = mztab_m::to_string(&plain.mztab).expect("writable");
    assert!(
        tsv.contains("MTD\tsample_processing[1]\tnull|[, , p, ]"),
        "{tsv}"
    );
}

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
fn nested_lexer_errors_and_owned_meta_strings() {
    let syntax_cases = [
        r#"{"metadata":{ 1:2}}"#,
        r#"{"metadata":{"a" 1}}"#,
        r#"{"metadata":{"a":1 "b":2}}"#,
        r#"{"metadata":{"title":[1 2]}}"#,
        "{\"metadata\":{\"title\":\"a\\n",
        "{\"metadata\":{\"title\":\"a\\n\u{1}\"}}",
    ];
    for input in syntax_cases {
        assert_eq!(
            codes(&json::parse(input).findings),
            [Code::JsonSyntax],
            "{input:?}"
        );
    }
    assert_eq!(
        codes(&json::parse(r#"{"extra":{"k":[]}}"#).findings),
        [Code::JsonUnknownKey],
        "skip builder object member"
    );

    let owned_meta = json::parse(
        r#"{"metadata":{
            "quantification_method":{"name":"x","value":"x\u0079"},
            "colunit-small_molecule":["SML_ID=\u005bMS, MS:1000040, m/z, \u005d"],
            "assay":[{"id":1,"ms_run_ref":["a|b\tc"]}]
        }}"#,
    );
    let qm = owned_meta
        .mztab
        .metadata
        .quantification_method
        .and_then(|c| c.value().cloned());
    assert!(
        matches!(qm, Some(mztab_m::Param::User { value: Some(ref v), .. }) if v.as_str() == "xy"),
        "escaped param value decoded: {qm:?}"
    );
    assert_eq!(
        owned_meta.mztab.metadata.colunit_small_molecule.len(),
        1,
        "escaped colunit string kept"
    );
    assert_eq!(
        owned_meta
            .findings
            .iter()
            .filter(|f| f.code == Code::JsonText)
            .count(),
        1,
        "combined pipe + tab emits single JsonText: {:?}",
        owned_meta.findings
    );
}

#[test]
fn publication_item_objects_with_unwritable_tsv_chars_emit_json_text_and_stay_writable() {
    let cases = [
        r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"x","publication":[{"id":1,"publication_items":[{"type":"doi","accession":"10.1234/a\nb"}]}]}}"#,
        r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"x","publication":[{"id":1,"publication_items":[{"type":"doi","accession":"10.1234/a\tb"}]}]}}"#,
        r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"x","publication":[{"id":1,"publication_items":[{"type":"doi","accession":"10.1234/a\r"}]}]}}"#,
        r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"x","publication":[{"id":1,"publication_items":[{"type":"doi\n","accession":"10.1234/a"}]}]}}"#,
        r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"x","publication":[{"id":1,"publication_items":[{"type":"doi","accession":"10.1234/a|b\nc"}]}]}}"#,
    ];
    for input in cases {
        let parsed = json::parse(input);
        let json_texts: Vec<_> = parsed
            .findings
            .iter()
            .filter(|f| f.code == Code::JsonText)
            .collect();
        assert_eq!(
            json_texts.len(),
            1,
            "{input}: expected single JsonText, got {:?}",
            parsed.findings
        );
        assert_eq!(
            json_texts.first().map(|f| &f.location),
            Some(&pointer("/metadata/publication/0/publication_items/0")),
            "{input}"
        );
        assert!(
            mztab_m::to_string(&parsed.mztab).is_ok(),
            "{input}: parsed MzTab must remain TSV-writable"
        );
        assert!(
            json::to_string(&parsed.mztab).is_ok(),
            "{input}: parsed MzTab must remain JSON-writable"
        );
    }

    // Trailing CR on a non-last PublicationItem is mid-line before `|` and remains TSV-writable.
    let mid_cr = json::parse(
        r#"{"metadata":{"mzTab-version":"2.1.0-M","mzTab-ID":"x","publication":[{"id":1,"publication_items":[{"type":"doi","accession":"10.1234/a\r"},{"type":"doi","accession":"10.1234/b"}]}]}}"#,
    );
    assert!(
        !mid_cr.findings.iter().any(|f| f.code == Code::JsonText),
        "non-last CR is mid-line, not JsonText: {:?}",
        mid_cr.findings
    );
    assert!(
        mztab_m::to_string(&mid_cr.mztab).is_ok(),
        "non-last CR stays TSV-writable"
    );
}
