#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{Code, SourceLayout, json, parse};

use super::{codes, names, pointer};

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
fn json_spectra_ref_spaces_and_number_in_string_fields() {
    // Leading whitespace after `:` in spectra_ref is rejected as ValueSyntax, matching TSV.
    let sr = json::parse(
        r#"{
  "smallMoleculeEvidence": [
    {"sme_id": 1, "spectra_ref": [{"ms_run": 1, "reference": " scan=1"}]}
  ]
}"#,
    );
    assert!(
        sr.findings.iter().any(|f| f.code == Code::ValueSyntax
            && f.location == pointer("/smallMoleculeEvidence/0/spectra_ref/0")),
        "leading space after colon triggers ValueSyntax: {:?}",
        sr.findings
    );
    let sr_item = sr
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
        .expect("item");
    assert_eq!(
        sr_item.invalid().map(mztab_m::Raw::as_str),
        Some("ms_run[1]: scan=1")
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
fn table_row_duplicates_escaped_opts_and_cell_edges() {
    let input = r#"{
        "metadata": {"assay": [{"id": 2}]},
        "smallMoleculeSummary": [
            {},
            {"sml_id": true, "abundance_assay": null, "opt": []},
            {
                "sml_id": 1,
                "prefix": "SML", "prefix": "SML",
                "abundance_assay": [1, 1e2],
                "abundance_assay": [],
                "abundance_assay": [2, 3],
                "opt": [
                    {"identifier": "global_a\u0062", "value": "1"},
                    {"identifier": "bad\u0020id", "value": "v\u0021"},
                    {"value": {"identifier": "nested"}, "identifier": "global_ok"},
                    {"identifier": 123, "identifier": "ignored"}
                ],
                "opt": [{"identifier": "global_dup", "value": "2"}],
                "extra": [[1]], "extra": 2
            },
            {"sml_id": 2, "theoretical_neutral_mass": ["1\t2"]}
        ],
        "smallMoleculeEvidence": [
            {"sme_id": 1, "spectra_ref": ["ms_run[1]:a\tb"]},
            {"sme_id": 2, "spectra_ref": [123]}
        ]
    }"#;
    let parsed = json::parse(input);
    let cols = names(&parsed.mztab, "SMH");
    assert!(
        cols.contains(&"opt_global_ab".to_owned())
            && cols.contains(&"opt_global_ok".to_owned())
            && cols.contains(&"opt_global_dup".to_owned()),
        "opt columns inferred: {cols:?}"
    );
    assert!(
        !cols.contains(&"opt_ignored".to_owned()) && !cols.contains(&"opt_nested".to_owned()),
        "nested/second opt identifier ignored: {cols:?}"
    );
    assert!(
        parsed
            .findings
            .iter()
            .filter(|f| f.code == Code::JsonShape)
            .count()
            >= 5,
        "duplicate row keys reported as JsonShape: {:?}",
        parsed.findings
    );
    assert!(
        parsed.findings.iter().any(|f| {
            f.code == Code::JsonUnknownKey && f.location == pointer("/smallMoleculeSummary/2/extra")
        }),
        "unknown row key reported once: {:?}",
        parsed.findings
    );
    assert!(
        parsed
            .findings
            .iter()
            .filter(|f| f.code == Code::JsonText)
            .count()
            >= 2,
        "tab in decimal list and spectra_ref reported: {:?}",
        parsed.findings
    );
    assert!(
        parsed.findings.iter().any(|f| {
            f.code == Code::JsonShape
                && f.location == pointer("/smallMoleculeEvidence/1/spectra_ref/0")
        }),
        "non-string/object spectra_ref element reported: {:?}",
        parsed.findings
    );
    let row = parsed
        .mztab
        .sml
        .as_ref()
        .and_then(|t| t.rows.get(2))
        .expect("SML row 2");
    assert!(
        row.unknown.iter().any(|r| r.as_str() == "100"),
        "DupArray scientific number normalized: {:?}",
        row.unknown
    );
}
