//! The writer: canonical form, edits after reading, and every write error.
#![expect(
    clippy::expect_used,
    reason = "test helpers: a fixture that does not parse is a setup error"
)]

#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test as test;

use mztab_m::{
    Cell, ColUnit, MzTab, Param, Raw, SourceLayout, Text, WriteError, parse, parse_bytes, to_string,
};

const FULL: &[u8] = include_bytes!("fixtures/full.mztab");
const FULL_CANONICAL: &str = include_str!("golden/full.canonical.mztab");

fn without_layout(mut mztab: MzTab<'_>) -> MzTab<'_> {
    mztab.layout = SourceLayout::default();
    mztab
}

fn text(s: &str) -> Text<'_> {
    Text::new(s).expect("valid text")
}

/// The canonical form of the full fixture: metadata in field-reference
/// order, one blank line between sections, no comments. Set `BLESS=1` to
/// rewrite the golden file after an intended change.
#[test]
fn canonical_form_matches_golden() {
    let canonical = without_layout(parse_bytes(FULL).mztab);
    let written = to_string(&canonical).expect("writable");
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var_os("BLESS").is_some() {
        let golden = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/golden/full.canonical.mztab"
        );
        std::fs::write(golden, &written).expect("write golden");
        return;
    }
    assert_eq!(written, FULL_CANONICAL, "canonical form");
    assert!(
        without_layout(parse(&written).mztab) == canonical,
        "reads back"
    );
    assert_eq!(
        to_string(&parse(&written).mztab).as_deref(),
        Ok(FULL_CANONICAL),
        "fixed point"
    );
}

#[test]
fn canonical_order_groups_elements_in_field_reference_order() {
    let shuffled = "MTD\ttitle\tT\nMTD\tassay[2]\tb\nMTD\tassay[1]-ms_run_ref\tms_run[1]\nMTD\tassay[1]\ta\nMTD\tcolunit-small_molecule\tx=[,,u,]\nMTD\tmzTab-version\t2.1.0-M\nMTD\tcolunit-small_molecule\ty=[,,v,]\nMTD\tms_run[1]-location\tfile:///r\n";
    let canonical = "MTD\tmzTab-version\t2.1.0-M\nMTD\ttitle\tT\nMTD\tms_run[1]-location\tfile:///r\nMTD\tassay[1]\ta\nMTD\tassay[1]-ms_run_ref\tms_run[1]\nMTD\tassay[2]\tb\nMTD\tcolunit-small_molecule\tx=[, , u, ]\nMTD\tcolunit-small_molecule\ty=[, , v, ]\n";
    let mztab = without_layout(parse(shuffled).mztab);
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok(canonical),
        "sorted, colunits in source order"
    );
}

/// A file already in canonical form keeps no source text in its layout.
#[test]
fn canonical_lines_store_no_text() {
    let parsed = parse(FULL_CANONICAL).mztab;
    assert!(
        parsed
            .layout
            .lines
            .iter()
            .all(|line| line.verbatim.is_none()),
        "nothing differs from its canonical form"
    );
}

/// Cells beyond the header are kept and written, in every table.
#[test]
fn extra_cells_are_written() {
    let source = "SMH\tSML_ID\nSML\t1\tx\n\nSFH\tSMF_ID\nSMF\t1\ty\n\nSEH\tSME_ID\nSME\t1\tz\n";
    let canonical = without_layout(parse(source).mztab);
    assert_eq!(to_string(&canonical).as_deref(), Ok(source), "extras kept");
}

#[test]
fn empty_and_partial_models() {
    assert_eq!(
        to_string(&MzTab::default()).as_deref(),
        Ok(""),
        "nothing to write"
    );
    let only_table = without_layout(parse("SFH\tSMF_ID\nSMF\t1\n").mztab);
    assert_eq!(
        to_string(&only_table).as_deref(),
        Ok("SFH\tSMF_ID\nSMF\t1\n"),
        "no leading blank"
    );
}

/// After reading, an edited value is written canonically, untouched lines
/// keep their source text, and added content goes next to its section.
#[test]
fn edits_after_reading() {
    let source = "COM\tkept\r\nMTD\tmzTab-ID\t x \r\nMTD\ttitle\t[,,a,]\r\n\r\nSFH\tSMF_ID\tcharge\r\nSMF\t1\t+1\r\nSMF\t2\t+2";
    let mut mztab = parse(source).mztab;
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok(source),
        "unchanged: byte-exact"
    );

    mztab.metadata.description = Some(Cell::Value(text("added")));
    mztab.metadata.title = Some(Cell::Value(text("[,,b,]")));
    if let Some(table) = &mut mztab.smf {
        table.rows.swap(0, 1);
        let extra = table.rows.first().cloned().expect("a row");
        table.rows.push(extra);
    }
    let expected = "COM\tkept\r\nMTD\tmzTab-ID\t x \r\nMTD\ttitle\t[,,b,]\r\nMTD\tdescription\tadded\n\r\nSFH\tSMF_ID\tcharge\r\nSMF\t2\t2\r\nSMF\t1\t1\nSMF\t2\t2\n";
    assert_eq!(to_string(&mztab).as_deref(), Ok(expected), "edits");
}

#[test]
fn removed_content_is_skipped_and_new_tables_are_appended() {
    let mut mztab = parse("MTD\tmzTab-ID\tx\nMTD\ttitle\tt\n\nSMH\tSML_ID\nSML\t1\nSML\t2\n").mztab;
    mztab.metadata.title = None;
    if let Some(table) = &mut mztab.sml {
        table.rows.truncate(1);
    }
    mztab.smf = parse("SFH\tSMF_ID\n").mztab.smf;
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok("MTD\tmzTab-ID\tx\n\nSMH\tSML_ID\nSML\t1\n\nSFH\tSMF_ID\n"),
        "title and second row gone, SMF appended"
    );
    mztab.sml = None;
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok("MTD\tmzTab-ID\tx\n\n\nSFH\tSMF_ID\n"),
        "a removed table leaves its blank line"
    );
}

#[test]
fn a_new_table_is_written_before_later_sections() {
    let mut mztab = parse("MTD\tmzTab-ID\tx\n\nSEH\tSME_ID\nSME\t1\n").mztab;
    mztab.smf = parse("SFH\tSMF_ID\n").mztab.smf;
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok("MTD\tmzTab-ID\tx\n\nSFH\tSMF_ID\n\nSEH\tSME_ID\nSME\t1\n"),
        "MTD, SMF, SME"
    );
    mztab.sml = parse("SMH\tSML_ID\nSML\t1\n").mztab.sml;
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok("MTD\tmzTab-ID\tx\n\nSMH\tSML_ID\nSML\t1\n\nSFH\tSMF_ID\n\nSEH\tSME_ID\nSME\t1\n"),
        "MTD, SML, SMF, SME"
    );
}

#[test]
fn content_after_an_unterminated_last_line_starts_a_new_line() {
    let mut mztab = parse("MTD\tmzTab-ID\tx").mztab;
    mztab.metadata.title = Some(Cell::Value(text("t")));
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok("MTD\tmzTab-ID\tx\nMTD\ttitle\tt\n"),
        "line closed"
    );
    let mut layout_only_comment = parse("COM\tc").mztab;
    layout_only_comment.metadata.id = Some(Cell::Value(text("x")));
    assert_eq!(
        to_string(&layout_only_comment).as_deref(),
        Ok("MTD\tmzTab-ID\tx\nCOM\tc"),
        "metadata goes first when the source had none"
    );
}

/// Any table type can hold any column kind; all are written.
#[test]
fn every_column_kind_is_written() {
    use mztab_m::{
        AbundanceColumn, AssayId, Column, IdConfidenceMeasureId, OptColumn, OptName, OptTarget,
    };
    let mut mztab = parse("SMH\tSML_ID\n").mztab;
    if let Some(table) = &mut mztab.sml {
        table.header.columns.extend([
            Column::Abundance(AbundanceColumn::Assay(AssayId::new(1).expect("non-zero"))),
            Column::IdConfidence(IdConfidenceMeasureId::new(2).expect("non-zero")),
            Column::Opt(OptColumn {
                target: OptTarget::Global,
                name: OptName::new("x").expect("valid opt name"),
            }),
            Column::Unknown(Raw::new("odd")),
        ]);
    }
    assert_eq!(
        to_string(&mztab).as_deref(),
        Ok("SMH\tSML_ID\tabundance_assay[1]\tid_confidence_measure[2]\topt_global_x\todd\n"),
        "all kinds"
    );
}

/// A layout that names the same header twice (only a model edited in code
/// can) writes it once.
#[test]
fn a_header_is_written_once() {
    let mut mztab = parse("SFH\tSMF_ID\n").mztab;
    let line = mztab.layout.lines.first().cloned().expect("one line");
    mztab.layout.lines.push(line);
    assert_eq!(to_string(&mztab).as_deref(), Ok("SFH\tSMF_ID\n"), "once");
}

fn unwritable(mztab: &MzTab<'_>) -> Option<&'static str> {
    match to_string(mztab) {
        Err(WriteError::Unwritable { reason, .. }) => Some(reason),
        Ok(_) | Err(_) => None,
    }
}

#[test]
fn unwritable_values_are_refused() {
    let mut m = MzTab::default();
    m.metadata.title = Some(Cell::Invalid(Raw::new("null")));
    assert_eq!(
        unwritable(&m),
        Some("invalid text `null`, which reads back as null"),
        "null raw"
    );
    m.metadata.title = Some(Cell::Invalid(Raw::new("a\nb")));
    assert_eq!(
        unwritable(&m),
        Some("raw text with a tab or line break"),
        "newline raw"
    );
    m.metadata.title = Some(Cell::Invalid(Raw::new("ends\r")));
    assert_eq!(
        unwritable(&m),
        Some("a line ending in `\\r`, which reads back as a CRLF ending"),
        "trailing CR"
    );
    m.metadata.title = None;
    let mut sml = parse("SMH\tSML_ID\tchemical_name\nSML\t1\tnull\n")
        .mztab
        .sml
        .expect("table");
    if let Some(row) = sml.rows.first_mut() {
        row.chemical_name = Cell::Value(vec![Cell::Value(text("a|b"))]);
    }
    m.sml = Some(sml.clone());
    assert_eq!(
        unwritable(&m),
        Some("a list item containing `|`"),
        "pipe in item"
    );
    if let Some(row) = sml.rows.first_mut() {
        row.chemical_name = Cell::Value(Vec::new());
    }
    m.sml = Some(sml);
    assert_eq!(unwritable(&m), Some("an empty list"), "empty list");
    m.sml = None;
    let param = Param::parse("[UO, UO:0000010, second, ]").expect("valid param");
    m.metadata.colunit_small_molecule = vec![Cell::Value(ColUnit {
        column: text("a=b"),
        param,
    })];
    assert_eq!(
        unwritable(&m),
        Some("a unit column name containing `=`"),
        "= in column"
    );
    m.metadata.colunit_small_molecule.clear();
    m.metadata.unknown = vec![(Raw::new("k\tk"), Raw::new("v"))];
    assert_eq!(
        unwritable(&m),
        Some("raw text with a tab or line break"),
        "tab in unknown key"
    );
}

/// The writer splits lists exactly as the reader does: a `|` inside an open
/// `[` or `"` of a parameter list belongs to its item.
#[test]
fn list_items_split_as_the_reader_splits_them() {
    // Found by the `roundtrip` fuzz target: one invalid item, `[|`.
    let source = "MTD\tsample[1]-cell_type[1]\t[|";
    assert_eq!(
        to_string(&parse(source).mztab).as_deref(),
        Ok(source),
        "fuzz regression"
    );
    let canonical = without_layout(parse(source).mztab);
    assert_eq!(
        to_string(&canonical).as_deref(),
        Ok("MTD\tsample[1]-cell_type[1]\t[|\n"),
        "canonical keeps the one item"
    );

    let opens = Cell::Invalid(Raw::new("[, , [x,"));
    let closes = Cell::Value(Param::parse("[, , y, ]").expect("valid param"));
    let mut m = MzTab::default();
    m.metadata.custom.insert(
        mztab_m::Ix::new(1).expect("non-zero"),
        Cell::Value(vec![opens, closes]),
    );
    assert_eq!(
        unwritable(&m),
        Some("a list item that leaves `[` or `\"` open"),
        "open bracket"
    );

    m.metadata.custom = mztab_m::IndexMap::new();
    m.metadata.custom.insert(
        mztab_m::Ix::new(1).expect("non-zero"),
        Cell::Value(vec![Cell::Null]),
    );
    assert_eq!(
        unwritable(&m),
        Some("a list of one `null`, which reads back as a null cell"),
        "single null"
    );

    m.metadata.custom = mztab_m::IndexMap::new();
    m.metadata.custom.insert(
        mztab_m::Ix::new(1).expect("non-zero"),
        Cell::Value(vec![Cell::Invalid(Raw::new("   "))]),
    );
    assert_eq!(
        unwritable(&m),
        Some("a list of one empty item, which reads back as an invalid cell"),
        "single space-only invalid"
    );

    m.metadata.title = Some(Cell::Invalid(Raw::new(" null ")));
    assert_eq!(
        unwritable(&m),
        Some("invalid text `null`, which reads back as null"),
        "padded invalid null"
    );

    // Valid ParamList values containing `[`, `]`, and `|` must round-trip.
    for input in [
        "MTD\tsample_processing[1]\t[,,\"]|\",]\n",
        "MTD\tsample_processing[1]\t[,,\"[\",]|[,,b,]\n",
    ] {
        let parsed = parse(input).mztab;
        assert_eq!(to_string(&parsed).as_deref(), Ok(input), "{input:?}");
        let canonical = without_layout(parsed);
        let canon_str = to_string(&canonical).expect("canonical writable");
        assert_eq!(
            without_layout(parse(&canon_str).mztab),
            canonical,
            "canonical round-trip for {input:?}"
        );
    }
}

#[test]
fn layout_edge_cases_line_numbers_blank_and_headerless_rows() {
    // Appending after an unterminated source line counts line numbers once.
    let mut m = parse("MTD\tmzTab-ID\t1").mztab;
    m.metadata.title = Some(Cell::Invalid(Raw::new("a\tb")));
    assert_eq!(
        to_string(&m),
        Err(WriteError::Unwritable {
            line: 2,
            reason: "raw text with a tab or line break",
        }),
        "error on line 2, not line 3"
    );

    // If every layout line was stripped, appending a table must not start with `\n`.
    let mut stripped = parse("MTD\tnot-a-key\tx\n").mztab;
    stripped.strip_unknown();
    stripped.sml = without_layout(parse("SMH\tSML_ID\nSML\t1\n").mztab).sml;
    let out = to_string(&stripped).expect("writable");
    assert!(
        out.starts_with("SMH\t"),
        "no leading blank line when nothing preceded table: {out:?}"
    );

    // A headerless Row in layout must not be emitted before its appended header.
    let row = parse("SMH\tSML_ID\nSML\t1\n")
        .mztab
        .sml
        .expect("sml")
        .rows
        .remove(0);
    let headerless: mztab_m::Parsed<'_> = core::iter::once(mztab_m::Event::Sml(
        mztab_m::LineInfo {
            number: 1,
            ending: mztab_m::LineEnding::Lf,
        },
        row,
    ))
    .collect();
    let out = to_string(&headerless.mztab).expect("writable");
    assert!(
        out.starts_with("SMH\nSML\n"),
        "header precedes rows: {out:?}"
    );
}

#[test]
fn layout_lines_must_read_back_as_themselves() {
    let mut blank = parse("\nMTD\tmzTab-ID\tx\n").mztab;
    blank.layout.lines.iter_mut().for_each(|line| {
        if let mztab_m::LineContent::Extra(mztab_m::ExtraLine::Blank(raw)) = &mut line.content {
            *raw = Raw::new("text");
        }
    });
    assert_eq!(
        unwritable(&blank),
        Some("a blank line with text, or a comment without `COM`"),
        "blank with text"
    );
    let mut comment = parse("COM\tx\n").mztab;
    comment.layout.lines.iter_mut().for_each(|line| {
        line.content =
            mztab_m::LineContent::Extra(mztab_m::ExtraLine::Unrecognized(Raw::new("a\nb")));
    });
    assert_eq!(
        unwritable(&comment),
        Some("raw text with a tab or line break"),
        "newline"
    );
}

/// A `fmt::Write` that always fails.
struct Broken;

impl core::fmt::Write for Broken {
    fn write_str(&mut self, _: &str) -> core::fmt::Result {
        Err(core::fmt::Error)
    }
}

/// A `fmt::Write` that fails once `limit` bytes are written.
struct FailAfter {
    limit: usize,
}

impl core::fmt::Write for FailAfter {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        self.limit = self.limit.checked_sub(s.len()).ok_or(core::fmt::Error)?;
        Ok(())
    }
}

#[test]
fn output_errors_are_reported() {
    let docs = [
        without_layout(parse("MTD\tquantification_method\t[,,x,]\n").mztab),
        without_layout(
            parse(
                "MTD\tms_run[1]-location\tfile:///r\nMTD\tpublication[1]\tpubmed:123\nMTD\tcolunit-small_molecule\tsml_id=[,,u,]\n\nSEH\tSME_ID\tspectra_ref\nSME\t1\tms_run[1]:index=1\n",
            )
            .mztab,
        ),
    ];
    for doc in &docs {
        let expected = to_string(doc).expect("writable").len();
        assert!(expected > 0);
        for limit in 0..=expected {
            let mut sink = FailAfter { limit };
            let res = mztab_m::write(doc, &mut sink);
            if limit < expected {
                assert_eq!(res, Err(WriteError::Fmt), "fails at limit {limit}");
            } else {
                assert_eq!(res, Ok(()), "succeeds at limit {limit}");
            }
        }
    }
    let mztab = parse("MTD\tmzTab-ID\tx\n").mztab;
    assert_eq!(
        mztab_m::write(&mztab, &mut Broken),
        Err(WriteError::Fmt),
        "fmt error"
    );
    assert_eq!(WriteError::Fmt.to_string(), "the output failed", "message");
    assert_eq!(
        WriteError::Unwritable {
            line: 3,
            reason: "x"
        }
        .to_string(),
        "cannot write output line 3: x",
        "message"
    );
}

#[test]
fn unwritable_errors_report_exact_line_numbers() {
    let mut m = without_layout(parse("MTD\tmzTab-version\t2.1.0-M\nMTD\ttitle\tok\n").mztab);
    m.metadata.description = Some(Cell::Invalid(Raw::new("bad\ttab")));
    assert_eq!(
        to_string(&m),
        Err(WriteError::Unwritable {
            line: 3,
            reason: "raw text with a tab or line break"
        }),
        "third metadata line"
    );

    let mut table_doc = without_layout(parse("MTD\tmzTab-ID\tx\n\nSMH\tSML_ID\nSML\t1\n").mztab);
    if let Some(row) = table_doc.sml.as_mut().and_then(|t| t.rows.first_mut()) {
        row.sml_id = Cell::Invalid(Raw::new("null"));
    }
    assert_eq!(
        to_string(&table_doc),
        Err(WriteError::Unwritable {
            line: 4,
            reason: "invalid text `null`, which reads back as null"
        }),
        "first data row after MTD, blank, SMH"
    );
}

#[test]
fn canonical_string_matches_layout_variants() {
    let source = "\u{feff}COM\tfirst\r\nMTD\tmzTab-ID\tx\r\nMTD\tcustom_unknown\tv\r\nSMH\tSML_ID\r\nSML\t1\r\n";
    let model = parse(source).mztab;
    assert_eq!(
        mztab_m::to_canonical_string(&model, false).as_deref(),
        Ok("MTD\tmzTab-ID\tx\nMTD\tcustom_unknown\tv\n\nSMH\tSML_ID\nSML\t1\n"),
        "strips layout and comments when keep_comments = false"
    );
    assert_eq!(
        mztab_m::to_canonical_string(&model, true).as_deref(),
        Ok("MTD\tmzTab-ID\tx\nMTD\tcustom_unknown\tv\nCOM\tfirst\n\nSMH\tSML_ID\nSML\t1\n"),
        "keeps comments after metadata when keep_comments = true"
    );

    let com_then_table = parse("COM\tnote\r\nSMH\tSML_ID\r\nSML\t1\r\n").mztab;
    assert_eq!(
        mztab_m::to_canonical_string(&com_then_table, true).as_deref(),
        Ok("COM\tnote\n\nSMH\tSML_ID\nSML\t1\n"),
        "comments without metadata still emit blank line before table"
    );
    assert_eq!(
        mztab_m::to_canonical_string(&com_then_table, false).as_deref(),
        Ok("SMH\tSML_ID\nSML\t1\n"),
        "table alone without metadata or comments has no leading blank line"
    );
    assert_eq!(
        mztab_m::to_canonical_string(&MzTab::default(), true).as_deref(),
        Ok(""),
        "empty model writes empty string"
    );

    let mut bom_only = MzTab::default();
    bom_only.layout.bom = true;
    assert_eq!(
        to_string(&bom_only).as_deref(),
        Ok("\u{feff}"),
        "bom with empty lines is preserved"
    );
    assert_eq!(
        mztab_m::write(&bom_only, &mut Broken),
        Err(WriteError::Fmt),
        "bom output error"
    );

    let mut with_unknown = parse("MTD\tmzTab-ID\tx\n").mztab;
    with_unknown
        .metadata
        .unknown
        .push((Raw::new("custom_tail"), Raw::new("v")));
    assert_eq!(
        to_string(&with_unknown).as_deref(),
        Ok("MTD\tmzTab-ID\tx\nMTD\tcustom_tail\tv\n"),
        "appended unknown metadata is written after layout metadata"
    );
}

#[test]
fn bare_ms_run_spectra_ref_writes_canonically() {
    let source = "SEH\tSME_ID\tspectra_ref\nSME\t1\tms_run[1]|ms_run[2]:scan=5\n";
    let model = parse(source).mztab;
    assert_eq!(
        mztab_m::to_canonical_string(&model, false).as_deref(),
        Ok(source),
        "bare ms_run[1] and ms_run[2]:scan=5 render canonically"
    );
}

#[test]
fn verbatim_newline_unrecognized_blank_and_single_null_text_list_rejected() {
    // Verbatim line text containing `\n` must be rejected (non-canonical input keeps verbatim).
    let mut verb = parse("MTD\tquantification_method\t[MS,MS:1,q,]\n").mztab;
    let verbatim = verb
        .layout
        .lines
        .first_mut()
        .and_then(|line| line.verbatim.as_mut())
        .expect("non-canonical metadata keeps verbatim");
    verbatim.text = Raw::new("MTD\tquantification_method\t[MS,MS:1,q,]\nMTD\tx\ty");
    assert_eq!(
        unwritable(&verb),
        Some("raw text with a tab or line break"),
        "verbatim newline refused"
    );

    // ExtraLine::Unrecognized that is blank or starts with COM\t must be rejected.
    for mimic in ["   \t ", "COM\tfake comment"] {
        let mut doc = parse("COM\tx\n").mztab;
        if let Some(line) = doc.layout.lines.first_mut() {
            line.content =
                mztab_m::LineContent::Extra(mztab_m::ExtraLine::Unrecognized(Raw::new(mimic)));
        }
        assert!(
            unwritable(&doc).is_some(),
            "unrecognized line mimicking another kind ({mimic:?}) must fail"
        );
    }

    // 1-element list with invalid " null " refuses writing in TSV too.
    let mut single_null_text = MzTab::default();
    single_null_text.metadata.custom.insert(
        mztab_m::Ix::new(1).expect("nz"),
        Cell::Value(vec![Cell::Invalid(Raw::new(" null "))]),
    );
    assert!(
        unwritable(&single_null_text).is_some(),
        "single invalid ` null ` list refuses TSV write"
    );

    // Padded scientific number reports NumberForm at digit offset, not space offset.
    let padded_num = parse("SFH\tSMF_ID\texp_mass_to_charge\nSMF\t1\t  1e5\n");
    let nf = padded_num
        .findings
        .iter()
        .find(|f| f.code == mztab_m::Code::NumberForm)
        .expect("NumberForm finding");
    assert_eq!(
        nf.location,
        mztab_m::Location::text(2, 9).with_cell(3),
        "NumberForm points at 1e5, not leading spaces: {:?}",
        padded_num.findings
    );

    let mut meta_lines = parse("MTD\tmzTab-version\t2.1.0-M\n").mztab;
    meta_lines.layout.lines.push(mztab_m::SourceLine {
        content: mztab_m::LineContent::Header(mztab_m::Section::Mtd),
        ending: mztab_m::LineEnding::Lf,
        verbatim: None,
    });
    meta_lines.layout.lines.push(mztab_m::SourceLine {
        content: mztab_m::LineContent::Row(mztab_m::Section::Mtd),
        ending: mztab_m::LineEnding::Lf,
        verbatim: None,
    });
    assert!(
        to_string(&meta_lines).is_ok(),
        "metadata Header/Row layout lines ignored by writer"
    );
}
