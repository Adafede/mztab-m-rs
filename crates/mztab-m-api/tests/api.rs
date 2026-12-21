//! The shared operations, as the bindings use them.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{Code, Severity};
use mztab_m_api::{
    Error, Fact, Format, Layer, Settings, canonical, check, convert, facts, facts_json, inspect,
    read, read_borrowed,
};

const BASE: &str = include_str!("../../mztab-m/tests/golden/full.canonical.mztab");
const BASE_JSON: &str = include_str!("../../mztab-m/tests/golden/full.json");

#[test]
fn names_parse() {
    assert_eq!("json".parse::<Format>(), Ok(Format::Json), "json");
    assert_eq!("tsv".parse::<Format>(), Ok(Format::Tsv), "tsv");
    assert_eq!("syntax".parse::<Layer>(), Ok(Layer::Syntax), "syntax");
    assert_eq!(
        "structure".parse::<Layer>(),
        Ok(Layer::Structure),
        "structure"
    );
    assert_eq!("semantic".parse::<Layer>(), Ok(Layer::Semantic), "semantic");
    assert!("all".parse::<Layer>().is_err(), "unknown layer");
    let errors = [
        (
            "xml".parse::<Format>().map(|_| ()),
            "unknown format `xml` (tsv, json)",
        ),
        (
            Err(Error::Layer("all".to_owned())),
            "unknown layer `all` (syntax, structure, semantic)",
        ),
        (
            Settings::default().set("nonsense").map(|_| ()),
            "expected CODE=LEVEL, not `nonsense`",
        ),
        (
            Settings::default().set("MZT-Z999=error").map(|_| ()),
            "unknown code `MZT-Z999`",
        ),
        (
            Settings::default().set("MZT-T009=loud").map(|_| ()),
            "unknown severity `loud` (error, warning, info, off)",
        ),
    ];
    for (result, message) in errors {
        assert_eq!(
            result.map_err(|e| e.to_string()),
            Err(message.to_owned()),
            "{message}"
        );
    }
}

#[test]
fn settings_apply() {
    let settings = Settings::default()
        .set("MZT-T009=warning")
        .and_then(|s| s.set("MZT-S006=off"))
        .map(|s| s.layer(Layer::Structure));
    let settings = settings.unwrap_or_default();
    assert_eq!(
        settings.config.severity_of(Code::MissingField),
        Some(Severity::Warning),
        "override"
    );
    let bad = "MTD\tmzTab-version\t2.1\n";
    let records = check(bad.as_bytes(), Format::Tsv, &[], &settings);
    assert!(records.iter().all(|r| r.code != "MZT-S006"), "disabled");
    let syntax = Settings::default().layer(Layer::Syntax);
    let only = check(bad.as_bytes(), Format::Tsv, &[], &syntax);
    assert!(only.iter().all(|r| r.layer == "syntax"), "syntax only");
    let semantic = check(
        BASE.as_bytes(),
        Format::Tsv,
        &["[Term]\nid: MS:1\n"],
        &Settings::default(),
    );
    assert!(
        semantic
            .iter()
            .any(|r| r.code == "MZT-X004" && r.layer == "semantic"),
        "vocabulary used"
    );
}

#[test]
fn records_flatten_every_location() {
    let text = "MTD\tmzTab-version\t2.1\nMTD\tinstrument[1]-name\t[MS, MS:1, x, ]\n";
    let records = check(text.as_bytes(), Format::Tsv, &[], &Settings::default());
    let version = records.iter().find(|r| r.code == "MZT-S006");
    assert!(
        version.is_some_and(|r| {
            r.severity == "error"
                && r.line == Some(1)
                && r.column == Some(22)
                && r.cell == Some(3)
                && r.detail.is_some()
                && r.spec
                    .starts_with("https://github.com/HUPO-PSI/mzTab-M/blob/")
        }),
        "{version:?}"
    );
    assert!(
        records
            .iter()
            .any(|r| r.location == "document" && r.line.is_none() && r.severity == "info"),
        "document, info"
    );
    assert!(records.iter().any(|r| r.severity == "warning"), "a warning");
    let json = check(
        br#"{"metadata": {"title": 1, "x": 2}}"#,
        Format::Json,
        &[],
        &Settings::default(),
    );
    assert!(
        json.iter()
            .any(|r| r.location == "/metadata/x" && r.detail.is_none()),
        "pointer, no detail: {json:?}"
    );
}

#[test]
fn conversions() {
    assert_eq!(
        convert(BASE.as_bytes(), Format::Tsv, Format::Json, false).as_deref(),
        Ok(BASE_JSON.trim_end()),
        "to JSON"
    );
    assert_eq!(
        convert(BASE_JSON.as_bytes(), Format::Json, Format::Tsv, false).as_deref(),
        Ok(BASE),
        "to TSV"
    );
    let unknown = BASE.replace("MTD\ttitle\t", "MTD\tnot-a-key\tx\nMTD\ttitle\t");
    let refused = convert(unknown.as_bytes(), Format::Tsv, Format::Json, false);
    assert!(
        matches!(refused, Err(Error::Write(_)))
            && refused.is_err_and(|e| e.to_string().starts_with("cannot write the file:")),
        "refused"
    );
    let lossy = mztab_m_api::write(
        &read(unknown.as_bytes(), Format::Tsv).mztab,
        Format::Json,
        true,
    );
    assert!(
        lossy.is_ok_and(|(text, dropped)| dropped.metadata == 1 && text == BASE_JSON.trim_end()),
        "dropped and written"
    );
}

#[test]
fn facts_render() {
    let parsed = read(BASE.as_bytes(), Format::Tsv);
    let facts = facts(&parsed);
    let get = |key: &str| {
        facts
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(
        get("version"),
        Some(Fact::Text(Some("2.1.0-M".to_owned()))),
        "version"
    );
    assert_eq!(get("sml_rows"), Some(Fact::Rows(Some(2))), "rows");
    let empty = read(b"MTD\ttitle\ta \"b\" \\ c\x01\n", Format::Tsv);
    let doc_facts = mztab_m_api::facts(&empty);
    let rendered: Vec<String> = doc_facts.iter().map(|(k, v)| format!("{k}={v}")).collect();
    for expected in [
        "version=null".to_owned(),
        "title=a \"b\" \\ c\u{1}".to_owned(),
        "sml_rows=null".to_owned(),
        "assays=0".to_owned(),
    ] {
        assert!(rendered.contains(&expected), "{expected:?} in {rendered:?}");
    }
    let json = facts_json(&empty);
    assert!(
        json.contains(r#""version":null,"#)
            && json.contains(r#""title":"a \"b\" \\ c\u0001","#)
            && json.contains(r#""sml_rows":null,"#),
        "facts json escaping: {json}"
    );
}

#[test]
fn formats_are_sniffed() {
    assert_eq!(Format::sniff("a.json", b"MTD"), Format::Json, "by name");
    assert_eq!(
        Format::sniff("a.mztab", b"\n \t{}"),
        Format::Json,
        "by text"
    );
    assert_eq!(Format::sniff("a.mztab", b"MTD\t{"), Format::Tsv, "TSV");
    assert_eq!(Format::sniff("json", b""), Format::Tsv, "no extension");
}

#[test]
fn reader_errors_count_errors_only() {
    // One error (version) and two warnings (spaces).
    let parsed = read(
        b"MTD\tmzTab-version\t2.1\nMTD\ttitle\t x\nMTD\tdescription\t y\n",
        Format::Tsv,
    );
    let facts = facts(&parsed);
    let get = |key: &str| {
        facts
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
    };
    assert_eq!(get("reader_findings"), Some(Fact::Count(3)), "all three");
    assert_eq!(get("reader_errors"), Some(Fact::Count(1)), "the error");
}

#[test]
fn write_preserves_comments_for_tsv_and_handles_lossy() {
    let commented = format!("COM\theader note\r\n{BASE}");
    let parsed = read(commented.as_bytes(), Format::Tsv);
    let res = mztab_m_api::write(&parsed.mztab, Format::Tsv, false);
    assert!(
        res.as_ref().is_ok_and(|(tsv_out, stripped)| {
            *stripped == mztab_m::Stripped::default()
                && tsv_out.contains("COM\theader note\n")
                && !tsv_out.contains("\r\n")
        }),
        "comments preserved and line endings normalized: {res:?}"
    );

    let with_unknown = format!("MTD\textra_key\tval\n{BASE}");
    let parsed_unknown = read(with_unknown.as_bytes(), Format::Tsv);
    let lossy = mztab_m_api::write(&parsed_unknown.mztab, Format::Tsv, true);
    assert_eq!(
        lossy,
        Ok((
            BASE.to_owned(),
            mztab_m::Stripped {
                metadata: 1,
                columns: 0,
                cells: 0,
            }
        ))
    );
}

#[test]
fn facade_exposes_codes_facts_json_and_obo_validation() {
    assert!(!mztab_m_api::SPEC_COMMIT.is_empty(), "spec commit exposed");
    assert_eq!(mztab_m_api::SPEC_VERSION, "2.1.0-M", "spec version exposed");

    let catalog = mztab_m_api::codes();
    assert_eq!(catalog.len(), Code::ALL.len(), "every code listed");
    assert!(
        matches!(
            (catalog.first(), Code::ALL.first()),
            (Some(first), Some(code))
                if first.code == "MZT-S001"
                    && first.layer == "syntax"
                    && first.requirement == "MUST"
                    && first.summary == code.summary()
                    && first.spec.starts_with("https://github.com/HUPO-PSI/mzTab-M/blob/")
        ),
        "first code metadata: {:?}",
        catalog.first()
    );

    let parsed = read(BASE.as_bytes(), Format::Tsv);
    let json_facts = facts_json(&parsed);
    assert!(
        json_facts.starts_with(r#"{"version":"2.1.0-M","#)
            && json_facts.ends_with(r#""reader_errors":0}"#),
        "facts json object: {json_facts}"
    );

    let json_findings = mztab_m_api::validate_json(
        BASE.as_bytes(),
        Format::Tsv,
        &["[Term]\nid: MS:1\n"],
        &Settings::default(),
    );
    assert!(
        json_findings.starts_with('[')
            && json_findings.contains("MZT-X004")
            && json_findings.ends_with(']'),
        "validate_json output: {json_findings}"
    );

    assert_eq!(mztab_m_api::vocabulary_size(""), 0, "empty vocabulary");
    assert_eq!(
        mztab_m_api::vocabulary_size(
            "[Term]\nid: UO:0000010\nname: second\n\n[Term]\nid: UO:0000028\nname: millisecond\n"
        ),
        2,
        "vocabulary size"
    );
}

#[test]
fn bom_sniff_and_invalid_utf8_json_findings() {
    assert_eq!(
        Format::sniff("-", b"\xEF\xBB\xBF{}"),
        Format::Json,
        "UTF-8 BOM before JSON"
    );
    let bad = read(b"{\"a\":\"\xff\"}", Format::Json);
    let first = bad.findings.iter().next().expect("Utf8 finding");
    assert_eq!(first.code, Code::Utf8, "{:?}", bad.findings);
    assert_eq!(
        first.location,
        mztab_m::Location::text(1, 7),
        "column of first invalid UTF-8 byte"
    );
    let multiline = read(b"{\"a\":\n\"\xff\"}", Format::Json);
    assert_eq!(
        multiline
            .findings
            .iter()
            .next()
            .map(|f| (&f.code, &f.location)),
        Some((&Code::Utf8, &mztab_m::Location::text(2, 2))),
        "multiline UTF-8 column after newline"
    );

    let settings = Settings::default()
        .set_code("MZT-X002", "off")
        .expect("valid set_code");
    assert_eq!(settings.config.severity_of(Code::CvUnused), None, "off");
    assert_eq!(
        Settings::default().set_code("MZT-X002=off", "off"),
        Err(Error::Code("MZT-X002=off".to_owned())),
        "set_code does not split on `=`"
    );

    assert_eq!(
        read_borrowed(BASE.as_bytes(), Format::Tsv),
        read(BASE.as_bytes(), Format::Tsv),
        "read_borrowed matches read for TSV"
    );
    assert_eq!(
        read_borrowed(BASE_JSON.as_bytes(), Format::Json),
        read(BASE_JSON.as_bytes(), Format::Json),
        "read_borrowed matches read for JSON"
    );
}

#[test]
fn prohibited_profile_reported_in_facts_and_lossy_clean_write() {
    let mse = read(
        b"MTD\tmzTab-version\t2.1.0-M\nSMH\tSML_ID\nSML\t1\nSEH\tSME_ID\nSME\t1\n",
        Format::Tsv,
    );
    let fact_list = facts(&mse);
    assert!(
        fact_list.contains(&("tables_profile", Fact::Text(Some("M+S+E".to_owned())))),
        "prohibited profile M+S+E must appear in facts: {fact_list:?}"
    );
    assert!(
        facts_json(&mse).contains(r#""tables_profile":"M+S+E""#),
        "prohibited profile appears in facts_json: {}",
        facts_json(&mse)
    );

    let (written, stripped) =
        mztab_m_api::write(&read(BASE.as_bytes(), Format::Tsv).mztab, Format::Tsv, true)
            .expect("lossy write of clean document");
    assert_eq!(written, BASE);
    assert_eq!(stripped, mztab_m::Stripped::default());
}

#[test]
fn optional_formats_resolve() {
    assert_eq!(
        Format::resolve(Some("json"), "a.mztab", b"MTD"),
        Ok(Format::Json),
        "a given format wins over the name and the text"
    );
    assert_eq!(
        Format::resolve(None, "a.json", b"MTD"),
        Ok(Format::Json),
        "sniffed from the name"
    );
    assert_eq!(
        Format::resolve(None, "", BASE.as_bytes()),
        Ok(Format::Tsv),
        "sniffed from the text"
    );
    assert_eq!(
        Format::resolve(Some("xml"), "", b""),
        Err(Error::Format("xml".to_owned())),
        "an unknown format"
    );
}

#[test]
fn settings_parse_layer_and_overrides() -> Result<(), Error> {
    let settings = Settings::parse("structure", [("MZT-T009", "warning"), ("MZT-X002", "off")])?;
    assert_eq!(settings.layer, Layer::Structure, "layer");
    assert_eq!(
        "MZT-T009"
            .parse::<Code>()
            .map(|code| settings.config.severity_of(code)),
        Ok(Some(Severity::Warning)),
        "override"
    );
    assert_eq!(
        settings.config.severity_of(Code::CvUnused),
        None,
        "disabled"
    );
    assert_eq!(
        Settings::parse("all", []),
        Err(Error::Layer("all".to_owned())),
        "unknown layer"
    );
    assert_eq!(
        Settings::parse("syntax", [("MZT-T009", "loud")]),
        Err(Error::Severity("loud".to_owned())),
        "bad level"
    );
    assert_eq!(
        Settings::default().named_layer("syntax").map(|s| s.layer),
        Ok(Layer::Syntax),
        "named layer"
    );
    Ok(())
}

#[test]
fn canonical_and_inspect_take_bytes() {
    assert_eq!(
        canonical(BASE.as_bytes(), Format::Tsv).as_deref(),
        Ok(BASE),
        "canonical TSV is a fixed point"
    );
    assert_eq!(
        canonical(BASE_JSON.as_bytes(), Format::Json),
        convert(BASE_JSON.as_bytes(), Format::Json, Format::Json, false),
        "canonical is convert to the same format"
    );
    assert_eq!(
        inspect(BASE.as_bytes(), Format::Tsv),
        facts(&read_borrowed(BASE.as_bytes(), Format::Tsv)),
        "inspect is facts of the read document"
    );
}

#[test]
fn reusable_vocabularies_match_one_shot_and_honor_synonyms() {
    use mztab_m::cv::TermLookup as _;
    use mztab_m_api::{Vocabularies, check_with, validate_json_with, validate_with};

    let ms = "ontology: ms\ndata-version: 4.2.17\n\n\
              [Term]\nid: MS:1000133\nname: collision-induced dissociation\nsynonym: \"CID\" EXACT []\n";
    let uo = "ontology: uo\n\n[Term]\nid: UO:0000010\nname: second\n";
    let vocab = Vocabularies::parse(&[ms, uo]);
    assert_eq!(vocab.len(), 2);
    assert!(!vocab.is_empty());
    assert_eq!(vocab.term_count(), 2);
    assert!(Vocabularies::empty().is_empty());
    assert!(vocab.covers("MS") && vocab.covers("UO"));
    assert!(vocab.has_synonym("MS:1000133", "cid"));
    assert_eq!(vocab.version("MS"), Some("4.2.17"));
    assert_eq!(
        vocab.term("MS:1000133").map(|t| t.name),
        Some("collision-induced dissociation")
    );
    assert!(!vocab.is_descendant("MS:1000133", "MS:1000133"));

    let doc = b"MTD\tmzTab-version\t2.1.0-M\nMTD\tcustom[1]\t[MS, MS:1000133, CID, ]\nMTD\tcustom[2]\t[MS, MS:1000133, wrong, ]\n";
    let parsed = read_borrowed(doc, Format::Tsv);
    let settings = Settings::default();
    assert_eq!(
        validate_with(&parsed, &settings, &vocab),
        mztab_m_api::validate(&parsed, &settings, &[ms, uo])
    );
    assert_eq!(
        check_with(doc, Format::Tsv, &vocab, &settings),
        check(doc, Format::Tsv, &[ms, uo], &settings)
    );
    assert_eq!(
        validate_json_with(doc, Format::Tsv, &vocab, &settings),
        mztab_m_api::validate_json(doc, Format::Tsv, &[ms, uo], &settings)
    );
    let findings = validate_with(&parsed, &settings, &vocab);
    assert_eq!(
        findings.iter().filter(|f| f.code == Code::TermName).count(),
        1,
        "exact synonym CID passes, wrong name triggers MZT-X005: {findings:?}"
    );
    let structure_only = Settings::default()
        .named_layer("structure")
        .expect("structure layer");
    assert!(
        validate_with(&parsed, &structure_only, &vocab)
            .iter()
            .all(|f| f.code.layer() != Layer::Semantic),
        "structure layer skips semantic checks"
    );
}

#[test]
fn batch_findings_json_formats_empty_and_escaped_entries() {
    let empty: &[(&str, &mztab_m_api::Findings)] = &[];
    assert_eq!(mztab_m_api::batch_findings_json(empty), "[]");

    let ok = mztab_m_api::Findings::new();
    let bad_parsed = read_borrowed(b"MTD\tmzTab-version\t2.1\n", Format::Tsv);
    let bad = mztab_m_api::validate_with(
        &bad_parsed,
        &Settings::default(),
        &mztab_m_api::Vocabularies::empty(),
    );
    let json = mztab_m_api::batch_findings_json(&[("a\"b.mztab", &ok), ("bad.mztab", &bad)]);
    assert!(
        json.starts_with(
            r#"[{"file":"a\"b.mztab","findings":[]},{"file":"bad.mztab","findings":["#
        )
    );
    assert!(json.ends_with("]}]"));
}
