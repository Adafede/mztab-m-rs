//! Tests for `Vocabularies`, `parse_param`/`format_param`, and structured `parse_document`/`write_document`.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m_api::{
    DocumentInput, Format, Settings, TableInput, Vocabularies, check_with, format_param,
    parse_document, parse_param, write_document,
};

const MINI_OBO: &str = "format-version: 1.2\n\
data-version: 4.1.195\n\
ontology: ms\n\
\n\
[Term]\n\
id: MS:1000133\n\
name: collision-induced dissociation\n\
synonym: \"CID\" EXACT []\n\
\n\
[Term]\n\
id: MS:1000511\n\
name: ms level\n\
relationship: has_value_type xsd:int\n\
\n\
[Term]\n\
id: MS:1000584\n\
name: mzML format\n\
\n\
[Term]\n\
id: MS:1000776\n\
name: scan number only nativeID format\n\
\n\
[Term]\n\
id: MS:1001844\n\
name: MS1 feature area\n\
\n\
[Term]\n\
id: MS:1002890\n\
name: fragmentation score\n\
\n\
[Term]\n\
id: MS:1002896\n\
name: compound identification confidence level\n\
";

#[test]
fn vocabularies_answer_only_for_what_they_hold() {
    use mztab_m::cv::TermLookup as _;

    let vocab = Vocabularies::parse(&["ontology: ms\n\
\n\
[Term]\n\
id: MS:1000044\n\
name: dissociation method\n\
\n\
[Term]\n\
id: MS:1000133\n\
name: collision-induced dissociation\n\
is_a: MS:1000044 ! dissociation method\n"]);
    assert!(vocab.covers("MS"));
    assert!(!vocab.covers("UO"));
    assert!(vocab.is_descendant("MS:1000133", "MS:1000044"));
    assert!(!vocab.is_descendant("MS:1000044", "MS:1000133"));
}

#[test]
fn vocabularies_reuse_owned_ontology_and_check_synonyms() {
    let vocab = Vocabularies::parse(&[MINI_OBO]);
    assert_eq!(vocab.term_count(), 7);
    assert!(!vocab.is_empty());

    let doc = "\
MTD\tmzTab-version\t2.1.0-M
MTD\tmzTab-profile\tM+S
MTD\tmzTab-ID\tEX-1
MTD\tcv[1]-label\tMS
MTD\tcv[1]-full_name\tPSI-MS
MTD\tcv[1]-version\t4.1.195
MTD\tcv[1]-uri\thttps://purl.obolibrary.org/obo/ms.obo
MTD\tms_run[1]-location\tfile:///a.mzML
MTD\tms_run[1]-format\t[MS, MS:1000584, mzML format, ]
MTD\tms_run[1]-id_format\t[MS, MS:1000776, scan number only nativeID format, ]
MTD\tms_run[1]-fragmentation_method[1]\t[MS, MS:1000133, CID, ]
";
    let findings = check_with(doc.as_bytes(), Format::Tsv, &vocab, &Settings::default());
    assert!(
        !findings.iter().any(|f| f.code == "MZT-X005"),
        "exact synonym CID must be accepted by Vocabularies: {findings:?}"
    );
    let syn_findings = check_with(
        doc.as_bytes(),
        Format::Tsv,
        &vocab,
        &Settings::default().named_layer("syntax").expect("syntax"),
    );
    assert!(syn_findings.iter().all(|f| f.layer == "syntax"));
    assert!(Vocabularies::parse(&[]).is_empty());
}

#[test]
fn param_parse_and_format_roundtrip() {
    let parts = parse_param("[MS, MS:1001477, SpectraST, 1.0]").expect("cv");
    assert_eq!(parts.cv_label.as_deref(), Some("MS"));
    assert_eq!(parts.accession.as_deref(), Some("MS:1001477"));
    assert_eq!(parts.name, "SpectraST");
    assert_eq!(parts.value.as_deref(), Some("1.0"));
    assert_eq!(
        format_param(Some("MS"), Some("MS:1001477"), "SpectraST", Some("1.0")).expect("fmt"),
        "[MS, MS:1001477, SpectraST, 1.0]"
    );
    assert_eq!(
        format_param(None, None, "a, b", Some("v")).expect("user"),
        "[, , \"a, b\", v]"
    );
    assert!(format_param(Some("MS"), None, "bad", None).is_err());
    assert!(format_param(None, Some("MS:1"), "bad", None).is_err());
    assert!(format_param(Some("MS"), Some("MS:1"), "", None).is_err());
    assert!(format_param(None, None, "", None).is_err());
    assert!(parse_param("not a param").is_err());
}

const META: [(&str, &str); 22] = [
    ("mzTab-version", "2.1.0-M"),
    ("mzTab-profile", "M+S+F+E"),
    ("mzTab-ID", "DOC-1"),
    ("cv[1]-label", "MS"),
    ("cv[1]-full_name", "PSI-MS"),
    ("cv[1]-version", "4.1.195"),
    ("cv[1]-uri", "https://purl.obolibrary.org/obo/ms.obo"),
    ("ms_run[1]-location", "file:///a.mzML"),
    ("sample[1]", "S1"),
    ("assay[1]", "A1"),
    ("assay[1]-sample_ref", "sample[1]"),
    ("assay[1]-ms_run_ref", "ms_run[1]"),
    ("study_variable_group[1]", "[, , g, ]"),
    (
        "study_variable_group[1]-type",
        "[MS, MS:1002896, compound identification confidence level, ]",
    ),
    ("study_variable_group[1]-datatype", "xsd:string"),
    (
        "study_variable_group[1]-study_variable_refs",
        "study_variable[1]",
    ),
    ("study_variable[1]", "G1"),
    ("study_variable[1]-assay_refs", "assay[1]"),
    (
        "small_molecule-quantification_unit",
        "[MS, MS:1001844, MS1 feature area, ]",
    ),
    (
        "small_molecule_feature-quantification_unit",
        "[MS, MS:1001844, MS1 feature area, ]",
    ),
    (
        "small_molecule-identification_reliability",
        "[MS, MS:1002896, compound identification confidence level, ]",
    ),
    (
        "id_confidence_measure[1]",
        "[MS, MS:1002890, fragmentation score, ]",
    ),
];

fn sample_input<'a>() -> DocumentInput<'a> {
    let sml = TableInput {
        columns: vec![
            ("SML_ID", vec![Some("1")]),
            ("SMF_ID_REFS", vec![Some("1")]),
            ("database_identifier", vec![Some("cmpd:1")]),
            ("chemical_formula", vec![Some("C6H12O6")]),
            ("smiles", vec![None]),
            ("inchi", vec![None]),
            ("chemical_name", vec![Some("Glucose")]),
            ("uri", vec![None]),
            ("theoretical_neutral_mass", vec![Some("180.0634")]),
            ("adduct_ions", vec![Some("[M+H]1+")]),
            ("reliability", vec![None]),
            (
                "best_id_confidence_measure",
                vec![Some("[MS, MS:1002890, fragmentation score, ]")],
            ),
            ("best_id_confidence_value", vec![Some("0.9")]),
            ("abundance_assay[1]", vec![Some("100.5")]),
            ("abundance_study_variable[1]", vec![Some("100.5")]),
            ("abundance_variation_study_variable[1]", vec![None]),
            ("opt_global_note", vec![Some("ok")]),
        ],
    };
    let smf = TableInput {
        columns: vec![
            ("SMF_ID", vec![Some("1")]),
            ("SME_ID_REFS", vec![Some("1")]),
            ("SME_ID_REF_ambiguity_code", vec![None]),
            ("adduct_ion", vec![Some("[M+H]1+")]),
            ("isotopomer", vec![None]),
            ("exp_mass_to_charge", vec![Some("181.0707")]),
            ("charge", vec![Some("1")]),
            ("retention_time_in_seconds", vec![Some("120.0")]),
            ("retention_time_in_seconds_start", vec![Some("115.0")]),
            ("retention_time_in_seconds_end", vec![Some("125.0")]),
            ("abundance_assay[1]", vec![Some("100.5")]),
            ("opt_assay[1]_flag", vec![Some("1")]),
            ("opt_ms_run[1]_r", vec![Some("a")]),
            ("opt_study_variable[1]_s", vec![Some("b")]),
        ],
    };
    let sme = TableInput {
        columns: vec![
            ("SME_ID", vec![Some("1")]),
            ("evidence_input_id", vec![Some("1")]),
            ("database_identifier", vec![Some("cmpd:1")]),
            ("chemical_formula", vec![Some("C6H12O6")]),
            ("smiles", vec![None]),
            ("inchi", vec![None]),
            ("chemical_name", vec![Some("Glucose")]),
            ("uri", vec![None]),
            ("derivatized_form", vec![None]),
            ("adduct_ion", vec![Some("[M+H]1+")]),
            ("exp_mass_to_charge", vec![Some("181.0707")]),
            ("charge", vec![Some("1")]),
            ("theoretical_mass_to_charge", vec![Some("181.0707")]),
            ("spectra_ref", vec![Some("ms_run[1]:scan=1")]),
            ("identification_method", vec![Some("[, , demo, ]")]),
            ("ms_level", vec![Some("[MS, MS:1000511, ms level, 2]")]),
            ("id_confidence_measure[1]", vec![Some("0.9")]),
            ("rank", vec![Some("1")]),
        ],
    };
    DocumentInput {
        metadata: &META,
        sml: Some(sml),
        smf: Some(smf),
        sme: Some(sme),
        comments: &["header comment"],
        trailing_comments: &["trailer comment"],
    }
}

#[test]
fn document_write_stream_parse_json_and_base_merge() {
    let input = sample_input();
    let tsv = write_document(&input, Format::Tsv, None).expect("tsv");
    assert!(tsv.contains("COM\theader comment\n"));
    assert!(tsv.contains("COM\ttrailer comment\n"));

    let parsed = parse_document(tsv.as_bytes(), Format::Tsv);
    assert_eq!(parsed.comments, vec!["header comment", "trailer comment"]);
    assert_eq!(parsed.sml.as_ref().map(|t| t.nrows), Some(1));
    assert_eq!(parsed.smf.as_ref().map(|t| t.nrows), Some(1));
    assert_eq!(parsed.sme.as_ref().map(|t| t.nrows), Some(1));

    let js = write_document(&input, Format::Json, None).expect("json");
    assert!(js.starts_with('{'));

    // Base merge preserves base lines and updates title
    let merge_in = DocumentInput {
        metadata: &[("title", "Updated Title"), ("custom-x", "1")],
        comments: &["merged"],
        ..DocumentInput::default()
    };
    let merged = write_document(&merge_in, Format::Tsv, Some(tsv.as_bytes())).expect("merge");
    assert!(merged.contains("MTD\ttitle\tUpdated Title\n"));
    assert!(merged.contains("MTD\tcustom-x\t1\n"));
    assert!(merged.contains("COM\tmerged\n"));

    // Validation error cases
    let bad_len = DocumentInput {
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("1")]),
                ("chemical_name", vec![Some("a"), Some("b")]),
            ],
        }),
        ..DocumentInput::default()
    };
    assert!(write_document(&bad_len, Format::Tsv, None).is_err());

    let bad_mtd = DocumentInput {
        metadata: &[("title", "bad\tvalue")],
        ..DocumentInput::default()
    };
    let err = write_document(&bad_mtd, Format::Tsv, None).expect_err("bad mtd");
    assert!(err.to_string().contains("invalid document input"));
    let p_err = parse_param("bad").expect_err("bad param");
    assert!(p_err.to_string().contains("invalid parameter"));
}

struct FailSink;
impl core::fmt::Write for FailSink {
    fn write_str(&mut self, _s: &str) -> core::fmt::Result {
        Err(core::fmt::Error)
    }
}

struct CapSink(usize);
impl core::fmt::Write for CapSink {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        if s.len() > self.0 {
            return Err(core::fmt::Error);
        }
        self.0 -= s.len();
        Ok(())
    }
}

#[test]
fn document_covers_invalid_unknown_lists_and_merge_paths() {
    let raw = "\
MTD\tmzTab-version\t2.1.0-M
MTD\tmzTab-profile\tM+S+F+E
MTD\tmzTab-ID\tCOV-1
MTD\tcustom-unk\tval1
MTD\tcolunit-small_molecule\ttheoretical_neutral_mass=[UO, UO:0000221, dalton, ]
MTD\tpublication[1]\tpubmed:123|doi:10.1/x
MTD\tsample_processing[1]\t[MS, MS:1, \"a, b\", ]|[MS, MS:2, c, ]
MTD\tinstrument[1]-name\t[MS, MS:1000031, instrument model, ]
MTD\tms_run[1]-location\tfile:///x.mzML
MTD\tms_run[1]-instrument_ref\tinstrument[1]
MTD\tassay[1]-sample_ref\tsample[1]
MTD\tassay[1]-ms_run_ref\tms_run[1]
MTD\tassay[1]-protocol_refs\tprotocol[1]
MTD\tstudy_variable_group[1]-datatype\txsd:string
MTD\tstudy_variable_group[1]-study_variable_refs\tstudy_variable[1]
MTD\tstudy_variable[1]-assay_refs\tassay[1]
MTD\ttitle\tnull
MTD\tcustom-empty\t
COM\tcomment-1
COM

SMH\tSML_ID\tchemical_name\tSMF_ID_REFS\tbest_id_confidence_value\topt_global_k\tunknown_sml_col
SML\tbad_id\t\tnull|bad\tnot_a_num\tbad_opt\tu1
SML\t2\tnull\tnull\t0.5\tok\tu2
SML\t3\ta|null| \t1|2\t0.5\tok\tu3

SFH\tSMF_ID\tunknown_smf_col
SMF\tbad_id\tu2

SEH\tSME_ID\topt_global_e\tunknown_sme_col
SME\tbad_id\tok\tu3
";
    let parsed = parse_document(raw.as_bytes(), Format::Tsv);
    assert!(parsed.metadata.iter().any(|(k, _)| k == "custom-unk"));
    assert!(parsed.sml.is_some() && parsed.smf.is_some() && parsed.sme.is_some());

    // Empty table input (0 columns) + unknown columns + bracketed param list + fmt error
    let empty_in = DocumentInput {
        sml: Some(TableInput { columns: vec![] }),
        smf: Some(TableInput {
            columns: vec![
                ("SMF_ID", vec![Some("1")]),
                ("unknown_col", vec![Some("x")]),
                ("opt_bad_target", vec![Some("y")]),
                ("opt_unknown[1]_z", vec![Some("z")]),
            ],
        }),
        sme: Some(TableInput {
            columns: vec![
                ("SME_ID", vec![Some("1")]),
                ("unknown_col", vec![Some("x")]),
            ],
        }),
        comments: &["c"],
        trailing_comments: &["t"],
        ..DocumentInput::default()
    };
    let out = write_document(&empty_in, Format::Tsv, None).expect("write");
    assert!(out.contains("SMH\n"));
    let mut bad_sink = FailSink;
    assert!(mztab_m_api::write_document_to(&empty_in, Format::Json, None, &mut bad_sink).is_err());

    // Merge onto base replacing tables & updating repeatable colunit + unknown metadata
    let merge_in = DocumentInput {
        metadata: &[
            ("mzTab-ID", "COV-2"),
            ("custom-unk", "val2"),
            (
                "colunit-small_molecule",
                "theoretical_neutral_mass=[UO, UO:0000221, dalton, ]",
            ),
        ],
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("1")]),
                ("chemical_name", vec![Some("A|B")]),
                ("unknown_col", vec![Some("u")]),
            ],
        }),
        smf: Some(TableInput {
            columns: vec![("SMF_ID", vec![Some("1")])],
        }),
        sme: Some(TableInput {
            columns: vec![("SME_ID", vec![Some("1")])],
        }),
        comments: &["added"],
        ..DocumentInput::default()
    };
    let merged = write_document(&merge_in, Format::Tsv, Some(raw.as_bytes())).expect("merge");
    assert!(merged.contains("MTD\tmzTab-ID\tCOV-2\n"));
    assert!(merged.contains("COM\tadded\n"));
}

#[test]
fn document_covers_invalid_cells_single_sections_and_sink_errors() {
    let invalid_raw = "\
MTD\tmzTab-version\t2.1.0-M
MTD\tmzTab-profile\tM+S+F+E
MTD\tmzTab-ID\tINV-1
SMH\tSML_ID\tSMF_ID_REFS\tchemical_name\tdatabase_identifier\tbest_id_confidence_value
SML\tnot_int\t\ta|a\u{0001}b\ta\u{0001}b\tnot_num
SML\t1\t1\tbad\t\tbad
SEH\tSME_ID\tchemical_name
SME\t1\t
";
    let parsed_inv = parse_document(invalid_raw.as_bytes(), Format::Tsv);
    assert_eq!(parsed_inv.sml.as_ref().map(|t| t.nrows), Some(2));
    assert_eq!(parsed_inv.sme.as_ref().map(|t| t.nrows), Some(1));
    let inv_in = DocumentInput {
        metadata: &[("mzTab-version", "2.1.0-M"), ("mzTab-ID", "INV-2")],
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("null"), Some("bad")]),
                ("SMF_ID_REFS", vec![Some("null"), Some("bad")]),
                ("smiles", vec![Some("CCO"), Some("CC")]),
                (
                    "inchi",
                    vec![Some("InChI=1S/C2H6O/c1-2-3/h3H,2H2,1H3"), None],
                ),
                ("chemical_name", vec![Some("null"), None]),
                ("uri", vec![Some("https://example.org/1"), None]),
                ("best_id_confidence_value", vec![Some("null"), Some("nope")]),
                ("abundance_assay[01]", vec![Some("1.0"), None]),
            ],
        }),
        smf: Some(TableInput {
            columns: vec![
                ("SMF_ID", vec![Some("01"), Some("bad")]),
                ("SME_ID_REFS", vec![Some("null"), Some("bad")]),
                ("SME_ID_REF_ambiguity_code", vec![Some("1"), Some("9")]),
                ("opt_assay_x", vec![Some("a"), None]),
                ("opt_assay[1", vec![Some("b"), None]),
                ("opt_assay[0]_x", vec![Some("c"), None]),
                ("opt_study_variable[0]_x", vec![Some("d"), None]),
                ("opt_ms_run[0]_x", vec![Some("e"), None]),
                ("opt_global_bad name!", vec![Some("f"), None]),
            ],
        }),
        sme: Some(TableInput {
            columns: vec![
                ("SME_ID", vec![Some("1"), Some("bad")]),
                ("opt_global_note", vec![Some("x"), None]),
                ("opt_global_null", vec![Some("null"), None]),
            ],
        }),
        comments: &["c"],
        trailing_comments: &["t"],
    };
    let out_inv = write_document(&inv_in, Format::Tsv, None).expect("inv write");
    assert!(out_inv.contains("opt_global_note"));
    for cap in (0..out_inv.len()).step_by(5) {
        let mut s = CapSink(cap);
        assert!(mztab_m_api::write_document_to(&inv_in, Format::Tsv, None, &mut s).is_err());
    }
    let mut s_last = CapSink(out_inv.len().saturating_sub(1));
    assert!(mztab_m_api::write_document_to(&inv_in, Format::Tsv, None, &mut s_last).is_err());
    let merged_inv = write_document(&inv_in, Format::Tsv, Some(invalid_raw.as_bytes())).expect("m");
    assert!(merged_inv.contains("MTD\tmzTab-ID\tINV-2\n"));
}

#[test]
fn document_covers_section_only_and_error_paths() {
    let summary_only = DocumentInput {
        sml: Some(TableInput {
            columns: vec![("SML_ID", vec![Some("1")])],
        }),
        ..DocumentInput::default()
    };
    assert!(write_document(&summary_only, Format::Tsv, None).is_ok());
    let feature_only = DocumentInput {
        smf: Some(TableInput {
            columns: vec![("SMF_ID", vec![Some("1")])],
        }),
        ..DocumentInput::default()
    };
    assert!(write_document(&feature_only, Format::Tsv, None).is_ok());
    let evidence_only = DocumentInput {
        sme: Some(TableInput {
            columns: vec![("SME_ID", vec![Some("1")])],
        }),
        ..DocumentInput::default()
    };
    assert!(write_document(&evidence_only, Format::Tsv, None).is_ok());
    assert_eq!(
        write_document(&DocumentInput::default(), Format::Tsv, None).expect("empty"),
        ""
    );
    let trail_only = DocumentInput {
        trailing_comments: &["only-trailer"],
        ..DocumentInput::default()
    };
    assert_eq!(
        write_document(&trail_only, Format::Tsv, None).expect("trail"),
        "COM\tonly-trailer\n"
    );
    let valid_min = DocumentInput {
        metadata: &META,
        ..DocumentInput::default()
    };
    let mut json_fail = FailSink;
    assert!(
        mztab_m_api::write_document_to(&valid_min, Format::Json, None, &mut json_fail).is_err()
    );
    let bad_feature_len = DocumentInput {
        smf: Some(TableInput {
            columns: vec![
                ("SMF_ID", vec![Some("1")]),
                ("charge", vec![Some("1"), Some("2")]),
            ],
        }),
        ..DocumentInput::default()
    };
    let bad_evidence_len = DocumentInput {
        sme: Some(TableInput {
            columns: vec![
                ("SME_ID", vec![Some("1")]),
                ("rank", vec![Some("1"), Some("2")]),
            ],
        }),
        ..DocumentInput::default()
    };
    let bad_summary_len = DocumentInput {
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("1")]),
                ("chemical_name", vec![Some("a"), Some("b")]),
            ],
        }),
        ..DocumentInput::default()
    };
    assert!(write_document(&bad_feature_len, Format::Tsv, None).is_err());
    assert!(write_document(&bad_evidence_len, Format::Tsv, None).is_err());
    assert!(write_document(&bad_feature_len, Format::Json, None).is_err());
    assert!(write_document(&bad_evidence_len, Format::Json, None).is_err());
    assert!(write_document(&bad_summary_len, Format::Json, None).is_err());
    let bad_mtd_json = DocumentInput {
        metadata: &[("title", "bad\tval")],
        ..DocumentInput::default()
    };
    assert!(write_document(&bad_mtd_json, Format::Json, None).is_err());
    assert!(write_document(&bad_mtd_json, Format::Tsv, Some(b"MTD\ttitle\ta\n")).is_err());
    let mut bad_tsv = FailSink;
    assert!(mztab_m_api::write_document_to(&valid_min, Format::Tsv, None, &mut bad_tsv).is_err());
}

fn as_input(table: &mztab_m_api::TableData) -> TableInput<'_> {
    TableInput {
        columns: table
            .columns
            .iter()
            .map(|c| {
                let cells = c.values.iter().map(Option::as_deref).collect();
                (c.name.as_str(), cells)
            })
            .collect(),
    }
}

/// What `parse_document` returned for `text`, written again, or why it
/// cannot be written.
fn rewritten(text: &str) -> String {
    let parsed = parse_document(text.as_bytes(), Format::Tsv);
    let metadata: Vec<(&str, &str)> = parsed
        .metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let input = DocumentInput {
        metadata: &metadata,
        sml: parsed.sml.as_ref().map(as_input),
        smf: parsed.smf.as_ref().map(as_input),
        sme: parsed.sme.as_ref().map(as_input),
        ..DocumentInput::default()
    };
    write_document(&input, Format::Tsv, None).unwrap_or_else(|e| e.to_string())
}

#[test]
fn a_document_read_as_columns_writes_back_unchanged() {
    let full = include_str!("../../mztab-m/tests/golden/full.canonical.mztab");
    assert_eq!(rewritten(full), full);

    // Columns the specification does not know keep their own cells, and
    // an index that is not a plain positive number is not an index.
    let odd = "MTD\tmzTab-version\t2.1.0-M\n\
\n\
SMH\tSML_ID\tfirst\tabundance_assay[01]\tabundance_assay[x]\n\
SML\t1\ta\tb\tc\n";
    assert_eq!(rewritten(odd), odd);
}

#[test]
fn a_base_document_keeps_one_value_per_key_and_every_unit() {
    let base = "MTD\tmzTab-version\t2.1.0-M\n\
MTD\ttitle\told\n\
MTD\tcolunit-small_molecule\topt_global_a=[UO, UO:0000010, second, ]\n";
    let input = DocumentInput {
        metadata: &[
            ("title", "new"),
            (
                "colunit-small_molecule",
                "opt_global_b=[UO, UO:0000031, minute, ]",
            ),
        ],
        ..DocumentInput::default()
    };
    assert_eq!(
        write_document(&input, Format::Tsv, Some(base.as_bytes())).expect("merge"),
        "MTD\tmzTab-version\t2.1.0-M\n\
MTD\ttitle\tnew\n\
MTD\tcolunit-small_molecule\topt_global_a=[UO, UO:0000010, second, ]\n\
MTD\tcolunit-small_molecule\topt_global_b=[UO, UO:0000031, minute, ]\n"
    );

    let update_same_col = DocumentInput {
        metadata: &[
            (
                "colunit-small_molecule",
                "opt_global_a=[UO, UO:0000031, minute, ]",
            ),
            (
                "colunit-small_molecule",
                "opt_global_b=[UO, UO:0000010, second, ]",
            ),
        ],
        ..DocumentInput::default()
    };
    assert_eq!(
        write_document(&update_same_col, Format::Tsv, Some(base.as_bytes())).expect("update"),
        "MTD\tmzTab-version\t2.1.0-M\n\
MTD\ttitle\told\n\
MTD\tcolunit-small_molecule\topt_global_a=[UO, UO:0000031, minute, ]\n\
MTD\tcolunit-small_molecule\topt_global_b=[UO, UO:0000010, second, ]\n"
    );
}

#[test]
fn stream_writer_writes_every_row_and_rejects_ragged_columns() {
    use mztab_m_api::{ColumnValues, DocumentStreamWriter, StreamTableInput};

    let ids = [Some(1_i32), Some(2)];
    let names = [Some("a"), Some("b")];
    let mut writer = DocumentStreamWriter::new(String::new());
    writer
        .write_sml(&StreamTableInput {
            columns: vec![
                ("SML_ID", ColumnValues::Int32(&ids)),
                ("chemical_name", ColumnValues::Text(&names)),
            ],
        })
        .expect("sml");
    assert_eq!(
        writer.finish(&[]).expect("finish"),
        "SMH\tSML_ID\tchemical_name\nSML\t1\ta\nSML\t2\tb\n"
    );

    let mut ragged = DocumentStreamWriter::new(String::new());
    let err = ragged.write_sml(&StreamTableInput {
        columns: vec![
            ("SML_ID", ColumnValues::Int32(&ids)),
            ("chemical_name", ColumnValues::Text(&names[..1])),
        ],
    });
    assert!(err.is_err());
    assert_eq!(ragged.finish(&[]).expect("finish"), "");
}

#[test]
fn unvalidated_parse_returns_the_data_of_the_validated_parse() {
    use mztab_m_api::parse_document_with_options;

    let text = "MTD\tmzTab-version\t2.1.0-M\n\
MTD\tmzTab-ID\tX\n\
MTD\tms_run[1]-location\tfile:///a.mzML\n\
MTD\ttitle\t padded \n\
SMH\tSML_ID\tchemical_name\tbest_id_confidence_value\topt_global_x\tmade_up\n\
SML\t1\t\t 0.5 \t null\tx\textra\n\
SML\t2\ta|b\tnull\tnull\tnull\n";
    let mut checked = parse_document_with_options(text.as_bytes(), Format::Tsv, true);
    let unchecked = parse_document_with_options(text.as_bytes(), Format::Tsv, false);
    assert_ne!(checked.findings, []);
    assert_eq!(unchecked.findings, []);
    checked.findings.clear();
    assert_eq!(unchecked, checked);
    let made_up = checked.sml.as_ref().and_then(|t| t.columns.last());
    assert_eq!(
        made_up.map(|c| c.values.as_slice()),
        Some([Some("x".to_owned()), None].as_slice())
    );
}

#[test]
fn parsed_metadata_keeps_each_value_as_written() {
    let text = "MTD\tmzTab-version\t2.1.0-M\n\
MTD\tmzTab-ID\tX\n\
MTD\tpublication[1]\tpubmed:1|doi:10.1/x\n\
MTD\tms_run[1]-location\tnull\n\
MTD\tquantification_method\tnull\n\
MTD\tsmall_molecule-quantification_unit\t[, , counts, ]\n\
MTD\tsmall_molecule_feature-quantification_unit\tnot a parameter\n\
MTD\tms_run[1]-parameters\t[, , a, b] | [MS, MS:1000031, instrument model, [MS, MS:1001911, Q Exactive, ]]\n\
MTD\tmade_up\tkept\n";
    let parsed = parse_document(text.as_bytes(), Format::Tsv);
    let pairs: Vec<(&str, &str)> = parsed
        .metadata
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("mzTab-version", "2.1.0-M"),
            ("mzTab-ID", "X"),
            ("publication[1]", "pubmed:1|doi:10.1/x"),
            ("quantification_method", "null"),
            ("ms_run[1]-location", "null"),
            (
                "ms_run[1]-parameters",
                "[, , a, b]|[MS, MS:1000031, instrument model, [MS, MS:1001911, Q Exactive, ]]"
            ),
            ("small_molecule-quantification_unit", "[, , counts, ]"),
            (
                "small_molecule_feature-quantification_unit",
                "not a parameter"
            ),
            ("made_up", "kept"),
        ]
    );
}

/// A sink that takes `left` more bytes. The stream-writer tests share it so
/// that one instantiation of the writer runs every line.
struct Limited {
    text: String,
    left: usize,
}

impl Limited {
    const fn new(left: usize) -> Self {
        Self {
            text: String::new(),
            left,
        }
    }
}

impl core::fmt::Write for Limited {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.left = self.left.checked_sub(s.len()).ok_or(core::fmt::Error)?;
        self.text.push_str(s);
        Ok(())
    }
}

#[test]
fn stream_writer_writes_the_document_that_the_whole_writer_writes() {
    use mztab_m_api::{ColumnValues, DocumentStreamWriter, StreamTableInput};

    let metadata = [
        ("mzTab-version", "2.1.0-M"),
        ("mzTab-ID", "S-1"),
        ("title", "streamed"),
    ];
    let whole = write_document(
        &DocumentInput {
            metadata: &metadata,
            sml: Some(TableInput {
                columns: vec![
                    ("SML_ID", vec![Some("1"), Some("2")]),
                    ("chemical_name", vec![Some("glucose"), None]),
                    ("reliability", vec![Some("2"), None]),
                ],
            }),
            smf: Some(TableInput {
                columns: vec![
                    ("SMF_ID", vec![Some("1"), Some("2")]),
                    ("exp_mass_to_charge", vec![Some("181.0709"), Some("0")]),
                    ("charge", vec![Some("1"), None]),
                    ("retention_time_in_seconds", vec![Some("12.5"), None]),
                ],
            }),
            sme: Some(TableInput {
                columns: vec![("SME_ID", vec![Some("7")])],
            }),
            comments: &["head"],
            trailing_comments: &["tail"],
        },
        Format::Tsv,
        None,
    )
    .expect("whole");

    let mut writer = DocumentStreamWriter::new(Limited::new(usize::MAX));
    writer
        .write_metadata(&metadata, &["head"])
        .expect("metadata");
    writer
        .write_sml(&StreamTableInput {
            columns: vec![
                ("SML_ID", ColumnValues::Int64(&[Some(1), Some(2)])),
                // An empty string is a missing value, like `None`.
                (
                    "chemical_name",
                    ColumnValues::Text(&[Some("glucose"), Some("")]),
                ),
                (
                    "reliability",
                    ColumnValues::DenseInt32 {
                        values: &[2, i32::MIN],
                        na_sentinel: Some(i32::MIN),
                    },
                ),
            ],
        })
        .expect("sml");
    writer
        .write_smf(&StreamTableInput {
            columns: vec![
                (
                    "SMF_ID",
                    ColumnValues::DenseInt32 {
                        values: &[1, 2],
                        na_sentinel: None,
                    },
                ),
                (
                    "exp_mass_to_charge",
                    ColumnValues::DenseFloat64(&[181.0709, -0.0]),
                ),
                ("charge", ColumnValues::Int32(&[Some(1), None])),
                (
                    "retention_time_in_seconds",
                    ColumnValues::Float64(&[Some(12.5), None]),
                ),
            ],
        })
        .expect("smf");
    writer
        .write_sme(&StreamTableInput {
            columns: vec![("SME_ID", ColumnValues::Int64(&[Some(7)]))],
        })
        .expect("sme");
    assert_eq!(writer.finish(&["tail"]).expect("finish").text, whole);

    let mut empty = DocumentStreamWriter::new(Limited::new(0));
    empty.write_metadata(&[], &[]).expect("nothing to write");
    assert_eq!(empty.finish(&[]).expect("finish").text, "");
    assert!(ColumnValues::Text(&[]).is_empty());
    assert!(!ColumnValues::Float64(&[None]).is_empty());
}

#[test]
fn stream_writer_refuses_text_that_would_break_a_line() {
    use mztab_m_api::{ColumnValues, DocumentStreamWriter, StreamTableInput};

    let table = |name: &'static str, cell: &'static str| {
        let cells: &'static [Option<&'static str>] = Box::leak(Box::new([Some(cell)]));
        StreamTableInput {
            columns: vec![(name, ColumnValues::Text(cells))],
        }
    };
    let mut writer = DocumentStreamWriter::new(Limited::new(usize::MAX));
    assert!(writer.write_metadata(&[], &["two\nlines"]).is_err());
    assert!(writer.write_metadata(&[("title", "a\tb")], &[]).is_err());
    assert!(writer.write_sml(&table("chemical\tname", "x")).is_err());
    assert!(writer.write_sml(&table("chemical_name", "x\ty")).is_err());
    assert!(writer.finish(&["trailing\r"]).is_err());

    // Interior CR in comments is accepted consistently across stream, whole TSV, and JSON writers.
    let mut cr_stream = DocumentStreamWriter::new(String::new());
    cr_stream
        .write_metadata(&[("mzTab-version", "2.1.0-M")], &["a\rb"])
        .expect("interior CR header comment");
    let cr_stream_tsv = cr_stream
        .finish(&["c\rd"])
        .expect("interior CR trailing comment");
    let cr_in = DocumentInput {
        metadata: &[("mzTab-version", "2.1.0-M")],
        comments: &["a\rb"],
        trailing_comments: &["c\rd"],
        ..DocumentInput::default()
    };
    let cr_whole_tsv = write_document(&cr_in, Format::Tsv, None).expect("whole tsv");
    assert_eq!(cr_stream_tsv, cr_whole_tsv);
    let cr_json = write_document(&cr_in, Format::Json, None).expect("json");
    let cr_parsed = parse_document(cr_json.as_bytes(), Format::Json);
    assert!(cr_parsed.findings.is_empty(), "{:?}", cr_parsed.findings);
    assert_eq!(cr_parsed.comments, vec!["a\rb", "c\rd"]);

    // A failing sink is an error at every step, never a silent loss.
    let mut failing = DocumentStreamWriter::new(Limited::new(0));
    assert!(failing.write_metadata(&[("title", "t")], &[]).is_err());
    assert!(failing.write_metadata(&[], &["c"]).is_err());
    assert!(failing.write_sml(&table("SML_ID", "1")).is_err());
    assert!(failing.finish(&["c"]).is_err());

    // The sink fails at the blank line before a table, at a row, and at
    // the blank line before the trailing comments.
    let title = [("title", "t")];
    let mtd_len = "MTD\ttitle\tt\n".len();
    let header_len = "SMH\tSML_ID\n".len();
    let mut at_separator = DocumentStreamWriter::new(Limited::new(mtd_len));
    at_separator.write_metadata(&title, &[]).expect("metadata");
    assert!(at_separator.write_sml(&table("SML_ID", "1")).is_err());
    let mut at_row = DocumentStreamWriter::new(Limited::new(header_len));
    assert!(at_row.write_sml(&table("SML_ID", "1")).is_err());
    let mut at_end = DocumentStreamWriter::new(Limited::new(mtd_len));
    at_end.write_metadata(&title, &[]).expect("metadata");
    assert!(at_end.finish(&["c"]).is_err());
}

#[test]
fn stream_writer_writes_nan_and_rejects_infinity() {
    use mztab_m_api::{ColumnValues, DocumentStreamWriter, StreamTableInput};

    let dense = [1.5, f64::NAN];
    let sparse = [Some(f64::NAN), None];
    let mut writer = DocumentStreamWriter::new(String::new());
    writer
        .write_smf(&StreamTableInput {
            columns: vec![
                ("exp_mass_to_charge", ColumnValues::DenseFloat64(&dense)),
                ("retention_time_in_seconds", ColumnValues::Float64(&sparse)),
            ],
        })
        .expect("smf");
    assert_eq!(
        writer.finish(&[]).expect("finish"),
        "SFH\texp_mass_to_charge\tretention_time_in_seconds\nSMF\t1.5\tNaN\nSMF\tNaN\tnull\n"
    );

    for infinite in [f64::INFINITY, f64::NEG_INFINITY] {
        let mut writer = DocumentStreamWriter::new(String::new());
        let dense = writer.write_smf(&StreamTableInput {
            columns: vec![(
                "exp_mass_to_charge",
                ColumnValues::DenseFloat64(&[infinite]),
            )],
        });
        assert!(dense.is_err());
        let sparse = writer.write_smf(&StreamTableInput {
            columns: vec![(
                "exp_mass_to_charge",
                ColumnValues::Float64(&[Some(infinite)]),
            )],
        });
        assert!(sparse.is_err());
    }
}

#[test]
fn empty_string_cells_write_as_null_in_whole_and_json_writers() {
    let metadata = [("mzTab-version", "2.1.0-M"), ("mzTab-ID", "EMPTY-1")];
    let input = DocumentInput {
        metadata: &metadata,
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("1")]),
                ("chemical_name", vec![Some("")]),
                ("reliability", vec![Some("")]),
                ("custom_col", vec![Some("")]),
            ],
        }),
        smf: Some(TableInput {
            columns: vec![("SMF_ID", vec![Some("1")]), ("custom_f", vec![Some("")])],
        }),
        sme: Some(TableInput {
            columns: vec![("SME_ID", vec![Some("1")]), ("custom_e", vec![Some("")])],
        }),
        comments: &[],
        trailing_comments: &[],
    };
    let tsv = write_document(&input, Format::Tsv, None).expect("tsv");
    assert!(tsv.contains("SML\t1\tnull\tnull\tnull\n"), "{tsv}");
    assert!(tsv.contains("SMF\t1\tnull\n"), "{tsv}");
    assert!(tsv.contains("SME\t1\tnull\n"), "{tsv}");

    let merged = write_document(
        &input,
        Format::Tsv,
        Some(b"MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tBASE\n"),
    )
    .expect("merged tsv");
    assert!(merged.contains("SML\t1\tnull\tnull\tnull\n"), "{merged}");

    let json_input = DocumentInput {
        metadata: &metadata,
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("1")]),
                ("chemical_name", vec![Some("")]),
                ("reliability", vec![Some("")]),
            ],
        }),
        smf: None,
        sme: None,
        comments: &[],
        trailing_comments: &[],
    };
    let json = write_document(&json_input, Format::Json, None).expect("json");
    let parsed = parse_document(json.as_bytes(), Format::Json);
    let sml = parsed.sml.expect("sml");
    assert_eq!(
        sml.columns.get(1).map(|c| c.values.as_slice()),
        Some(&[None][..])
    );
    assert_eq!(
        sml.columns.get(2).map(|c| c.values.as_slice()),
        Some(&[None][..])
    );

    // An empty element inside a `|`-separated list stays invalid rather than becoming `null`.
    let trailing_pipe = DocumentInput {
        metadata: &metadata,
        sml: Some(TableInput {
            columns: vec![
                ("SML_ID", vec![Some("1")]),
                ("chemical_name", vec![Some("a|")]),
            ],
        }),
        smf: None,
        sme: None,
        comments: &[],
        trailing_comments: &[],
    };
    let pipe_tsv = write_document(&trailing_pipe, Format::Tsv, None).expect("pipe tsv");
    assert!(pipe_tsv.contains("SML\t1\ta|\n"), "{pipe_tsv}");
}

#[test]
fn base_merge_places_header_and_trailing_comments_in_documented_sections() {
    let base_mtd_only = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tOLD\n";
    let with_new_table = DocumentInput {
        metadata: &[("mzTab-ID", "NEW")],
        sml: Some(TableInput {
            columns: vec![("SML_ID", vec![Some("1")])],
        }),
        comments: &["HDR"],
        trailing_comments: &["TRL"],
        ..DocumentInput::default()
    };
    let out = write_document(&with_new_table, Format::Tsv, Some(base_mtd_only)).expect("tsv");
    assert_eq!(
        out,
        "MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tNEW\nCOM\tHDR\n\nSMH\tSML_ID\nSML\t1\n\nCOM\tTRL\n"
    );

    let base_with_table =
        b"MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tOLD\nCOM\tBASE\n\nSMH\tSML_ID\nSML\t1\n";
    let add_comments = DocumentInput {
        metadata: &[("mzTab-ID", "NEW")],
        comments: &["HDR", ""],
        trailing_comments: &["TRL"],
        ..DocumentInput::default()
    };
    let out_with_table =
        write_document(&add_comments, Format::Tsv, Some(base_with_table)).expect("tsv");
    assert_eq!(
        out_with_table,
        "MTD\tmzTab-version\t2.1.0-M\nMTD\tmzTab-ID\tNEW\nCOM\tBASE\nCOM\tHDR\nCOM\n\nSMH\tSML_ID\nSML\t1\n\nCOM\tTRL\n"
    );

    // Base without a trailing newline still gets a blank separator before trailing comments.
    let no_nl = DocumentInput {
        trailing_comments: &["TRL"],
        ..DocumentInput::default()
    };
    let out_no_nl =
        write_document(&no_nl, Format::Tsv, Some(b"MTD\tmzTab-version\t2.1.0-M")).expect("tsv");
    assert_eq!(out_no_nl, "MTD\tmzTab-version\t2.1.0-M\n\nCOM\tTRL\n");

    // Empty base with only trailing comments writes no leading blank line.
    let out_empty = write_document(&no_nl, Format::Tsv, Some(b"")).expect("tsv");
    assert_eq!(out_empty, "COM\tTRL\n");

    // Sink failure while writing trailing newline / blank / comments reports Error::Write.
    for cap in [24, 25, 26] {
        let mut limited = Limited::new(cap);
        assert!(matches!(
            mztab_m_api::write_document_to(
                &no_nl,
                Format::Tsv,
                Some(b"MTD\tmzTab-version\t2.1.0-M"),
                &mut limited,
            ),
            Err(mztab_m_api::Error::Write(_))
        ));
    }

    // JSON output preserves both header and trailing comments and validates line breaks.
    let js_both = write_document(&with_new_table, Format::Json, None).expect("json both");
    let parsed_both = parse_document(js_both.as_bytes(), Format::Json);
    assert_eq!(parsed_both.comments, vec!["HDR", "TRL"]);

    let js_only_trl = write_document(&no_nl, Format::Json, None).expect("json trl");
    let parsed_trl = parse_document(js_only_trl.as_bytes(), Format::Json);
    assert_eq!(parsed_trl.comments, vec!["TRL"]);

    let bad_trl = DocumentInput {
        trailing_comments: &["bad\nline"],
        ..DocumentInput::default()
    };
    assert!(matches!(
        write_document(&bad_trl, Format::Json, None),
        Err(mztab_m_api::Error::Write(_))
    ));
}
