//! Property tests for the cell grammars: round trips and totality.
//!
//! Native targets only (DECISIONS D-052).
#![cfg(not(target_arch = "wasm32"))]

extern crate alloc;

use mztab_m::{
    Accession, AmbiguityCode, Code, Datatype, Decimal, DecimalKind, Layer, MtdKey, Param,
    ParamText, Profile, Section, Severity, Text, TextError, Version,
};
use mztab_m::{Event, IntoOwned, Parsed, StreamReader, parse, parse_bytes};
use proptest::prelude::*;

/// Lines of the two reader fixtures: realistic material to shuffle.
fn fixture_lines() -> Vec<Vec<u8>> {
    let full: &[u8] = include_bytes!("fixtures/full.mztab");
    let broken: &[u8] = include_bytes!("fixtures/broken.mztab");
    full.split(|&b| b == b'\n')
        .chain(broken.split(|&b| b == b'\n'))
        .map(<[u8]>::to_vec)
        .collect()
}

/// A document: fixture lines in any order and number, mixed with arbitrary
/// bytes, joined by `\n` or `\r\n`.
fn document() -> impl Strategy<Value = Vec<u8>> {
    let line = prop_oneof![
        4 => proptest::sample::select(fixture_lines()),
        1 => proptest::collection::vec(any::<u8>(), 0..12),
    ];
    proptest::collection::vec((line, any::<bool>()), 0..40).prop_map(|lines| {
        let mut out = Vec::new();
        for (line, crlf) in lines {
            out.extend_from_slice(&line);
            out.extend_from_slice(if crlf { b"\r\n" } else { b"\n" });
        }
        out
    })
}

fn streamed(input: &[u8], cuts: &[usize]) -> Parsed<'static> {
    let mut events = Vec::new();
    let mut reader = StreamReader::new();
    let mut keep = |event: Event<'_>| events.push(event.into_owned());
    let mut rest = input;
    for &cut in cuts {
        let (chunk, tail) = rest.split_at(cut.min(rest.len()));
        reader.push(chunk, &mut keep);
        rest = tail;
    }
    reader.push(rest, &mut keep);
    reader.finish(&mut keep);
    events.into_iter().collect()
}

/// Field text that a parameter can carry: no `"`, tab, CR or LF; non-empty.
/// Commas and spaces are deliberately over-represented.
fn param_text() -> impl Strategy<Value = String> {
    "[ ,a-zA-Z0-9:_.()\\[\\]|=\u{e9}\u{3bc}-]{1,12}"
}

fn param() -> impl Strategy<Value = (Option<(String, String)>, String, Option<String>)> {
    (
        proptest::option::of((param_text(), param_text())),
        param_text(),
        proptest::option::of(param_text()),
    )
}

fn build<'a>(
    cv: Option<&'a (String, String)>,
    name: &'a str,
    value: Option<&'a String>,
) -> Option<Param<'a>> {
    let name = ParamText::new(name).ok()?;
    let value = match value {
        Some(v) => Some(ParamText::new(v).ok()?),
        None => None,
    };
    Some(match cv {
        Some((label, accession)) => Param::Cv {
            label: ParamText::new(label).ok()?,
            accession: Accession::new(ParamText::new(accession).ok()?),
            name,
            value,
        },
        None => Param::User { name, value },
    })
}

/// Every metadata key form; `#N` and `#M` stand for indices.
const KEYS: &[&str] = &[
    "mzTab-version",
    "mzTab-ID",
    "mzTab-profile",
    "title",
    "description",
    "sample_processing[#N]",
    "instrument[#N]-name",
    "instrument[#N]-source",
    "instrument[#N]-analyzer[#M]",
    "instrument[#N]-detector",
    "software[#N]",
    "software[#N]-setting[#M]",
    "publication[#N]",
    "contact[#N]-name",
    "contact[#N]-affiliation",
    "contact[#N]-email",
    "contact[#N]-orcid",
    "uri[#N]",
    "external_study_uri[#N]",
    "quantification_method",
    "sample[#N]",
    "sample[#N]-species[#M]",
    "sample[#N]-tissue[#M]",
    "sample[#N]-cell_type[#M]",
    "sample[#N]-disease[#M]",
    "sample[#N]-description",
    "sample[#N]-custom[#M]",
    "ms_run[#N]-location",
    "ms_run[#N]-instrument_ref",
    "ms_run[#N]-format",
    "ms_run[#N]-id_format",
    "ms_run[#N]-fragmentation_method[#M]",
    "ms_run[#N]-scan_polarity[#M]",
    "ms_run[#N]-hash",
    "ms_run[#N]-hash_method",
    "ms_run[#N]-parameters",
    "ms_run[#N]-usi_identifier",
    "assay[#N]",
    "assay[#N]-custom[#M]",
    "assay[#N]-external_uri",
    "assay[#N]-sample_ref",
    "assay[#N]-ms_run_ref",
    "assay[#N]-protocol_refs",
    "assay[#N]-parameters",
    "study_variable[#N]",
    "study_variable[#N]-assay_refs",
    "study_variable[#N]-ms_run_refs",
    "study_variable[#N]-description",
    "study_variable[#N]-average_function",
    "study_variable[#N]-variation_function",
    "study_variable[#N]-factors",
    "study_variable_group[#N]",
    "study_variable_group[#N]-description",
    "study_variable_group[#N]-type",
    "study_variable_group[#N]-datatype",
    "study_variable_group[#N]-unit",
    "study_variable_group[#N]-study_variable_refs",
    "protocol[#N]-name",
    "protocol[#N]-type",
    "protocol[#N]-description",
    "protocol[#N]-parameters",
    "custom[#N]",
    "cv[#N]-label",
    "cv[#N]-full_name",
    "cv[#N]-version",
    "cv[#N]-uri",
    "database[#N]",
    "database[#N]-prefix",
    "database[#N]-version",
    "database[#N]-uri",
    "derivatization_agent[#N]",
    "small_molecule-quantification_unit",
    "small_molecule_feature-quantification_unit",
    "small_molecule-identification_reliability",
    "id_confidence_measure[#N]",
    "colunit-small_molecule",
    "colunit-small_molecule_feature",
    "colunit-small_molecule_evidence",
];

#[test]
fn every_key_form_is_distinct() {
    let keys: alloc::collections::BTreeSet<_> = KEYS
        .iter()
        .map(|k| {
            k.replace("#N", "1")
                .replace("#M", "2")
                .parse::<MtdKey>()
                .ok()
        })
        .collect();
    assert_eq!(keys.len(), KEYS.len(), "each form parses to its own key");
    assert!(!keys.contains(&None), "every form parses");
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 2_000,
        // Bounded shrinking keeps a failure (under mutation testing, say)
        // from running into the harness timeout.
        max_shrink_time: 2_000,
        ..ProptestConfig::default()
    })]

    /// `parse(write(p)) == p` for every constructible parameter.
    #[test]
    fn param_round_trips((cv, name, value) in param()) {
        let param = build(cv.as_ref(), &name, value.as_ref());
        prop_assume!(param.is_some());
        let param = param.expect("valid fixture");
        let written = param.to_string();
        prop_assert_eq!(Param::parse(&written), Ok(param), "written as {:?}", written);
    }

    /// The parser is total, and anything it accepts is canonicalised to a
    /// fixed point after one write.
    #[test]
    fn param_parse_is_total_and_canonical(input in "\\[[ ,\"a-z:\t]{0,16}\\]|.{0,20}") {
        if let Ok(param) = Param::parse(&input) {
            let once = param.to_string();
            let reparsed = Param::parse(&once);
            prop_assert_eq!(reparsed.as_ref(), Ok(&param), "reparse of {:?}", once);
            let twice = reparsed.map(|p| p.to_string());
            prop_assert_eq!(twice, Ok(once));
        }
    }

    /// Decimal parsing is total and keeps the lexeme; accepted lexemes
    /// convert without loss of kind.
    #[test]
    fn decimal_parse_is_total(input in "[-+]?[0-9]{0,4}(\\.[0-9]{0,4})?([eE][-+]?[0-9]{0,3})?|.{0,8}") {
        if let Ok(d) = Decimal::parse(&input) {
            prop_assert_eq!(d.as_str(), input.as_str());
            match d.kind() {
                // Finite lexemes may still overflow to infinity (`1e310`).
                DecimalKind::Decimal | DecimalKind::Scientific => prop_assert!(!d.to_f64().is_nan()),
                DecimalKind::NaN => prop_assert!(d.to_f64().is_nan()),
                DecimalKind::Infinity => prop_assert!(d.to_f64().is_infinite()),
            }
        }
    }

    /// Every finite `f64` (including signed zeros, subnormals, and extremes)
    /// becomes a conforming decimal that reads back to the same bits.
    #[test]
    fn decimal_from_f64_round_trips(
        bits in prop_oneof![
            4 => any::<u64>(),
            1 => proptest::sample::select(vec![
                0.0_f64.to_bits(),
                (-0.0_f64).to_bits(),
                1_u64,
                0x8000_0000_0000_0001_u64,
                f64::MIN_POSITIVE.to_bits(),
                (-f64::MIN_POSITIVE).to_bits(),
                f64::MAX.to_bits(),
                f64::MIN.to_bits(),
            ]),
        ],
    ) {
        let value = f64::from_bits(bits);
        prop_assume!(value.is_finite());
        let d = Decimal::from_f64(value).expect("valid fixture");
        prop_assert_eq!(d.kind(), DecimalKind::Decimal);
        let reparsed = Decimal::parse(d.as_str()).map(|r| r.to_f64().to_bits());
        prop_assert_eq!(reparsed, Ok(bits));
    }

    /// `Text` accepts exactly the non-empty, non-`null` strings without
    /// tabs or line breaks.
    #[test]
    fn text_accepts_exactly_cell_safe_strings(input in r"[A-Za-z0-9\t\r\n |,éµ\x00]{0,8}|null") {
        let expected = if input.is_empty() {
            Err(TextError::Empty)
        } else if input == "null" {
            Err(TextError::NullLiteral)
        } else if let Some(offset) = input.find(['\t', '\r', '\n']) {
            Err(TextError::ControlChar { offset })
        } else {
            Ok(())
        };
        prop_assert_eq!(Text::new(&input).map(|_| ()), expected);
    }

    /// Versions print and parse back.
    #[test]
    fn version_round_trips(major in any::<u16>(), minor in any::<u16>(), patch in any::<u16>()) {
        let version = Version { major, minor, patch };
        prop_assert_eq!(version.to_string().parse::<Version>(), Ok(version));
    }

    /// Every key form, with any indices, parses and writes back unchanged;
    /// a zero or non-canonical index, or a case change, is not a key.
    #[test]
    fn metadata_keys_round_trip(form in proptest::sample::select(KEYS), n in 1_u32.., m in 1_u32..) {
        let key = form.replace("#N", &n.to_string()).replace("#M", &m.to_string());
        prop_assert_eq!(key.parse::<MtdKey>().map(|k| k.to_string()), Ok(key.clone()));
        if form.contains("#N") {
            let zero = form.replace("#N", "0").replace("#M", "1");
            prop_assert!(zero.parse::<MtdKey>().is_err());
            let padded = form.replace("#N", &format!("0{n}")).replace("#M", "1");
            prop_assert!(padded.parse::<MtdKey>().is_err());
        }
        if form.contains("#M") {
            let zero = form.replace("#N", "1").replace("#M", "0");
            prop_assert!(zero.parse::<MtdKey>().is_err());
            let padded = form.replace("#N", "1").replace("#M", &format!("0{m}"));
            prop_assert!(padded.parse::<MtdKey>().is_err());
        }
        prop_assert!(key.to_uppercase().parse::<MtdKey>().is_err());
    }

    /// `stream_vs_whole`: any document, cut anywhere, streams to the same
    /// result as a whole read (with or without a final line break).
    #[test]
    fn stream_matches_whole(
        mut input in document(),
        cuts in proptest::collection::vec(0_usize..64, 0..12),
        trim_last in any::<bool>(),
    ) {
        if trim_last {
            input.pop();
        }
        let whole = parse_bytes(&input).into_owned();
        prop_assert!(streamed(&input, &cuts) == whole);
    }

    /// `write(read(d)) == d` for any document, byte for byte, except that a
    /// line that is not UTF-8 comes back decoded lossily.
    #[test]
    fn written_documents_match_their_source(mut input in document(), trim_last in any::<bool>()) {
        if trim_last {
            input.pop();
        }
        let written = mztab_m::to_string(&parse_bytes(&input).mztab);
        prop_assert_eq!(written.as_deref(), Ok(&*String::from_utf8_lossy(&input)));
    }

    /// Without its layout, a read model survives a canonical write and read
    /// (rows shorter than their header aside: their missing cells come back
    /// as `null`).
    #[test]
    fn canonical_write_reads_back(input in document()) {
        let parsed = parse_bytes(&input);
        prop_assume!(!parsed.findings.iter().any(|f| f.code == Code::CellCount));
        let mut model = parsed.mztab;
        model.layout = mztab_m::SourceLayout::default();
        let text = mztab_m::to_string(&model);
        prop_assert!(text.is_ok(), "{:?}", text);
        let mut again = parse(text.as_deref().unwrap_or_default()).mztab;
        again.layout = mztab_m::SourceLayout::default();
        prop_assert!(again == model);
    }

    /// Parser and validator totality: arbitrary multi-line UTF-8 strings and
    /// arbitrary byte slices never panic, and `parse(s) == parse_bytes(s.as_bytes())`.
    #[test]
    fn tsv_parse_is_total(
        text in "(?s:.{0,64})",
        bytes in proptest::collection::vec(any::<u8>(), 0..64),
    ) {
        let from_str = parse(&text);
        let from_bytes = parse_bytes(&bytes);
        prop_assert!(from_str == parse_bytes(text.as_bytes()), "str vs bytes");
        prop_assert!(from_str.findings.len() <= text.len() + 2, "bounded text findings");
        prop_assert!(from_bytes.findings.len() <= bytes.len() + 2, "bounded byte findings");
    }

    /// `validate::all` never panics on arbitrary synthetic documents and every
    /// Text finding lies within the document lines.
    #[test]
    fn validate_all_is_total_and_located(input in document()) {
        let text = String::from_utf8_lossy(&input);
        let stripped = text.strip_suffix('\n').unwrap_or(&text);
        let lines = if stripped.is_empty() {
            1
        } else {
            stripped.split('\n').count()
        };
        let config = mztab_m::validate::Config::default();
        let findings = mztab_m::validate::all(&text, &config, &mztab_m::cv::NoTerms);
        for finding in &findings {
            if let mztab_m::Location::Text { line, column, .. } = finding.location {
                prop_assert!(
                    line >= 1 && usize::try_from(line).unwrap_or(0) <= lines,
                    "line {line} outside 1..={lines}: {finding}"
                );
                prop_assert!(column >= 1, "column {column} < 1: {finding}");
            }
        }
    }
}

#[test]
fn sml_parallel_list_length_invariant() {
    let base = include_str!("golden/full.canonical.mztab");
    let join = |item: &str, len: usize| vec![item; len].join("|");
    for arity in 1_usize..=4 {
        let matching = base
            .replace("HMDB:HMDB0000122|null", &join("HMDB:1", arity))
            .replace("C6H12O6|null", &join("C6H12O6", arity))
            .replace("OC1OC(CO)C(O)C(O)C1O|null", &join("C", arity))
            .replace(
                "InChI=1S/C6H12O6/c7-1-2-3(8)4(9)5(10)6(11)12-2/h2-11H,1H2|null",
                &join("InChI=1S/CH4/h1H4", arity),
            )
            .replace("Glucose|null", &join("Glucose", arity))
            .replace(
                "https://hmdb.ca/metabolites/HMDB0000122|null",
                &join("https://example.org/1", arity),
            )
            .replace("180.0634|null", &join("180.0634", arity));
        let clean = mztab_m::validate::all(
            &matching,
            &mztab_m::validate::Config::default(),
            &mztab_m::cv::NoTerms,
        );
        assert!(
            !clean.iter().any(|f| f.code == Code::SmlListLength),
            "arity {arity}: equal lengths should not trigger SmlListLength: {clean:?}"
        );

        let targets = [
            ("C6H12O6", "chemical_formula"),
            ("C1CCCCC1", "smiles"),
            ("InChI=1S/CH4/h1H4", "inchi"),
            ("Glucose", "chemical_name"),
            ("https://example.org/1", "uri"),
            ("180.0634", "theoretical_neutral_mass"),
        ];
        let matching = matching.replace(
            &format!("\t{}\t", join("C", arity)),
            &format!("\t{}\t", join("C1CCCCC1", arity)),
        );
        for (token, col_name) in targets {
            for delta in 1_usize..=2 {
                let old = format!("\t{}\t", join(token, arity));
                let new = format!("\t{}\t", join(token, arity + delta));
                let mismatched = matching.replacen(&old, &new, 1);
                assert_ne!(mismatched, matching, "{col_name}: replace must match");
                let findings = mztab_m::validate::all(
                    &mismatched,
                    &mztab_m::validate::Config::default(),
                    &mztab_m::cv::NoTerms,
                );
                assert!(
                    findings.iter().any(|f| f.code == Code::SmlListLength),
                    "arity {arity}, delta {delta}, {col_name}: mismatched length should trigger SmlListLength"
                );
            }
        }
    }
}

#[test]
fn enum_and_section_from_str_round_trips() {
    for sec in Section::ALL {
        assert_eq!(Section::from_prefix(sec.row_prefix()), Some((sec, false)));
    }
    for &code in Code::ALL {
        assert_eq!(code.id().parse::<Code>(), Ok(code));
    }
    for s in [Severity::Info, Severity::Warning, Severity::Error] {
        assert_eq!(s.to_string().parse::<Severity>(), Ok(s));
    }
    for l in [Layer::Syntax, Layer::Structure, Layer::Semantic] {
        assert_eq!(l.to_string().parse::<Layer>(), Ok(l));
    }
    for p in Profile::ALL {
        assert_eq!(p.to_string().parse::<Profile>(), Ok(p));
    }
    for a in [
        AmbiguityCode::AmbiguousIdentification,
        AmbiguityCode::MultipleEvidenceStreams,
        AmbiguityCode::Both,
    ] {
        assert_eq!(a.to_string().parse::<AmbiguityCode>(), Ok(a));
    }
    for d in Datatype::ALL {
        assert_eq!(d.to_string().parse::<Datatype>(), Ok(d));
    }
}

/// Subset and permutation of `fixtures/full.mztab` lines that remains valid
/// to encode in JSON: metadata lines shuffled (without duplicates), plus optional
/// `SMH`/`SML`, `SFH`/`SMF`, `SEH`/`SME` blocks with optional trailing-cell
/// truncation so short-row `null` padding is exercised.
#[cfg(feature = "json")]
fn json_writable_document() -> impl Strategy<Value = Vec<u8>> {
    let full = include_str!("fixtures/full.mztab");
    let mut required_mtd = Vec::new();
    let mut optional_mtd = Vec::new();
    let mut smh = String::new();
    let mut summary_rows = Vec::new();
    let mut sfh = String::new();
    let mut feature_rows = Vec::new();
    let mut seh = String::new();
    let mut evidence_rows = Vec::new();
    for line in full.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(rest) = line.strip_prefix("MTD\t") {
            let key = rest.split('\t').next().unwrap_or("");
            if matches!(
                key,
                "assay[1]"
                    | "assay[2]"
                    | "study_variable[1]"
                    | "study_variable[2]"
                    | "id_confidence_measure[1]"
            ) {
                required_mtd.push(line.to_owned());
            } else {
                optional_mtd.push(line.to_owned());
            }
        } else if line.starts_with("COM\t") {
            optional_mtd.push(line.to_owned());
        } else if line.starts_with("SMH\t") {
            line.clone_into(&mut smh);
        } else if line.starts_with("SML\t") {
            summary_rows.push(line.to_owned());
        } else if line.starts_with("SFH\t") {
            line.clone_into(&mut sfh);
        } else if line.starts_with("SMF\t") {
            feature_rows.push(line.to_owned());
        } else if line.starts_with("SEH\t") {
            line.clone_into(&mut seh);
        } else if line.starts_with("SME\t") {
            evidence_rows.push(line.to_owned());
        }
    }
    let tables = [
        (smh, summary_rows),
        (sfh, feature_rows),
        (seh, evidence_rows),
    ];
    (
        proptest::sample::subsequence(optional_mtd, 0..=80),
        proptest::collection::vec((any::<bool>(), 0_usize..=2), 3),
        any::<bool>(),
    )
        .prop_flat_map(move |(mut mtd_lines, picks, crlf)| {
            mtd_lines.extend(required_mtd.iter().cloned());
            let tables = tables.clone();
            Just(mtd_lines).prop_shuffle().prop_map(move |shuffled| {
                let sep = if crlf { "\r\n" } else { "\n" };
                let mut out = Vec::new();
                for line in shuffled {
                    out.extend_from_slice(line.as_bytes());
                    out.extend_from_slice(sep.as_bytes());
                }
                for ((header, rows), (include, drop_tail)) in tables.iter().zip(&picks) {
                    if !*include || header.is_empty() {
                        continue;
                    }
                    out.extend_from_slice(header.as_bytes());
                    out.extend_from_slice(sep.as_bytes());
                    for row in rows {
                        let cells: Vec<&str> = row.split('\t').collect();
                        let keep = cells.len().saturating_sub(*drop_tail).max(2);
                        let slice = cells.get(..keep).unwrap_or(&cells);
                        out.extend_from_slice(slice.join("\t").as_bytes());
                        out.extend_from_slice(sep.as_bytes());
                    }
                }
                out
            })
        })
}

#[cfg(feature = "json")]
proptest! {
    #![proptest_config(ProptestConfig {
        // Bounded shrinking keeps a failure (under mutation testing, say)
        // from running into the harness timeout.
        max_shrink_time: 2_000,
        ..ProptestConfig::default()
    })]

    /// Any document JSON can carry reads back from JSON as from its
    /// canonical TSV (which, for instance, fills a short row with `null`).
    #[test]
    fn json_agrees_with_canonical_tsv(input in json_writable_document()) {
        let mut model = parse_bytes(&input).mztab;
        model.layout = mztab_m::SourceLayout::default();
        let text = mztab_m::json::to_string(&model).expect("fixture subset is JSON-writable");
        let tsv = mztab_m::to_string(&model).expect("a JSON-writable model is TSV-writable");
        let mut expected = parse(&tsv).mztab.into_owned();
        expected.layout = mztab_m::SourceLayout::default();
        let back = mztab_m::json::parse(&text);
        prop_assert!(back.mztab == expected, "{}", text);
    }

    #[test]
    fn json_parse_is_total(input in "(?s:.{0,64})|[\\[\\]{}\":,0-9a-z\\\\ \n]{0,64}") {
        let parsed = mztab_m::json::parse(&input);
        prop_assert!(parsed.findings.len() <= input.len() + 1, "bounded findings");
    }
}
