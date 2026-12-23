//! The validation API: configuration, layers, and where findings point.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::cv::NoTerms;
use mztab_m::validate::{self, Config};
use mztab_m::{Cell, Code, Location, MzTab, Raw, Severity, SourceLayout, parse};

const BASE: &str = include_str!("golden/full.canonical.mztab");

fn with(code: Code, findings: &mztab_m::Findings) -> Vec<String> {
    findings
        .iter()
        .filter(|f| f.code == code)
        .map(ToString::to_string)
        .collect()
}

#[test]
fn config_overrides_and_disables() {
    let input = "MTD\tmzTab-version\t2.2.0-M\nMTD\ttitle\t t\n";
    let default = validate::all(input, &Config::default(), &NoTerms);
    assert_eq!(
        default
            .iter()
            .find(|f| f.code == Code::UnknownVersion)
            .map(|f| f.severity),
        Some(Severity::Warning),
        "default severity"
    );
    let config = Config::default()
        .with_severity(Code::UnknownVersion, Severity::Error)
        .without(Code::CellWhitespace);
    let configured = validate::all(input, &config, &NoTerms);
    assert_eq!(
        configured
            .iter()
            .find(|f| f.code == Code::UnknownVersion)
            .map(|f| f.severity),
        Some(Severity::Error),
        "overridden"
    );
    assert!(
        with(Code::CellWhitespace, &configured).is_empty(),
        "disabled"
    );
    assert_eq!(
        config.severity_of(Code::CellWhitespace),
        None,
        "disabled severity"
    );
    assert!(
        !with(
            Code::CellWhitespace,
            &validate::syntax(input, &Config::default())
        )
        .is_empty(),
        "syntax layer"
    );
    assert!(
        with(Code::CellWhitespace, &validate::syntax(input, &config)).is_empty(),
        "syntax configured"
    );
}

#[test]
fn all_reports_invalid_values_once() {
    let input = BASE.replace("MTD\tmzTab-version\t2.1.0-M", "MTD\tmzTab-version\t2.1");
    let findings = validate::all(&input, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::VersionSyntax, &findings).len(),
        1,
        "reader reports it"
    );
    assert!(
        with(Code::InvalidValue, &findings).is_empty(),
        "not reported again"
    );
    let model = parse(&input).mztab;
    let structure = validate::structure(&model, &Config::default());
    assert_eq!(
        with(Code::InvalidValue, &structure).len(),
        1,
        "structure alone reports it"
    );
}

#[test]
fn findings_on_read_models_point_at_text() {
    let input = BASE
        .replace(
            "MTD\tcontact[1]-orcid\t0000-0002-1825-0097",
            "MTD\tcontact[1]-orcid\tnope",
        )
        .replace(
            "MTD\tprotocol[1]-type\t[OBI, OBI:0302884, extraction, ]\n",
            "",
        );
    let findings = validate::all(&input, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::Orcid, &findings),
        ["error[MZT-T034] line 17, column 22, cell 3: ORCID does not match `0000-0000-0000-000X`"],
        "value cell"
    );
    let protocol = with(Code::MissingField, &findings);
    assert_eq!(protocol.len(), 1, "one missing field");
    assert!(
        protocol
            .iter()
            .all(|f| f.contains("cell 2") && f.contains("`protocol[1]-type`")),
        "element line: {protocol:?}"
    );
}

#[test]
fn findings_on_models_built_in_code_carry_model_paths() {
    let mut model = parse(BASE).mztab;
    model.layout = SourceLayout::default();
    if let Some(row) = model.sme.as_mut().and_then(|t| t.rows.first_mut()) {
        row.rank = Cell::Null;
    }
    model.metadata.title = Some(Cell::Invalid(Raw::new("x")));
    if let Some(table) = &mut model.smf {
        table.rows.clear();
    }
    let findings = validate::structure(&model, &Config::default());
    let at = |code| {
        findings
            .iter()
            .find(|f| f.code == code)
            .map(|f| f.location.to_string())
    };
    assert_eq!(at(Code::NullValue).as_deref(), Some("sme[1][18]"), "cell");
    assert_eq!(
        at(Code::InvalidValue).as_deref(),
        Some("metadata.title"),
        "key"
    );
    assert_eq!(
        at(Code::EmptyTable).as_deref(),
        Some("smf.header"),
        "header"
    );
    let empty = validate::structure(&MzTab::default(), &Config::default());
    assert!(
        empty.iter().all(|f| f.location == Location::Document),
        "missing fields of an empty model"
    );
}

#[test]
fn an_invalid_unit_is_located_at_its_own_line_of_its_table() {
    let mut model = parse(BASE).mztab;
    model.layout = SourceLayout::default();
    let invalid = || Cell::Invalid(Raw::new("x"));
    model
        .metadata
        .colunit_small_molecule_feature
        .push(invalid());
    model
        .metadata
        .colunit_small_molecule_evidence
        .push(invalid());
    let findings = validate::structure(&model, &Config::default());
    let at: Vec<String> = findings
        .iter()
        .filter(|f| f.code == Code::InvalidValue)
        .map(|f| f.location.to_string())
        .collect();
    assert_eq!(
        at,
        [
            "metadata.colunit-small_molecule_feature[2]",
            "metadata.colunit-small_molecule_evidence[2]",
        ]
    );
}

#[test]
fn version_two_requires_its_fields_whatever_tables_are_present() {
    let only_metadata: String = BASE
        .replace("MTD\tmzTab-version\t2.1.0-M", "MTD\tmzTab-version\t2.0.0-M")
        .lines()
        .filter(|l| {
            l.starts_with("MTD\t")
                && !l.starts_with("MTD\tmzTab-profile\t")
                && !l.starts_with("MTD\tsmall_molecule-quantification_unit\t")
                && !l.starts_with("MTD\tsmall_molecule_feature-quantification_unit\t")
        })
        .flat_map(|l| [l, "\n"])
        .collect();
    let findings = validate::all(&only_metadata, &Config::default(), &NoTerms);
    let missing: Vec<String> = findings
        .iter()
        .filter(|f| f.code == Code::MissingField)
        .map(|f| f.detail.to_string())
        .collect();
    assert!(
        missing
            .iter()
            .any(|d| d.contains("small_molecule-quantification_unit")),
        "{missing:?}"
    );
    assert!(
        !missing
            .iter()
            .any(|d| d.contains("small_molecule_feature-quantification_unit")),
        "{missing:?}"
    );
}

#[test]
fn more_model_paths() {
    let mut model = parse(BASE).mztab;
    model.layout = SourceLayout::default();
    let units = &mut model.metadata.colunit_small_molecule;
    if let Some(unit) = units.get_mut(1) {
        *unit = Cell::Invalid(Raw::new("x"));
    }
    if let Some(table) = &mut model.sml {
        let unknown = mztab_m::Column::Abundance(mztab_m::AbundanceColumn::Assay(
            mztab_m::AssayId::new(9).expect("non-zero"),
        ));
        table.header.columns.push(unknown);
    }
    model.metadata.cv = mztab_m::IndexMap::new();
    let cv = mztab_m::Cv {
        label: Some(Cell::Value(mztab_m::Text::new("MS").expect("valid"))),
        ..mztab_m::Cv::default()
    };
    model
        .metadata
        .cv
        .insert(mztab_m::CvId::new(1).expect("non-zero"), cv);
    let findings = validate::structure(&model, &Config::default());
    let at = |code| {
        findings
            .iter()
            .find(|f| f.code == code)
            .map(|f| f.location.to_string())
    };
    assert_eq!(
        at(Code::InvalidValue).as_deref(),
        Some("metadata.colunit-small_molecule[2]"),
        "nth"
    );
    assert_eq!(
        at(Code::DanglingReference).as_deref(),
        Some("sml.header[19]"),
        "column"
    );
    assert_eq!(
        at(Code::MissingField).as_deref(),
        Some("metadata.cv[1]"),
        "element"
    );
}

#[test]
fn findings_without_a_source_line_fall_back() {
    let mut model = parse(BASE).mztab;
    model.metadata.title = Some(Cell::Invalid(Raw::new("x")));
    model.metadata.uri = mztab_m::IndexMap::new();
    let findings = validate::structure(&model, &Config::default());
    let invalid = findings
        .iter()
        .find(|f| f.code == Code::InvalidValue)
        .map(|f| f.location.clone());
    assert!(
        matches!(invalid, Some(Location::Text { line: 4, .. })),
        "title is still on line 4: {invalid:?}"
    );

    let mut table_only = parse("SFH\tSMF_ID\n").mztab;
    table_only.metadata.title = Some(Cell::Invalid(Raw::new("x")));
    let findings = validate::structure(&table_only, &Config::default());
    let invalid = findings
        .iter()
        .find(|f| f.code == Code::InvalidValue)
        .map(|f| f.location.clone());
    assert_eq!(
        invalid,
        Some(Location::Document),
        "no metadata line to point at"
    );

    // Comments alone (as a JSON-read model keeps them) are no layout to
    // locate by: model paths.
    let mut comment_only = parse("COM\tx\n").mztab;
    comment_only.metadata.title = Some(Cell::Invalid(Raw::new("x")));
    let findings = validate::structure(&comment_only, &Config::default());
    let invalid = findings
        .iter()
        .find(|f| f.code == Code::InvalidValue)
        .map(|f| f.location.to_string());
    assert_eq!(invalid.as_deref(), Some("metadata.title"), "model path");

    let mut added = parse("MTD\tmzTab-ID\tx\n").mztab;
    added.metadata.description = Some(Cell::Invalid(Raw::new("y")));
    let findings = validate::structure(&added, &Config::default());
    let invalid = findings
        .iter()
        .find(|f| f.code == Code::InvalidValue)
        .map(|f| f.location.clone());
    assert_eq!(
        invalid,
        Some(Location::text(1, 1).with_cell(1)),
        "added after reading: first metadata line"
    );
}

/// Any table type can hold any column kind (a model built in code can put
/// an SME confidence column in SML); the validator checks them all.
#[test]
fn every_column_kind_is_checked_in_any_table() {
    use mztab_m::{AbundanceColumn, AssayId, Column, IdConfidenceMeasureId};
    let mut model = parse(BASE).mztab;
    if let Some(table) = &mut model.sml {
        table
            .header
            .columns
            .push(Column::Abundance(AbundanceColumn::Assay(
                AssayId::new(1).expect("non-zero"),
            )));
        table.header.columns.push(Column::IdConfidence(
            IdConfidenceMeasureId::new(9).expect("non-zero"),
        ));
        table.header.columns.push(Column::Unknown(Raw::new("odd")));
    }
    let findings = validate::structure(&model, &Config::default());
    let codes: Vec<Code> = findings.iter().map(|f| f.code).collect();
    assert_eq!(
        codes,
        [
            Code::ColumnOrder,
            Code::OptColumnPosition,
            Code::UnknownColumn,
            Code::DanglingReference,
        ],
        "pushed columns trigger order, opt position, wrong section, and dangling id_confidence_measure[9]: {codes:?}"
    );
}

#[test]
fn version_two_files_skip_profile_errors() {
    let input = BASE
        .replace("MTD\tmzTab-version\t2.1.0-M", "MTD\tmzTab-version\t2.0.0-M")
        .replace("MTD\tmzTab-profile\tM+S+F+E\n", "");
    let without_smf: String = input
        .lines()
        .filter(|l| !l.starts_with("SFH\t") && !l.starts_with("SMF\t"))
        .flat_map(|l| [l, "\n"])
        .collect();
    let findings = validate::all(&without_smf, &Config::default(), &NoTerms);
    let codes: Vec<Code> = findings.iter().map(|f| f.code).collect();
    assert!(
        !codes.contains(&Code::ProhibitedProfile),
        "2.0 has no profiles: {codes:?}"
    );
    assert!(
        !codes.contains(&Code::ProfileInferred),
        "nothing to infer: {codes:?}"
    );
    let with_21_tags = BASE
        .replace("MTD\tmzTab-version\t2.1.0-M", "MTD\tmzTab-version\t2.0.0-M")
        .replace("MTD\tmzTab-profile\tM+S+F+E\n", "MTD\tmzTab-profile\tM+S\n");
    let mut stripped_sme_doc: String = with_21_tags
        .lines()
        .filter(|l| !l.starts_with("SEH\t") && !l.starts_with("SME\t"))
        .flat_map(|l| [l, "\n"])
        .collect();
    if !stripped_sme_doc.contains("MTD\tcolunit-small_molecule_evidence\t") {
        stripped_sme_doc.push_str(
            "MTD\tcolunit-small_molecule_evidence\texp_mass_to_charge=[UO, UO:0000186, dimensionless unit, ]\n",
        );
    }
    let v2_tags_findings = validate::all(&stripped_sme_doc, &Config::default(), &NoTerms);
    for skipped in [
        Code::ProhibitedProfile,
        Code::ProfileMismatch,
        Code::ProfileField,
        Code::DiscouragedProfile,
        Code::ProfileValue,
    ] {
        assert!(
            !v2_tags_findings.iter().any(|f| f.code == skipped),
            "2.0 skips {skipped:?}: {v2_tags_findings:?}"
        );
    }
    assert!(
        v2_tags_findings
            .iter()
            .any(|f| f.code == Code::ProfileInferred),
        "2.0 with SML+SMF still learns ProfileInferred: {v2_tags_findings:?}"
    );
    assert_eq!(
        Config::default().severity_of(Code::MissingField),
        Some(Severity::Error),
        "default"
    );
}

#[test]
fn details_render() {
    use mztab_m::{Detail, Finding, Profile, ProhibitedProfile};
    let render =
        |detail| Finding::new(Code::ProfileInferred, Location::Document, detail).to_string();
    assert!(
        render(Detail::Profile(Profile::MF)).ends_with(": profile `M+F`"),
        "profile"
    );
    assert!(
        render(Detail::Prohibited(ProhibitedProfile::ME)).ends_with(": tables `M+E`"),
        "prohibited"
    );
    assert!(
        render(Detail::Label("x[1]".into())).ends_with(": `x[1]`"),
        "label"
    );
    assert!(
        render(Detail::Key(mztab_m::MtdKey::Title)).ends_with(": `title`"),
        "key"
    );
    assert!(
        render(Detail::Term {
            accession: "MS:1".into(),
            name: Some("x".into()),
            rule: Some("r"),
        })
        .ends_with(": `MS:1` is `x` (rule `r`)"),
        "term"
    );
}

/// Table findings on a read model point into the header and row lines
/// (rendered by the writer, as canonical lines keep no source text).
#[test]
fn table_findings_on_read_models_point_at_text() {
    let lines: Vec<String> = BASE
        .lines()
        .map(|l| {
            let l = if l.starts_with("SMF\t2\t") {
                l.replacen("203.0526", "null", 1)
            } else if l.starts_with("SME\t2\t") {
                l.replacen("181.0709\t1\t181.0707", "181.0709\tnull\t181.0707", 1)
            } else {
                l.to_owned()
            };
            if l.starts_with("SFH\t") {
                format!("{l}\topt_assay[9]_x")
            } else if l.starts_with("SMF\t") {
                format!("{l}\tnull")
            } else {
                l
            }
        })
        .collect();
    let input = lines.join("\n") + "\n";
    let findings = validate::all(&input, &Config::default(), &NoTerms);
    let at = |code| -> Vec<Location> {
        findings
            .iter()
            .filter(|f| f.code == code)
            .map(|f| f.location.clone())
            .collect()
    };
    assert_eq!(
        at(Code::DanglingReference),
        [Location::text(133, 242).with_cell(15)],
        "SMF header column"
    );
    assert_eq!(
        at(Code::NullValue),
        [
            Location::text(135, 27).with_cell(7),
            Location::text(139, 65).with_cell(13),
        ],
        "SMF and SME cells"
    );
}

/// The semantic layer on a model built in code: a CV with no version is
/// not compared, and the empty lookup judges nothing.
#[test]
fn semantic_on_models_built_in_code() {
    use mztab_m::cv::{NoTerms, TermLookup, rules};
    let mut model = MzTab::default();
    let cv = mztab_m::Cv {
        label: Some(Cell::Value(mztab_m::Text::new("MS").expect("valid"))),
        ..mztab_m::Cv::default()
    };
    model
        .metadata
        .cv
        .insert(mztab_m::CvId::new(1).expect("non-zero"), cv);
    let findings = validate::semantic(&model, &Config::default(), &NoTerms);
    let codes: Vec<Code> = findings.iter().map(|f| f.code).collect();
    assert_eq!(codes, [Code::CvUnused], "only the unused CV");
    assert_eq!(NoTerms.term("MS:1"), None, "no term");
    assert!(!NoTerms.is_descendant("MS:1", "MS:2"), "no ancestors");
    let names: Vec<String> = rules().iter().map(|r| r.target.to_string()).collect();
    for (i, name) in names.iter().enumerate() {
        assert!(
            !name.is_empty() && !names.iter().skip(i + 1).any(|n| n == name),
            "{name}: distinct field names"
        );
    }
}

#[test]
fn synthetic_mtd_table_lines_are_ignored_in_location_index() {
    use mztab_m::{LineContent, LineEnding, Location, Section, SourceLine};
    let mut mztab = MzTab::default();
    mztab.layout.lines.push(SourceLine {
        content: LineContent::Header(Section::Mtd),
        ending: LineEnding::Lf,
        verbatim: None,
    });
    mztab.layout.lines.push(SourceLine {
        content: LineContent::Row(Section::Mtd),
        ending: LineEnding::Lf,
        verbatim: None,
    });
    let findings = validate::structure(&mztab, &Config::default());
    assert!(
        findings.iter().all(|f| f.location == Location::Document),
        "non-table layout sections do not map to table lines"
    );
}

#[test]
fn theoretical_neutral_mass_and_missing_ambiguity_col() {
    // Mixed invalid + scientific item in SML theoretical_neutral_mass emits one InvalidValue.
    let mixed = BASE.replace("180.0634|null", "bad|1e5");
    let model = parse(&mixed).mztab;
    let findings = validate::structure(&model, &Config::default());
    let t028_on_mass = findings
        .iter()
        .filter(|f| f.code == Code::InvalidValue && f.location.to_string().contains("cell 10"))
        .count();
    assert_eq!(t028_on_mass, 1, "one InvalidValue per cell: {findings:?}");

    // Missing SME_ID_REF_ambiguity_code column does not emit AmbiguityCode past the header.
    let no_amb = BASE
        .replace("\tSME_ID_REF_ambiguity_code\t", "\t")
        .replace("SMF\t1\t1|2\t1\t", "SMF\t1\t1|2\t")
        .replace("SMF\t2\tnull\tnull\t", "SMF\t2\tnull\t");
    let model = parse(&no_amb).mztab;
    let findings = validate::structure(&model, &Config::default());
    assert!(
        !findings.iter().any(|f| f.code == Code::AmbiguityCode),
        "missing ambiguity column should not emit AmbiguityCode: {findings:?}"
    );
}

#[test]
fn validate_parsed_matches_layer_functions() {
    use mztab_m::Layer;
    use mztab_m::cv::NoTerms;

    let broken = "MTD\tmzTab-version\t2.1\nMTD\tinstrument[1]-name\t[MS, MS:1, x, ]\n";
    let doc = parse(broken);
    let config = Config::default().with_severity(Code::MissingField, Severity::Warning);

    assert_eq!(
        validate::parsed(&doc, Layer::Syntax, &config, &NoTerms),
        validate::syntax(broken, &config),
        "syntax layer"
    );
    let structure_parsed = validate::parsed(&doc, Layer::Structure, &config, &NoTerms);
    let mut expected_structure = validate::syntax(broken, &config).into_vec();
    expected_structure.extend(
        validate::structure(&doc.mztab, &config)
            .into_vec()
            .into_iter()
            .filter(|f| f.code != Code::InvalidValue),
    );
    assert_eq!(
        structure_parsed.into_vec(),
        expected_structure,
        "structure layer"
    );
    assert_eq!(
        validate::parsed(&doc, Layer::Semantic, &config, &NoTerms),
        validate::all(broken, &config, &NoTerms),
        "semantic layer matches all"
    );
}

#[test]
fn sml_parallel_list_lengths() {
    for (old, short, long) in [
        ("C6H12O6|null", "C6H12O6", "C6H12O6|C6H12O6|C6H12O6"),
        ("OC1OC(CO)C(O)C(O)C1O|null", "CCO", "CCO|CCC|CCCC"),
        (
            "InChI=1S/C6H12O6/c7-1-2-3(8)4(9)5(10)6(11)12-2/h2-11H,1H2|null",
            "InChI=1S/CH4/h1H4",
            "InChI=1S/CH4/h1H4|InChI=1S/C2H6/c1-2/h1-2H3|null",
        ),
        ("Glucose|null", "Glucose", "Glucose|Fructose|Galactose"),
        (
            "https://hmdb.ca/metabolites/HMDB0000122|null",
            "https://example.org/1",
            "https://example.org/1|https://example.org/2|null",
        ),
        ("180.0634|null", "180.0634", "180.0634|180.0634|180.0634"),
    ] {
        for (replacement, label) in [
            (short, "1 items, expected 2"),
            (long, "3 items, expected 2"),
        ] {
            let input = BASE.replace(old, replacement);
            assert_ne!(input, BASE, "replace pattern `{old}` must match BASE");
            let findings = validate::all(&input, &Config::default(), &NoTerms);
            let hits: Vec<String> = with(Code::SmlListLength, &findings);
            assert_eq!(
                hits.len(),
                1,
                "expected 1 SmlListLength for {old}: {hits:?}"
            );
            assert!(
                hits.first().is_some_and(|s| s.contains(label)),
                "expected `{label}` in {hits:?}"
            );
        }
    }

    // `database_identifier = null` compares non-null parallel columns against each other.
    let null_db_single = BASE.replace("SML\t2\t2\tnull\tnull", "SML\t2\t2\tnull\tC6H12O6");
    assert_ne!(null_db_single, BASE, "null_db_single must match BASE");
    assert_eq!(
        with(
            Code::SmlListLength,
            &validate::all(&null_db_single, &Config::default(), &NoTerms),
        ),
        Vec::<String>::new(),
        "null db with single non-null parallel column is consistent"
    );
    let null_db_mismatch = BASE.replace(
        "SML\t2\t2\tnull\tnull\tnull",
        "SML\t2\t2\tnull\tC6H12O6\tC|C",
    );
    assert_ne!(null_db_mismatch, BASE, "null_db_mismatch must match BASE");
    let hits = with(
        Code::SmlListLength,
        &validate::all(&null_db_mismatch, &Config::default(), &NoTerms),
    );
    assert_eq!(
        hits.len(),
        1,
        "null db with mismatched parallel lists: {hits:?}"
    );
    assert!(
        hits.first()
            .is_some_and(|s| s.contains("2 items, expected 1")),
        "expected `2 items, expected 1` in {hits:?}"
    );

    // Null parallel columns on a 2-entry row are allowed.
    let null_cols = BASE
        .replace("C6H12O6|null", "null")
        .replace("180.0634|null", "null");
    assert_eq!(
        with(
            Code::SmlListLength,
            &validate::all(&null_cols, &Config::default(), &NoTerms)
        ),
        Vec::<String>::new(),
        "null parallel columns are allowed"
    );

    // Invalid `database_identifier` skips list-length checks.
    let mut model = parse(BASE).mztab;
    if let Some(table) = &mut model.sml
        && let Some(row) = table.rows.first_mut()
    {
        row.database_identifier = Cell::Invalid(Raw::new("bad\tcell"));
        row.chemical_formula = Cell::Value(vec![Cell::Value(
            mztab_m::Text::new("C6H12O6").expect("valid"),
        )]);
    }
    let invalid_db_hits = with(
        Code::SmlListLength,
        &validate::structure(&model, &Config::default()),
    );
    assert!(
        invalid_db_hits.is_empty(),
        "invalid database_identifier skips list-length check: {invalid_db_hits:?}"
    );
}

#[test]
fn charge_rejects_zero_and_allows_signed_in_smf_and_sme() {
    let feature_zero = BASE.replace(
        "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t1\t",
        "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t0\t",
    );
    let evidence_zero = BASE.replace(
        "\t[M+H]1+\t181.0709\t1\t181.0707\t",
        "\t[M+H]1+\t181.0709\t0\t181.0707\t",
    );
    assert_ne!(feature_zero, BASE, "SMF replacement must match");
    assert_ne!(evidence_zero, BASE, "SME replacement must match");
    for (label, doc) in [("SMF", feature_zero), ("SME", evidence_zero)] {
        let findings = validate::all(&doc, &Config::default(), &NoTerms);
        let hits = with(Code::ChargeZero, &findings);
        assert_eq!(
            hits.len(),
            1,
            "{label} charge=0 must emit MZT-T040: {findings:?}"
        );
    }

    let signed = BASE
        .replace(
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t1\t",
            "SMF\t1\t1|2\t1\t[M+H]1+\t[, , monoisotopic, ]\t181.0709\t-1\t",
        )
        .replace(
            "\t[M+H]1+\t181.0709\t1\t181.0707\t",
            "\t[M+H]1+\t181.0709\t-2\t181.0707\t",
        );
    assert_ne!(signed, BASE, "signed replacement must match");
    let signed_findings = validate::all(&signed, &Config::default(), &NoTerms);
    assert!(
        signed_findings.is_empty(),
        "signed charges should validate cleanly: {signed_findings:?}"
    );
}

#[test]
fn a_parameter_error_after_a_spaced_separator_is_located_in_its_item() {
    let line = "MTD\tms_run[1]-parameters\t[, , gradient, 30 min]";
    let text = BASE.replace(line, &format!("{line} |  [MS, , half, ]"));
    let findings = validate::all(&text, &Config::default(), &NoTerms);
    let at: Vec<Location> = findings
        .iter()
        .filter(|f| f.code == Code::ParamSyntax)
        .map(|f| f.location.clone())
        .collect();
    // 1-based column of the label that lacks its accession.
    let column = u32::try_from(line.len() + " |  [".len() + 1).expect("short line");
    assert_eq!(at, [Location::text(36, column).with_cell(3)]);
}

#[test]
fn a_malformed_spectrum_reference_is_an_error_only_under_2_1_rules() {
    let malformed = BASE.replace(
        "ms_run[1]:controllerType=0 controllerNumber=1 scan=200",
        "ms_run[1]:scan=200",
    );
    for (version, severity) in [("2.1.0-M", Severity::Error), ("2.0.0-M", Severity::Warning)] {
        let text = malformed.replace(
            "mzTab-version\t2.1.0-M",
            &format!("mzTab-version\t{version}"),
        );
        let findings = validate::all(&text, &Config::default(), &NoTerms);
        let found: Vec<Severity> = findings
            .iter()
            .filter(|f| f.code == Code::SpectraRefFormat)
            .map(|f| f.severity)
            .collect();
        assert_eq!(found, [severity], "{version}");
    }
}

#[test]
fn bare_ms_run_spectra_ref_validation() {
    let bare_ok = BASE.replace(
        "ms_run[1]:controllerType=0 controllerNumber=1 scan=200",
        "ms_run[1]",
    );
    let ok_findings = validate::all(&bare_ok, &Config::default(), &NoTerms);
    assert!(
        ok_findings.is_empty(),
        "bare ms_run[1] skips nativeID format check: {ok_findings:?}"
    );

    let bare_dangling = BASE.replace(
        "ms_run[1]:controllerType=0 controllerNumber=1 scan=200",
        "ms_run[99]",
    );
    let dangling_findings = validate::all(&bare_dangling, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::DanglingReference, &dangling_findings).len(),
        1,
        "bare ms_run[99] triggers DanglingReference: {dangling_findings:?}"
    );
    assert!(
        with(Code::SpectraRefFormat, &dangling_findings).is_empty(),
        "bare ms_run[99] must not trigger SpectraRefFormat"
    );

    let trailing_colon = BASE.replace(
        "ms_run[1]:controllerType=0 controllerNumber=1 scan=200",
        "ms_run[1]:",
    );
    let colon_findings = validate::all(&trailing_colon, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::TextCell, &colon_findings).len(),
        1,
        "ms_run[1]: triggers TextCell: {colon_findings:?}"
    );
}

#[test]
fn malformed_study_variable_and_ms_run_metadata() {
    let sv_doc = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "MTD\tmzTab-ID\tSV-ERR\n",
        "MTD\tms_run[1]-location\tnot a uri\n",
        "MTD\tms_run[1]-instrument_ref\tinstrument[9]\n",
        "MTD\tms_run[1]-hash\tdeadbeef\n",
        "MTD\tstudy_variable[1]\tnot_a_param\n",
        "MTD\tstudy_variable[3]\t[,,Group3,]\n",
        "MTD\tstudy_variable_group[1]\t[,,Group,]\n",
        "MTD\tstudy_variable_group[1]-datatype\tParameter\n",
        "MTD\tstudy_variable_group[1]-study_variable_refs\tstudy_variable[1]|study_variable[99]\n",
    );
    let findings = validate::all(sv_doc, &Config::default(), &NoTerms);
    for expected in [
        Code::Uri,
        Code::HashMethod,
        Code::StudyVariableDatatype,
        Code::IndexGap,
        Code::StudyVariableGrouping,
        Code::DanglingReference,
    ] {
        assert!(
            findings.iter().any(|f| f.code == expected),
            "expected {expected:?} in {findings:?}"
        );
    }
    assert_eq!(
        with(Code::DanglingReference, &findings).len(),
        2,
        "both instrument[9] and study_variable[99] dangle: {findings:?}"
    );
}

#[test]
fn opt_column_grammar_and_orcid_mod11_2() {
    use mztab_m::{Column, OptTarget, SmlColumn};

    // Valid `opt_` names, including literal `null` and `[A-Za-z0-9_\-\[\]:]`.
    let good = concat!(
        "SMH\tSML_ID\topt_global_null\topt_assay[1]_null\t",
        "opt_ms_run[1]_cv_MS:1002217_decoy-peptide[0]\n",
        "SML\t1\tv1\tv2\tv3\n",
    );
    let parsed_good = parse(good);
    assert!(
        parsed_good.findings.is_empty(),
        "valid opt_ suffixes parse cleanly: {:?}",
        parsed_good.findings
    );
    let sml_cols = &parsed_good.mztab.sml.as_ref().expect("sml").header.columns;
    assert_eq!(
        sml_cols.get(1).and_then(|c| match c {
            Column::Opt(o) => Some((o.target, o.name.as_str())),
            _ => None,
        }),
        Some((OptTarget::Global, "null")),
        "opt_global_null preserves literal `null` suffix"
    );
    assert_eq!(
        sml_cols.get(2).and_then(|c| match c {
            Column::Opt(o) => Some((o.target, o.name.as_str())),
            _ => None,
        }),
        Some((
            OptTarget::Assay(mztab_m::AssayId::new(1).expect("id")),
            "null"
        )),
        "opt_assay[1]_null preserves literal `null` suffix"
    );
    assert_eq!(
        sml_cols.get(3).and_then(|c| match c {
            Column::Opt(o) => Some(o.name.as_str()),
            _ => None,
        }),
        Some("cv_MS:1002217_decoy-peptide[0]"),
        "allowed punctuation preserved"
    );

    // Invalid `opt_` suffixes become `Column::Unknown` and report `Code::UnknownColumn`.
    let bad = "SMH\tSML_ID\topt_global_\topt_global_bad$char\topt_global_a b\topt_global_a.b\topt_global_é\n";
    let parsed_bad = parse(bad);
    assert_eq!(
        parsed_bad
            .findings
            .iter()
            .filter(|f| f.code == Code::UnknownColumn)
            .count(),
        5,
        "all 5 invalid opt_ suffixes emit UnknownColumn: {:?}",
        parsed_bad.findings
    );
    let cols = &parsed_bad.mztab.sml.as_ref().expect("sml").header.columns;
    assert!(matches!(
        cols.first(),
        Some(Column::Stable(SmlColumn::SmlId))
    ));
    assert!(
        cols.iter().skip(1).all(|c| matches!(c, Column::Unknown(_))),
        "invalid opt_ columns stay Column::Unknown"
    );

    // Invalid Mod 11-2 check digit reports Code::Orcid.
    let bad_orcid = BASE.replace("0000-0002-1825-0097", "0000-0002-1825-0098");
    let orcid_findings = validate::all(&bad_orcid, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::Orcid, &orcid_findings).len(),
        1,
        "bad check digit emits Orcid: {orcid_findings:?}"
    );
}

#[test]
fn orphan_colunits_emit_profile_field() {
    for (header_prefix, row_prefix, key) in [
        ("SMH\t", "SML\t", "colunit-small_molecule`"),
        ("SFH\t", "SMF\t", "colunit-small_molecule_feature`"),
        ("SEH\t", "SME\t", "colunit-small_molecule_evidence`"),
    ] {
        let stripped: String = BASE
            .lines()
            .filter(|l| !l.starts_with(header_prefix) && !l.starts_with(row_prefix))
            .flat_map(|l| [l, "\n"])
            .collect();
        let findings = validate::all(&stripped, &Config::default(), &NoTerms);
        assert!(
            findings
                .iter()
                .any(|f| f.code == Code::ProfileField && f.to_string().contains(key)),
            "orphan {key} emits ProfileField: {findings:?}"
        );
    }
}

#[test]
fn metadata_mandatory_edge_cases() {
    // ms_run[1]-location = null is valid placeholder per spec.
    let null_loc = BASE.replace(
        "MTD\tms_run[1]-location\tfile:///data/run1.mzML",
        "MTD\tms_run[1]-location\tnull",
    );
    let f_loc = validate::all(&null_loc, &Config::default(), &NoTerms);
    assert!(
        with(Code::MissingField, &f_loc).is_empty(),
        "null ms_run location is valid placeholder: {f_loc:?}"
    );

    // "no database" accepts prefix = null and uri = null, rejects non-null values,
    // and reports omitted fields as MissingField.
    let no_db_ok = BASE
        .replace(
            "MTD\tdatabase[1]\t[MIRIAM, MIR:00100079, HMDB, ]",
            "MTD\tdatabase[1]\t[, , \"no database\", null]",
        )
        .replace(
            "MTD\tdatabase[1]-prefix\tHMDB",
            "MTD\tdatabase[1]-prefix\tnull",
        )
        .replace(
            "MTD\tdatabase[1]-uri\thttps://hmdb.ca",
            "MTD\tdatabase[1]-uri\tnull",
        );
    let f_no_db_ok = validate::all(&no_db_ok, &Config::default(), &NoTerms);
    assert!(
        with(Code::MissingField, &f_no_db_ok).is_empty()
            && with(Code::InvalidValue, &f_no_db_ok).is_empty(),
        "valid no-database metadata: {f_no_db_ok:?}"
    );
    let no_db_bad_val = no_db_ok.replace(
        "MTD\tdatabase[1]-prefix\tnull",
        "MTD\tdatabase[1]-prefix\tCHEBI",
    );
    let f_no_db_bad = validate::all(&no_db_bad_val, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::InvalidValue, &f_no_db_bad).len(),
        1,
        "non-null prefix on no-database rejected even by validate::all: {f_no_db_bad:?}"
    );

    // software[1]-setting[1] without software[1] emits MissingField on software[1].
    let sw_setting_only = BASE
        .lines()
        .filter(|l| !l.starts_with("MTD\tsoftware[1]\t"))
        .collect::<Vec<_>>()
        .join("\n");
    let f_sw = validate::all(&sw_setting_only, &Config::default(), &NoTerms);
    assert!(
        f_sw.iter()
            .any(|f| f.code == Code::MissingField && f.to_string().contains("software[1]")),
        "missing software[1] when software[1]-setting[1] present: {f_sw:?}"
    );

    // All-null SML database_identifier list with SMF/SME absent does not require database[1].
    let ms_null_db_id = BASE
        .lines()
        .filter(|l| {
            !l.starts_with("SFH\t")
                && !l.starts_with("SMF\t")
                && !l.starts_with("SEH\t")
                && !l.starts_with("SME\t")
                && !l.starts_with("MTD\tid_confidence_measure")
                && !l.starts_with("MTD\tcolunit-small_molecule_feature")
                && !l.starts_with("MTD\tcolunit-small_molecule_evidence")
                && !l.starts_with("MTD\tdatabase[1]")
        })
        .map(|l| {
            l.replace("MTD\tmzTab-profile\tM+S+F+E", "MTD\tmzTab-profile\tM+S")
                .replace(
                    "SML\t1\t1|2\tHMDB:HMDB0000122|null",
                    "SML\t1\tnull\tnull|null",
                )
                .replace("SML\t2\t2\t", "SML\t2\tnull\t")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let f_db_unneeded = validate::all(&ms_null_db_id, &Config::default(), &NoTerms);
    assert!(
        with(Code::MissingField, &f_db_unneeded).is_empty(),
        "null|null database_identifier needs no database[1]: {f_db_unneeded:?}"
    );
}

#[test]
fn metadata_gap_and_profile_edge_cases() {
    use mztab_m::Profile;

    // ProfileField for database[2] / id_confidence_measure[2] points at index 2.
    let shifted_profile_fields = BASE
        .lines()
        .filter(|l| {
            !l.starts_with("SFH\t")
                && !l.starts_with("SMF\t")
                && !l.starts_with("SEH\t")
                && !l.starts_with("SME\t")
                && !l.starts_with("MTD\tcolunit-small_molecule_feature")
                && !l.starts_with("MTD\tcolunit-small_molecule_evidence")
        })
        .map(|l| {
            l.replace("MTD\tmzTab-profile\tM+S+F+E", "MTD\tmzTab-profile\tM+S")
                .replace("MTD\tdatabase[1]", "MTD\tdatabase[2]")
                .replace(
                    "MTD\tid_confidence_measure[1]",
                    "MTD\tid_confidence_measure[2]",
                )
                .replace("SML\t1\t1|2\tHMDB:HMDB0000122|null", "SML\t1\tnull\tnull")
                .replace("SML\t2\t2\t", "SML\t2\tnull\t")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let f_pf = validate::all(&shifted_profile_fields, &Config::default(), &NoTerms);
    assert!(
        f_pf.iter()
            .any(|f| f.code == Code::ProfileField && f.to_string().contains("database[2]"))
            && f_pf.iter().any(|f| {
                f.code == Code::ProfileField && f.to_string().contains("id_confidence_measure[2]")
            }),
        "ProfileField points at actual first element id 2: {f_pf:?}"
    );

    // Declaring Profile::MSF emits DiscouragedProfile without ProfileValue error (#177).
    let mut msf_doc = parse(BASE).mztab;
    msf_doc.sme = None;
    msf_doc.metadata.profile = Some(Cell::Value(Profile::MSF));
    let f_msf = validate::structure(&msf_doc, &Config::default());
    assert!(
        !f_msf.iter().any(|f| f.code == Code::ProfileValue)
            && f_msf.iter().any(|f| f.code == Code::DiscouragedProfile),
        "M+S+F declaration emits DiscouragedProfile without ProfileValue error: {f_msf:?}"
    );

    // IndexGap reports ALL top-level gaps and nested [1-n] gaps.
    let gapped = BASE.replace("MTD\turi[1]\t", "MTD\turi[3]\t").replace(
        "MTD\tinstrument[1]-analyzer[1]\t",
        "MTD\tinstrument[1]-analyzer[2]\t",
    ) + "MTD\turi[5]\thttps://example.org/five\n";
    let f_gaps = validate::all(&gapped, &Config::default(), &NoTerms);
    let gap_msgs = with(Code::IndexGap, &f_gaps);
    assert!(
        gap_msgs.iter().any(|m| m.contains("uri[1]"))
            && gap_msgs.iter().any(|m| m.contains("uri[4]"))
            && gap_msgs.iter().any(|m| m.contains("analyzer[1]")),
        "expected uri[1], uri[4], analyzer[1] index gaps: {gap_msgs:?}"
    );
}

#[test]
fn table_and_colunit_and_parsed_edge_cases() {
    // SMF M+S+F rejects non-null sme_id_refs; 2.0 checks dangling sme_id_refs without SME;
    // AmbiguityCode counts Invalid list items.
    let msf_sme_ref = BASE
        .lines()
        .filter(|l| !l.starts_with("SEH\t") && !l.starts_with("SME\t"))
        .flat_map(|l| [l, "\n"])
        .collect::<String>()
        .replace("MTD\tmzTab-profile\tM+S+F+E\n", "");
    let f_msf_ref = validate::all(&msf_sme_ref, &Config::default(), &NoTerms);
    assert!(
        f_msf_ref.iter().any(|f| {
            f.code == Code::CrossReference && f.location.to_string().contains("line 13")
        }),
        "M+S+F must reject non-null SME_ID_REFS on SMF: {f_msf_ref:?}"
    );

    let msf_missing_sml_ref = BASE
        .lines()
        .filter(|l| !l.starts_with("SEH\t") && !l.starts_with("SME\t"))
        .flat_map(|l| [l, "\n"])
        .collect::<String>()
        .replace("MTD\tmzTab-profile\tM+S+F+E\n", "")
        .replace("SML\t1\t1|2\t", "SML\t1\tnull\t");
    let f_msf_sml = validate::all(&msf_missing_sml_ref, &Config::default(), &NoTerms);
    assert!(
        f_msf_sml.iter().any(|f| f.code == Code::CrossReference),
        "M+S+F requires SMF_ID_REFS on SML: {f_msf_sml:?}"
    );

    let v2_no_sme = BASE
        .lines()
        .filter(|l| !l.starts_with("SEH\t") && !l.starts_with("SME\t"))
        .flat_map(|l| [l, "\n"])
        .collect::<String>()
        .replace("MTD\tmzTab-version\t2.1.0-M", "MTD\tmzTab-version\t2.0.0-M")
        .replace("MTD\tmzTab-profile\tM+S+F+E\n", "");
    let f_v2_dangling = validate::all(&v2_no_sme, &Config::default(), &NoTerms);
    assert!(
        with(Code::DanglingReference, &f_v2_dangling).len() >= 2,
        "2.0 SMF sme_id_refs without SME emits DanglingReference: {f_v2_dangling:?}"
    );

    // SMF 1|bad with null ambiguity_code must report AmbiguityCode (2 list items).
    let amb_bad = BASE.replace("SMF\t1\t1|2\t1\t", "SMF\t1\t1|bad\tnull\t");
    let f_amb = validate::all(&amb_bad, &Config::default(), &NoTerms);
    assert!(
        f_amb.iter().any(|f| f.code == Code::AmbiguityCode),
        "1|bad with null ambiguity code emits AmbiguityCode: {f_amb:?}"
    );
}

#[test]
fn sml_null_db_parallel_colunit_and_parsed_edge_cases() {
    use mztab_m::{AbundanceColumn, AssayId, Column, Layer, Parsed};

    // SML database_identifier = null compares parallel columns against each other, not 0.
    let null_db_parallel_ok = BASE
        .replace(
            "HMDB:HMDB0000122|null\tC6H12O6|null\tOC1OC(CO)C(O)C(O)C1O|null\tInChI=1S/C6H12O6/c7-1-2-3(8)4(9)5(10)6(11)12-2/h2-11H,1H2|null\tGlucose|null\thttps://hmdb.ca/metabolites/HMDB0000122|null\t180.0634|null",
            "null\tC6H12O6|C6H12O6\tOC1OC(CO)C(O)C(O)C1O|OC1OC(CO)C(O)C(O)C1O\tInChI=1S/C6H12O6/c7-1-2-3(8)4(9)5(10)6(11)12-2/h2-11H,1H2|null\tGlucose|null\thttps://hmdb.ca/metabolites/HMDB0000122|null\t180.0634|180.0634",
        );
    let f_parallel_ok = validate::all(&null_db_parallel_ok, &Config::default(), &NoTerms);
    assert!(
        with(Code::SmlListLength, &f_parallel_ok).is_empty(),
        "consistent 2-item parallel lists when database_identifier=null: {f_parallel_ok:?}"
    );
    let null_db_parallel_bad = null_db_parallel_ok.replace("Glucose|null", "Glucose");
    let f_parallel_bad = validate::all(&null_db_parallel_bad, &Config::default(), &NoTerms);
    assert_eq!(
        with(Code::SmlListLength, &f_parallel_bad).len(),
        1,
        "mismatched chemical_name length when database_identifier=null: {f_parallel_bad:?}"
    );

    // colunit-small_molecule must forbid abundance columns; 2.0 skips ProfileField on colunit.
    let colunit_abundance = BASE.replace(
        "MTD\tcolunit-small_molecule\tbest_id_confidence_value=[UO, UO:0000186, dimensionless unit, ]",
        "MTD\tcolunit-small_molecule\tabundance_assay[1]=[UO, UO:0000186, dimensionless unit, ]",
    );
    let f_cu = validate::all(&colunit_abundance, &Config::default(), &NoTerms);
    assert!(
        f_cu.iter().any(|f| f.code == Code::ColunitColumn),
        "colunit-small_molecule abundance_assay[1] forbidden: {f_cu:?}"
    );

    // Shape: Abundance column pushed into SME header emits UnknownColumn.
    let mut bad_sec = parse(BASE).mztab;
    if let Some(sme) = &mut bad_sec.sme {
        sme.header
            .columns
            .push(Column::Abundance(AbundanceColumn::Assay(
                AssayId::new(1).expect("non-zero"),
            )));
    }
    let f_sec = validate::structure(&bad_sec, &Config::default());
    assert!(
        f_sec.iter().any(|f| f.code == Code::UnknownColumn),
        "Abundance column in SME header emits UnknownColumn: {f_sec:?}"
    );

    // validate::parsed(Layer::Syntax) filters non-syntax findings if present in Parsed.findings.
    let mut parsed_doc: Parsed<'_> = parse("MTD\tmzTab-version\t2.1.0-M\n");
    parsed_doc.findings.push(mztab_m::Finding::new(
        Code::MissingField,
        Location::Document,
        mztab_m::Detail::None,
    ));
    let syn_only = validate::parsed(&parsed_doc, Layer::Syntax, &Config::default(), &NoTerms);
    assert!(
        syn_only.iter().all(|f| f.code.layer() <= Layer::Syntax),
        "Syntax layer must filter pre-populated Structure findings: {syn_only:?}"
    );

    // Orphan semantic use whose column is missing from the table header falls back to Site::Header.
    let mut missing_col = parse("MTD\tmzTab-version\t2.1.0-M\nSMH\tSML_ID\nSML\t1\n").mztab;
    if let Some(row) = missing_col.sml.as_mut().and_then(|t| t.rows.first_mut()) {
        row.best_id_confidence_measure =
            Cell::Value(mztab_m::Param::parse("[UNKNOWN, UNK:1, x, ]").expect("param"));
    }
    let f_header_fallback = validate::semantic(&missing_col, &Config::default(), &NoTerms);
    assert!(
        f_header_fallback
            .iter()
            .any(|f| f.location == Location::text(2, 1).with_cell(1)),
        "semantic finding without matching header column locates on header (line 2, cell 1): {f_header_fallback:?}"
    );
}

#[test]
fn short_row_column_clamp_abundance_section_and_sml_ref_rules() {
    use mztab_m::{AbundanceColumn, Column, StudyVariableId};

    // Report::text_at clamps column past the end of a short row (`line_len + 1`, cell 4).
    let short_sme = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "SEH\tSME_ID\tspectra_ref\trank\n",
        "SME\t1\n",
    );
    let f_short = validate::all(short_sme, &Config::default(), &NoTerms);
    assert!(
        f_short.iter().any(|f| {
            f.code == Code::NullValue && f.location == Location::text(3, 6).with_cell(4)
        }),
        "missing cell past short SME row clamps to line end + 1 (line 3, col 6, cell 4): {f_short:?}"
    );

    // Abundance StudyVariable/VariationStudyVariable columns are invalid outside SML.
    let mut bad_smf_sv = parse(BASE).mztab;
    if let Some(smf) = &mut bad_smf_sv.smf {
        smf.header
            .columns
            .push(Column::Abundance(AbundanceColumn::StudyVariable(
                StudyVariableId::new(1).expect("nz"),
            )));
    }
    if let Some(sme) = &mut bad_smf_sv.sme {
        sme.header
            .columns
            .push(Column::Abundance(AbundanceColumn::VariationStudyVariable(
                StudyVariableId::new(1).expect("nz"),
            )));
    }
    let f_ab_sec = validate::structure(&bad_smf_sv, &Config::default());
    assert!(
        f_ab_sec
            .iter()
            .filter(|f| f.code == Code::UnknownColumn)
            .count()
            >= 2,
        "StudyVariable abundance columns in SMF/SME emit UnknownColumn: {f_ab_sec:?}"
    );

    // SML SMF_ID_REFS dangling-reference gating across 2.0, invalid profile, and 2.1 M+S.
    let no_smf_v20 = concat!(
        "MTD\tmzTab-version\t2.0.0-M\n",
        "SMH\tSML_ID\tSMF_ID_REFS\n",
        "SML\t1\t99\n",
    );
    let f_v20 = validate::all(no_smf_v20, &Config::default(), &NoTerms);
    assert!(
        f_v20.iter().any(|f| f.code == Code::DanglingReference),
        "2.0.0-M checks SMF_ID_REFS even without SMF: {f_v20:?}"
    );

    let no_smf_bad_prof = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "SMH\tSML_ID\tSMF_ID_REFS\n",
        "SML\t1\t99\n",
        "SEH\tSME_ID\n",
        "SME\t1\n",
    );
    let f_bad_prof = validate::all(no_smf_bad_prof, &Config::default(), &NoTerms);
    assert!(
        f_bad_prof.iter().any(|f| f.code == Code::DanglingReference),
        "prohibited M+S+E profile still checks SMF_ID_REFS without SMF: {f_bad_prof:?}"
    );

    let no_smf_ms = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "MTD\tmzTab-profile\tM+S\n",
        "SMH\tSML_ID\tSMF_ID_REFS\n",
        "SML\t1\t99\n",
    );
    let f_ms = validate::all(no_smf_ms, &Config::default(), &NoTerms);
    assert!(
        f_ms.iter().any(|f| f.code == Code::CrossReference),
        "2.1.0-M M+S forbids non-null SMF_ID_REFS: {f_ms:?}"
    );
    assert!(
        !f_ms.iter().any(|f| f.code == Code::DanglingReference),
        "2.1.0-M M+S without SMF must not double-report DanglingReference: {f_ms:?}"
    );
}

#[test]
fn scientific_and_numerical_hardening_rules() {
    // D-092: mzTab-version = null triggers MZT-T009.
    let null_ver = "MTD\tmzTab-version\tnull\nMTD\tmzTab-ID\tx\n";
    let f_ver = validate::all(null_ver, &Config::default(), &NoTerms);
    assert!(
        f_ver
            .iter()
            .any(|f| f.code == Code::MissingField && f.to_string().contains("mzTab-version")),
        "mzTab-version=null must emit MZT-T009: {f_ver:?}"
    );

    // D-090: xsd:boolean accepts "0" and "1".
    let bool_doc = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "MTD\tstudy_variable_group[1]\t[, , flag, ]\n",
        "MTD\tstudy_variable_group[1]-datatype\txsd:boolean\n",
        "MTD\tstudy_variable[1]\t0\n",
        "MTD\tstudy_variable[2]\t1\n",
        "MTD\tstudy_variable[1]-group_ref\tstudy_variable_group[1]\n",
        "MTD\tstudy_variable[2]-group_ref\tstudy_variable_group[1]\n",
    );
    let f_bool = validate::all(bool_doc, &Config::default(), &NoTerms);
    assert!(
        !f_bool.iter().any(|f| f.code == Code::StudyVariableDatatype),
        "0 and 1 must pass xsd:boolean: {f_bool:?}"
    );

    // D-093: zero stoichiometry / zero charge adducts rejected.
    let bad_adduct = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "SFH\tSMF_ID\tadduct_ion\texp_mass_to_charge\n",
        "SMF\t1\t[0M+H]+\t100.5\n",
        "SMF\t2\t[M+H]0+\t100.5\n",
    );
    let f_add = validate::all(bad_adduct, &Config::default(), &NoTerms);
    assert_eq!(with(Code::AdductIon, &f_add).len(), 2, "{f_add:?}");

    // D-094: m/z must be strictly positive (not NaN, 0, or negative).
    let mz_doc = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "SFH\tSMF_ID\texp_mass_to_charge\n",
        "SMF\t1\tNaN\n",
        "SMF\t2\t0\n",
        "SMF\t3\t-1.5\n",
        "SMF\t4\t+0.001\n",
        "SEH\tSME_ID\texp_mass_to_charge\ttheoretical_mass_to_charge\n",
        "SME\t1\t0.0\t-2.0\n",
    );
    let f_mz = validate::all(mz_doc, &Config::default(), &NoTerms);
    assert_eq!(with(Code::MassToCharge, &f_mz).len(), 5, "{f_mz:?}");

    // D-094: RT start > end emits MZT-T043; equal, ascending, null, and NaN do not.
    let rt_doc = concat!(
        "MTD\tmzTab-version\t2.1.0-M\n",
        "SFH\tSMF_ID\texp_mass_to_charge\tretention_time_in_seconds_start\tretention_time_in_seconds_end\n",
        "SMF\t1\t100.5\t10.5\t10.4\n",
        "SMF\t2\t100.5\t10.0\t10\n",
        "SMF\t3\t100.5\t2\t10\n",
        "SMF\t4\t100.5\t-1\t-2\n",
        "SMF\t5\t100.5\t5\tnull\n",
        "SMF\t6\t100.5\tNaN\t1\n",
    );
    let f_rt = validate::all(rt_doc, &Config::default(), &NoTerms);
    assert_eq!(with(Code::RetentionTimeRange, &f_rt).len(), 2, "{f_rt:?}");
}

#[test]
fn metadata_section_header_and_row_layout_lines_are_ignored() {
    use mztab_m::{LineContent, LineEnding, Location, Section, SourceLine};

    let mut doc = parse("MTD\tmzTab-version\t2.1.0-M\nMTD\tassay[1]\ta\n").mztab;
    doc.layout.lines.push(SourceLine {
        content: LineContent::Header(Section::Mtd),
        ending: LineEnding::Lf,
        verbatim: None,
    });
    doc.layout.lines.push(SourceLine {
        content: LineContent::Row(Section::Mtd),
        ending: LineEnding::Lf,
        verbatim: None,
    });
    let findings = validate::structure(&doc, &Config::default());
    assert!(
        findings
            .iter()
            .any(|f| matches!(f.location, Location::Text { .. })),
        "expected line-located finding to exercise Report::lines(): {findings:?}"
    );
}
