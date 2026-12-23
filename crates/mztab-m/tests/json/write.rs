#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{Code, Column, MzTab, SourceLayout, json, parse};

use super::{BASE, FailAfter, assert_model_unwritable, assert_unwritable_eq, names, pointer};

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
    assert!(
        matches!(
            json::to_string(&parse("SMH\tSML_ID\tx\tx\nSML\t1\ta\tb\n").mztab),
            Err(mztab_m::WriteError::Unwritable { reason, .. }) if reason == "header repeats a column"
        ),
        "repeated column"
    );
    let unknown_column = BASE.replace("\topt_global_note", "\tnot_a_column");
    assert!(unwritable(&unknown_column), "unknown column");
    for prefix in ["SML\t", "SMF\t", "SME\t"] {
        let extra_cell: String = BASE
            .lines()
            .map(|l| {
                if l.starts_with(prefix) {
                    format!("{l}\textra\n")
                } else {
                    format!("{l}\n")
                }
            })
            .collect();
        assert!(unwritable(&extra_cell), "{prefix}row with an extra cell");
    }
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
        Cell::Value(Param::parse("[, , p, ]").expect("param").into()),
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
                    Param::parse("[, , p, ]").expect("param").into(),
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
fn write_joined_tsv_errors_and_wrong_table_special_columns() {
    use mztab_m::{
        AbundanceColumn, AssayId, Header, IdConfidenceMeasureId, SmeColumn, SmlColumn, Table,
    };

    let edge = build_metadata_edge_model();
    for n in 0.. {
        let mut failing = FailAfter(n);
        if json::write(&edge, &mut failing).is_ok() {
            assert!(n > 0);
            break;
        }
    }

    let sml_id_conf = MzTab {
        sml: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmlColumn::SmlId),
                    Column::IdConfidence(IdConfidenceMeasureId::new(1).expect("nz")),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    let sme_abund = MzTab {
        sme: Some(Table {
            header: Header {
                columns: vec![
                    Column::Stable(SmeColumn::SmeId),
                    Column::Abundance(AbundanceColumn::Assay(AssayId::new(1).expect("nz"))),
                ],
            },
            rows: vec![],
        }),
        ..MzTab::default()
    };
    for bad in [&sml_id_conf, &sme_abund] {
        assert!(
            matches!(
                json::to_string(bad),
                Err(mztab_m::WriteError::Unwritable {
                    reason: "column has no JSON form",
                    ..
                })
            ),
            "expected unwritable special column for {bad:?}"
        );
    }
}
